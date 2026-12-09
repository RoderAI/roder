mod artifacts;
mod backend;
mod command_shell;
mod design;
mod discovery;
mod echo;
mod edit;
mod exec;
mod exec_output;
mod files;
mod goals;
mod hunk_output;
mod media;
mod paging;
mod patch;
mod registration;
mod remote_cancel;
#[cfg(test)]
mod remote_test_support;
mod response_format;
mod schema_text;
mod search;
mod shell;
mod view_image;
mod workflow;
mod workspace;

use std::path::PathBuf;
use std::sync::Arc;

use roder_api::extension::ToolProviderId;

pub use roder_api::tools::*;

pub use echo::{EchoTool, EchoToolContributor, echo_tool_contributor};
pub use registration::{
    FnToolContributor, StaticToolContributor, ToolRegistrar, fn_tool_contributor, register_tools,
    static_tool_contributor,
};
pub use workspace::ToolPathScope;

use backend::{LocalWorkspaceBackend, WorkspaceBackendHandle};
use workspace::Workspace;

#[derive(Clone)]
pub struct BuiltinCodingToolsContributor {
    workspace: Workspace,
    backend: WorkspaceBackendHandle,
    command_shell: String,
}

impl BuiltinCodingToolsContributor {
    pub fn new(workspace: impl Into<PathBuf>) -> anyhow::Result<Self> {
        Self::new_with_path_scope(workspace, ToolPathScope::default())
    }

    pub fn new_with_path_scope(
        workspace: impl Into<PathBuf>,
        path_scope: ToolPathScope,
    ) -> anyhow::Result<Self> {
        Self::new_with_path_scope_and_shell(
            workspace,
            path_scope,
            roder_api::command_shell::default_command_shell(),
        )
    }

    pub fn new_with_path_scope_and_shell(
        workspace: impl Into<PathBuf>,
        path_scope: ToolPathScope,
        command_shell: impl Into<String>,
    ) -> anyhow::Result<Self> {
        let workspace = Workspace::new_with_scope(workspace.into(), path_scope)?;
        let backend = Arc::new(LocalWorkspaceBackend::new(workspace.clone()));
        Ok(Self {
            workspace,
            backend,
            command_shell: command_shell.into(),
        })
    }

    #[cfg(test)]
    fn new_with_backend(
        workspace: impl Into<PathBuf>,
        backend: WorkspaceBackendHandle,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            workspace: Workspace::new(workspace.into())?,
            backend,
            command_shell: roder_api::command_shell::default_command_shell(),
        })
    }
}

impl ToolContributor for BuiltinCodingToolsContributor {
    fn id(&self) -> ToolProviderId {
        "builtin-coding-tools".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        let mut registrar = ToolRegistrar::new(registry);
        files::register(&mut registrar, self.workspace.clone(), self.backend.clone())?;
        search::register(&mut registrar, self.workspace.clone(), self.backend.clone())?;
        shell::register(
            &mut registrar,
            self.workspace.clone(),
            self.command_shell.clone(),
            Some(self.backend.clone()),
        )?;
        exec::register(
            &mut registrar,
            self.workspace.clone(),
            self.command_shell.clone(),
            Some(self.backend.clone()),
        )?;
        patch::register(&mut registrar, self.workspace.clone(), self.backend.clone())?;
        edit::register(&mut registrar, self.workspace.clone(), self.backend.clone())?;
        workflow::register(&mut registrar)?;
        media::register(&mut registrar)?;
        view_image::register(&mut registrar, self.workspace.clone(), self.backend.clone())?;
        artifacts::register(&mut registrar)?;
        discovery::register(&mut registrar)
    }
}

/// The `design_*` tools for Roder's `.design` documents. Not part of the
/// built-in coding tools: a distribution opts in to them.
#[derive(Clone)]
pub struct DesignToolsContributor {
    workspace: Workspace,
}

impl DesignToolsContributor {
    pub fn new_with_path_scope(
        workspace: impl Into<PathBuf>,
        path_scope: ToolPathScope,
    ) -> anyhow::Result<Self> {
        Ok(Self {
            workspace: Workspace::new_with_scope(workspace.into(), path_scope)?,
        })
    }
}

impl ToolContributor for DesignToolsContributor {
    fn id(&self) -> ToolProviderId {
        "builtin-design-tools".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        let mut registrar = ToolRegistrar::new(registry);
        design::register(&mut registrar, self.workspace.clone())
    }
}

pub fn builtin_coding_tools_contributor(
    workspace: impl Into<PathBuf>,
) -> anyhow::Result<Arc<dyn ToolContributor>> {
    Ok(Arc::new(BuiltinCodingToolsContributor::new(workspace)?))
}

pub fn builtin_coding_tools_contributor_with_path_scope(
    workspace: impl Into<PathBuf>,
    path_scope: ToolPathScope,
) -> anyhow::Result<Arc<dyn ToolContributor>> {
    Ok(Arc::new(
        BuiltinCodingToolsContributor::new_with_path_scope(workspace, path_scope)?,
    ))
}

pub fn builtin_coding_tools_contributor_with_path_scope_and_shell(
    workspace: impl Into<PathBuf>,
    path_scope: ToolPathScope,
    command_shell: impl Into<String>,
) -> anyhow::Result<Arc<dyn ToolContributor>> {
    Ok(Arc::new(
        BuiltinCodingToolsContributor::new_with_path_scope_and_shell(
            workspace,
            path_scope,
            command_shell,
        )?,
    ))
}

#[cfg(test)]
mod tests;
