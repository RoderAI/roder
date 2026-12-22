mod local;
mod runner;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use async_trait::async_trait;
use roder_api::tools::ToolExecutionContext;
use roder_search::{SearchMetadata, SearchOptions};

use crate::workspace::Workspace;

pub(crate) use local::LocalWorkspaceBackend;
pub(crate) use runner::RunnerWorkspaceBackend;

pub(crate) type WorkspaceBackendHandle = Arc<dyn WorkspaceBackend>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TextEdit {
    pub(crate) old_string: String,
    pub(crate) new_string: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EditOutcome {
    pub(crate) path: String,
    pub(crate) replacements: usize,
}

#[async_trait]
pub(crate) trait WorkspaceBackend: Send + Sync + 'static {
    async fn read_text(&self, path: &str) -> anyhow::Result<(String, String)>;

    /// Read a file as raw bytes (for binary content such as images). Returns
    /// the workspace-relative display path alongside the bytes.
    async fn read_bytes(&self, path: &str) -> anyhow::Result<(String, Vec<u8>)>;

    /// Display path and host path of an existing regular file, for programs that must open it
    /// themselves. `None` when the workspace is not on this machine.
    async fn local_file(
        &self,
        _path: &str,
    ) -> anyhow::Result<Option<(String, std::path::PathBuf)>> {
        Ok(None)
    }

    async fn list_files(&self, path: &str) -> anyhow::Result<(String, Vec<String>)>;

    async fn write_text(&self, path: &str, content: String) -> anyhow::Result<String>;

    async fn edit_text(
        &self,
        path: &str,
        old_string: &str,
        new_string: &str,
    ) -> anyhow::Result<Option<EditOutcome>>;

    async fn multi_edit_text(
        &self,
        path: &str,
        edits: Vec<TextEdit>,
    ) -> anyhow::Result<Result<EditOutcome, usize>>;

    async fn grep_search(
        &self,
        options: SearchOptions,
    ) -> anyhow::Result<(String, Vec<String>, SearchMetadata)>;

    async fn glob(&self, pattern: &str) -> anyhow::Result<crate::search::GlobOutcome>;

    async fn apply_patch(
        &self,
        patch: &str,
    ) -> anyhow::Result<roder_edit_core::patch::PatchOutcome>;

    /// Called when something outside the file tools (a shell or exec command)
    /// may have changed the workspace, so cached search state is rebuilt.
    fn note_external_change(&self) {}
}

pub(crate) fn backend_from_context_or_fallback(
    ctx: &ToolExecutionContext,
    fallback_workspace: &Workspace,
    fallback_backend: &WorkspaceBackendHandle,
) -> anyhow::Result<WorkspaceBackendHandle> {
    if let Some(remote) = ctx.handles.remote_workspace.as_ref() {
        let guard = Workspace::remote_with_read_roots(
            remote.root.clone(),
            fallback_workspace.path_scope(),
            remote.read_roots.clone(),
        )?;
        return Ok(Arc::new(RunnerWorkspaceBackend::new(
            guard,
            remote.session.clone(),
        )));
    }
    let Some(handle) = ctx.handles.workspace.as_ref() else {
        return Ok(fallback_backend.clone());
    };
    let Some(root) = handle.workspace_root() else {
        return Ok(fallback_backend.clone());
    };
    let workspace = Workspace::new_with_scope(root, fallback_workspace.path_scope())?;
    if workspace.root() == fallback_workspace.root() {
        return Ok(fallback_backend.clone());
    }
    Ok(Arc::new(LocalWorkspaceBackend::new(workspace)))
}

pub(crate) fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
