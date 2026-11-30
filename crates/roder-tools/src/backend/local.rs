use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use roder_search::{SearchMetadata, SearchOptions};

use super::{EditOutcome, TextEdit, WorkspaceBackend};
use crate::workspace::Workspace;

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
}

#[async_trait]
impl WorkspaceBackend for LocalWorkspaceBackend {
    async fn read_text(&self, path: &str) -> anyhow::Result<(String, String)> {
        let path = self.workspace.resolve_existing(path)?;
        let text = std::fs::read_to_string(&path)?;
        Ok((self.workspace.display(&path), text))
    }

    async fn read_bytes(&self, path: &str) -> anyhow::Result<(String, Vec<u8>)> {
        let path = self.workspace.resolve_existing(path)?;
        let bytes = std::fs::read(&path)?;
        Ok((self.workspace.display(&path), bytes))
    }

    async fn list_files(&self, path: &str) -> anyhow::Result<(String, Vec<String>)> {
        let path = self.workspace.resolve_existing(path)?;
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
        Ok((self.workspace.display(&path), names))
    }

    async fn write_text(&self, path: &str, content: String) -> anyhow::Result<String> {
        let path = self.workspace.resolve_for_write(path)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, content)?;
        self.invalidate_search_index()?;
        Ok(self.workspace.display(&path))
    }

    async fn edit_text(
        &self,
        path: &str,
        old_string: &str,
        new_string: &str,
    ) -> anyhow::Result<Option<EditOutcome>> {
        let path = self.workspace.resolve_existing(path)?;
        let text = std::fs::read_to_string(&path)?;
        let rel = self.workspace.display(&path);
        let (updated, outcome) = match roder_edit_core::apply_edit(
            rel.clone(),
            &text,
            old_string,
            new_string,
            roder_edit_core::EditOptions {
                fuzzy: roder_edit_core::EditMatchMode::Off,
                strip_line_numbers: false,
                reindent_inserted: false,
            },
        ) {
            Ok(result) => result,
            Err(_) => return Ok(None),
        };
        std::fs::write(&path, updated)?;
        self.invalidate_search_index()?;
        Ok(Some(EditOutcome {
            path: outcome.path,
            replacements: outcome.replacements,
        }))
    }

    async fn multi_edit_text(
        &self,
        path: &str,
        edits: Vec<TextEdit>,
    ) -> anyhow::Result<Result<EditOutcome, usize>> {
        let path = self.workspace.resolve_existing(path)?;
        let text = std::fs::read_to_string(&path)?;
        let rel = self.workspace.display(&path);
        let core_edits = edits
            .iter()
            .map(|edit| roder_edit_core::TextEdit {
                old_string: edit.old_string.clone(),
                new_string: edit.new_string.clone(),
            })
            .collect::<Vec<_>>();
        let (updated, outcome) = match roder_edit_core::apply_multi_edit(
            rel.clone(),
            &text,
            &core_edits,
            roder_edit_core::EditOptions {
                fuzzy: roder_edit_core::EditMatchMode::Off,
                strip_line_numbers: false,
                reindent_inserted: false,
            },
        ) {
            Ok(result) => result,
            Err(roder_edit_core::EditApplyError::OldStringNotFound { edit, .. }) => {
                return Ok(Err(edit.unwrap_or(0)));
            }
            Err(roder_edit_core::EditApplyError::OldStringAmbiguous { edit, .. }) => {
                return Ok(Err(edit.unwrap_or(0)));
            }
        };
        std::fs::write(&path, updated)?;
        self.invalidate_search_index()?;
        Ok(Ok(EditOutcome {
            path: outcome.path,
            replacements: outcome.replacements,
        }))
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
