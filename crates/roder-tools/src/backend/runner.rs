use std::sync::Arc;

use async_trait::async_trait;
use regex::RegexBuilder;
use roder_api::remote_runner::{
    RemoteRunnerSession, RunnerCommandRequest, RunnerFileReadRequest, RunnerFileWriteRequest,
};
use roder_search::{INDEX_VERSION, SearchEngine, SearchMetadata, SearchOptions};

use super::{EditOutcome, TextEdit, WorkspaceBackend, shell_quote};
use crate::workspace::Workspace;

/**
 * Workspace backend that executes every operation through a
 * `RemoteRunnerSession`. The `guard` only scopes and displays paths (use a
 * remote `Workspace` so resolution never touches local disk); content and
 * existence come from the runner.
 */
pub(crate) struct RunnerWorkspaceBackend {
    guard: Workspace,
    session: Arc<dyn RemoteRunnerSession>,
}

impl RunnerWorkspaceBackend {
    pub(crate) fn new(guard: Workspace, session: Arc<dyn RemoteRunnerSession>) -> Self {
        Self { guard, session }
    }

    async fn run_shell(&self, command: String) -> anyhow::Result<String> {
        let output = self
            .session
            .run_command(RunnerCommandRequest {
                command_id: "workspace-backend".to_string(),
                program: "sh".to_string(),
                args: vec!["-lc".to_string(), command],
                cwd: Some(self.guard.root().to_path_buf()),
                env: Vec::new(),
                timeout_ms: None,
            })
            .await?;
        if output.exit_code != Some(0) {
            anyhow::bail!("{}", output.stderr);
        }
        Ok(output.stdout)
    }
}

#[async_trait]
impl WorkspaceBackend for RunnerWorkspaceBackend {
    async fn read_text(&self, path: &str) -> anyhow::Result<(String, String)> {
        let path = self.guard.resolve_existing(path)?;
        let rel = self.guard.display(&path);
        let read = self
            .session
            .read_file(RunnerFileReadRequest {
                path: rel.clone().into(),
            })
            .await?;
        Ok((rel, String::from_utf8(read.contents)?))
    }

    async fn read_bytes(&self, path: &str) -> anyhow::Result<(String, Vec<u8>)> {
        let path = self.guard.resolve_existing(path)?;
        let rel = self.guard.display(&path);
        let read = self
            .session
            .read_file(RunnerFileReadRequest {
                path: rel.clone().into(),
            })
            .await?;
        Ok((rel, read.contents))
    }

    async fn list_files(&self, path: &str) -> anyhow::Result<(String, Vec<String>)> {
        let path = self.guard.resolve_existing(path)?;
        let rel = self.guard.display(&path);
        // The workspace root displays as ""; quote "." so the glob stays inside the root.
        let quoted = shell_quote(if rel.is_empty() { "." } else { &rel });
        let command = format!(
            "for p in {quoted}/* {quoted}/.[!.]* {quoted}/..?*; do [ -e \"$p\" ] || continue; name=$(basename \"$p\"); if [ -d \"$p\" ]; then printf '%s/\\n' \"$name\"; else printf '%s\\n' \"$name\"; fi; done"
        );
        let output = self.run_shell(command).await?;
        let mut names = output.lines().map(ToString::to_string).collect::<Vec<_>>();
        names.sort();
        Ok((rel, names))
    }

    async fn write_text(&self, path: &str, content: String) -> anyhow::Result<String> {
        let path = self.guard.resolve_for_write(path)?;
        let rel = self.guard.display(&path);
        self.session
            .write_file(RunnerFileWriteRequest {
                path: rel.clone().into(),
                contents: content.into_bytes(),
            })
            .await?;
        Ok(rel)
    }

    /**
     * Routed through roder_edit_core like the local backend so an ambiguous
     * old_string is refused instead of silently rewriting the first
     * occurrence in the runner workspace (which the hosted sandbox
     * auto-commits).
     */
    async fn edit_text(
        &self,
        path: &str,
        old_string: &str,
        new_string: &str,
    ) -> anyhow::Result<Option<EditOutcome>> {
        let (rel, text) = self.read_text(path).await?;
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
        self.session
            .write_file(RunnerFileWriteRequest {
                path: rel.into(),
                contents: updated.into_bytes(),
            })
            .await?;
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
        let (rel, text) = self.read_text(path).await?;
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
        self.session
            .write_file(RunnerFileWriteRequest {
                path: rel.into(),
                contents: updated.into_bytes(),
            })
            .await?;
        Ok(Ok(EditOutcome {
            path: outcome.path,
            replacements: outcome.replacements,
        }))
    }

    /**
     * One shell round trip on the runner instead of a read_file per
     * candidate: every runner request is a full sandbox round trip, so the
     * per-file variant took minutes on real workspaces (node_modules
     * included) and starved the host's turn inactivity budget.
     */
    async fn grep_search(
        &self,
        options: SearchOptions,
    ) -> anyhow::Result<(String, Vec<String>, SearchMetadata)> {
        let started_at = std::time::Instant::now();
        let input_path = options.path.to_string_lossy().to_string();
        let start = self.guard.resolve_existing(&input_path)?;
        let start = self.guard.display(&start);
        /*
         * Validate regex queries locally first: the find pipeline below
         * absorbs grep's exit status (a no-match exit 1 is indistinguishable
         * from a bad pattern), so an invalid pattern must error here.
         */
        if options.regex {
            RegexBuilder::new(&options.query)
                .case_insensitive(!options.case_sensitive)
                .build()?;
        }
        let mut flags = String::from("-n");
        if !options.case_sensitive {
            flags.push('i');
        }
        if options.word_boundary {
            flags.push('w');
        }
        flags.push(if options.regex { 'E' } else { 'F' });
        let target = if start.is_empty() || start == "." {
            ".".to_string()
        } else {
            format!("./{start}")
        };
        /*
         * /dev/null forces the file:line: prefix even when a -exec batch
         * holds a single file; the sed strips find's ./ prefix so paths come
         * back workspace-relative. Regex queries run as ERE on the runner,
         * which can diverge from the local Rust regex engine on perl-style
         * classes like \d.
         */
        let command = format!(
            "find {} -type f ! -path './.git/*' ! -path './target/*' -exec grep {flags} -e {} /dev/null {{}} + 2>/dev/null | sed 's#^\\./##'",
            shell_quote(&target),
            shell_quote(&options.query),
        );
        let output = self.run_shell(command).await?;
        let matches = output.lines().map(ToString::to_string).collect::<Vec<_>>();
        let matched_files = matches
            .iter()
            .filter_map(|line| line.split(':').next())
            .collect::<std::collections::HashSet<_>>()
            .len();
        let metadata = SearchMetadata {
            engine: SearchEngine::Fallback,
            // The runner reports matches only, so files scanned is unknown.
            candidate_files: matched_files,
            verified_files: matched_files,
            stale: false,
            elapsed_ms: started_at.elapsed().as_millis(),
            index_version: INDEX_VERSION.to_string(),
            index_bytes: None,
            index_build_time_ms: None,
        };
        Ok((start, matches, metadata))
    }

    async fn glob(&self, pattern: &str) -> anyhow::Result<crate::search::GlobOutcome> {
        let prepared = crate::search::prepare_glob_pattern(&self.guard, pattern)?;
        let matcher = crate::search::compile_glob(&prepared.matcher_pattern)?;
        let target = if prepared.search_root == self.guard.root() {
            ".".to_string()
        } else {
            prepared.search_root.to_string_lossy().to_string()
        };
        let output = self
            .run_shell(format!(
                "find {} -type f ! -path './.git/*' ! -path './target/*' | sed 's#^./##'",
                shell_quote(&target)
            ))
            .await?;
        let mut files_considered = 0usize;
        let mut matches = output
            .lines()
            .inspect(|_| files_considered += 1)
            .filter(|rel| matcher.is_match(rel))
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        matches.sort();
        Ok(crate::search::GlobOutcome {
            matches,
            files_considered,
        })
    }

    async fn apply_patch(
        &self,
        patch: &str,
    ) -> anyhow::Result<roder_edit_core::patch::PatchOutcome> {
        crate::patch::apply_patch_to_runner_workspace(&self.guard, self.session.as_ref(), patch)
            .await
    }
}
