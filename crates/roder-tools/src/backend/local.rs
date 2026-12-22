use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use roder_edit_core::regular_file;
use roder_search::{SearchMetadata, SearchOptions};

use super::{EditOutcome, TextEdit, WorkspaceBackend};
use crate::workspace::Workspace;

const EXACT_EDIT: roder_edit_core::EditOptions = roder_edit_core::EditOptions {
    fuzzy: roder_edit_core::EditMatchMode::Off,
    strip_line_numbers: false,
    reindent_inserted: false,
};

#[derive(Debug)]
pub(crate) struct LocalWorkspaceBackend {
    workspace: Workspace,
    searcher: Arc<Mutex<roder_search::WorkspaceSearcher>>,
}

impl LocalWorkspaceBackend {
    pub(crate) fn new(workspace: Workspace) -> Self {
        let searcher = Arc::new(Mutex::new(roder_search::WorkspaceSearcher::new(
            workspace.root(),
        )));
        Self {
            workspace,
            searcher,
        }
    }

    fn invalidate_search_index(&self) -> anyhow::Result<()> {
        self.searcher
            .lock()
            .map_err(|_| anyhow::anyhow!("search index lock is poisoned"))?
            .invalidate();
        Ok(())
    }

    /// Runs file access off the async threads, so a slow disk or network mount
    /// holds up only its own call.
    async fn blocking<T: Send + 'static>(
        &self,
        path: &str,
        access: impl FnOnce(&Workspace, &str) -> anyhow::Result<T> + Send + 'static,
    ) -> anyhow::Result<T> {
        let workspace = self.workspace.clone();
        let path = path.to_string();
        tokio::task::spawn_blocking(move || access(&workspace, &path))
            .await
            .map_err(|err| anyhow::anyhow!("file access task failed: {err}"))?
    }
}

#[async_trait]
impl WorkspaceBackend for LocalWorkspaceBackend {
    async fn read_text(&self, path: &str) -> anyhow::Result<(String, String)> {
        self.blocking(path, |workspace, path| {
            let path = workspace.resolve_existing(path)?;
            let text = regular_file::read_to_string(&path)?;
            Ok((workspace.display(&path), text))
        })
        .await
    }

    async fn read_bytes(&self, path: &str) -> anyhow::Result<(String, Vec<u8>)> {
        self.blocking(path, |workspace, path| {
            let path = workspace.resolve_existing(path)?;
            let bytes = regular_file::read(&path)?;
            Ok((workspace.display(&path), bytes))
        })
        .await
    }

    async fn local_file(&self, path: &str) -> anyhow::Result<Option<(String, std::path::PathBuf)>> {
        self.blocking(path, |workspace, path| {
            let path = workspace.resolve_existing(path)?;
            anyhow::ensure!(path.metadata()?.is_file(), "not a regular file");
            Ok(Some((workspace.display(&path), path)))
        })
        .await
    }

    async fn list_files(&self, path: &str) -> anyhow::Result<(String, Vec<String>)> {
        self.blocking(path, |workspace, path| {
            let path = workspace.resolve_existing(path)?;
            let mut names = Vec::new();
            for entry in std::fs::read_dir(&path)? {
                let entry = entry?;
                let mut name = entry.file_name().to_string_lossy().to_string();
                if entry.file_type()?.is_dir() {
                    name.push('/');
                }
                names.push(name);
            }
            names.sort();
            Ok((workspace.display(&path), names))
        })
        .await
    }

    async fn write_text(&self, path: &str, content: String) -> anyhow::Result<String> {
        let written = self
            .blocking(path, move |workspace, path| {
                let path = workspace.resolve_for_write(path)?;
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                regular_file::write(&path, content)?;
                Ok(workspace.display(&path))
            })
            .await?;
        self.invalidate_search_index()?;
        Ok(written)
    }

    async fn edit_text(
        &self,
        path: &str,
        old_string: &str,
        new_string: &str,
    ) -> anyhow::Result<Option<EditOutcome>> {
        let (old_string, new_string) = (old_string.to_string(), new_string.to_string());
        let outcome = self
            .blocking(path, move |workspace, path| {
                let path = workspace.resolve_existing(path)?;
                let text = regular_file::read_to_string(&path)?;
                let Ok((updated, outcome)) = roder_edit_core::apply_edit(
                    workspace.display(&path),
                    &text,
                    &old_string,
                    &new_string,
                    EXACT_EDIT,
                ) else {
                    return Ok(None);
                };
                regular_file::write(&path, updated)?;
                Ok(Some(EditOutcome {
                    path: outcome.path,
                    replacements: outcome.replacements,
                }))
            })
            .await?;
        if outcome.is_some() {
            self.invalidate_search_index()?;
        }
        Ok(outcome)
    }

    async fn multi_edit_text(
        &self,
        path: &str,
        edits: Vec<TextEdit>,
    ) -> anyhow::Result<Result<EditOutcome, usize>> {
        let outcome = self
            .blocking(path, move |workspace, path| {
                let path = workspace.resolve_existing(path)?;
                let text = regular_file::read_to_string(&path)?;
                let core_edits = edits
                    .into_iter()
                    .map(|edit| roder_edit_core::TextEdit {
                        old_string: edit.old_string,
                        new_string: edit.new_string,
                    })
                    .collect::<Vec<_>>();
                let (updated, outcome) = match roder_edit_core::apply_multi_edit(
                    workspace.display(&path),
                    &text,
                    &core_edits,
                    EXACT_EDIT,
                ) {
                    Ok(result) => result,
                    Err(
                        roder_edit_core::EditApplyError::OldStringNotFound { edit, .. }
                        | roder_edit_core::EditApplyError::OldStringAmbiguous { edit, .. },
                    ) => return Ok(Err(edit.unwrap_or(0))),
                };
                regular_file::write(&path, updated)?;
                Ok(Ok(EditOutcome {
                    path: outcome.path,
                    replacements: outcome.replacements,
                }))
            })
            .await?;
        if outcome.is_ok() {
            self.invalidate_search_index()?;
        }
        Ok(outcome)
    }

    async fn grep_search(
        &self,
        options: SearchOptions,
    ) -> anyhow::Result<(String, Vec<String>, SearchMetadata)> {
        let workspace = self.workspace.clone();
        let searcher = self.searcher.clone();
        tokio::task::spawn_blocking(move || {
            let input_path = options.path.to_string_lossy().to_string();
            let start = workspace.resolve_existing(&input_path)?;
            /*
             * Hand the searcher the canonicalized path, not the raw input:
             * scope filtering inside the index is lexical, so `~`, symlinks,
             * or case differences in the raw path silently drop every match.
             */
            let mut options = options;
            options.path = start.clone();
            let mut searcher = searcher
                .lock()
                .map_err(|_| anyhow::anyhow!("search index lock is poisoned"))?;
            let output = searcher.search(&options)?;
            Ok((workspace.display(&start), output.lines, output.metadata))
        })
        .await
        .map_err(|err| anyhow::anyhow!("grep search task failed: {err}"))?
    }

    async fn glob(&self, pattern: &str) -> anyhow::Result<crate::search::GlobOutcome> {
        let workspace = self.workspace.clone();
        let pattern = pattern.to_string();
        tokio::task::spawn_blocking(move || {
            let prepared = crate::search::prepare_glob_pattern(&workspace, &pattern)?;
            let matcher = crate::search::compile_glob(&prepared.matcher_pattern)?;
            let mut matches = Vec::new();
            let mut files_considered = 0usize;
            crate::search::visit_files(&prepared.search_root, &mut |path| {
                files_considered += 1;
                let display = prepared.display_path(&workspace, path);
                if matcher.is_match(&display) {
                    matches.push(display);
                }
                Ok(())
            })?;
            matches.sort();
            Ok(crate::search::GlobOutcome {
                matches,
                files_considered,
            })
        })
        .await
        .map_err(|err| anyhow::anyhow!("glob task failed: {err}"))?
    }

    async fn apply_patch(
        &self,
        patch: &str,
    ) -> anyhow::Result<roder_edit_core::patch::PatchOutcome> {
        let result = crate::patch::apply_patch_to_workspace(&self.workspace, patch).await;
        self.invalidate_search_index()?;
        result
    }

    fn note_external_change(&self) {
        let _ = self.invalidate_search_index();
    }
}
