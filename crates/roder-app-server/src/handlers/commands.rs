use roder_commands::{
    CommandDirectory, CommandExpansionOptions, CommandExpansionRequest, CommandSource, CommandSpec,
    CommandsRegistry, CommandsRegistryOptions, WorkflowCommandDirectory, expand_command,
};
use roder_core::StartTurnRequest;
use roder_protocol::*;

use crate::router::RpcRouter;
use crate::server::{AppServer, internal_error};

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .raw("commands/list", |s, p| Box::pin(s.handle_commands_list(p)))
        .typed("commands/expand", |s, p| {
            Box::pin(s.handle_commands_expand(p))
        })
        .typed("commands/run", |s, p| Box::pin(s.handle_commands_run(p)))
        .typed("skills/list", |s, p| Box::pin(s.handle_skills_list(p)))
        .typed("skills/read", |s, p| Box::pin(s.handle_skills_read(p)))
        .typed("skills/setEnabled", |s, p| {
            Box::pin(s.handle_skills_set_enabled(p))
        })
        .typed("skills/setExposure", |s, p| {
            Box::pin(s.handle_skills_set_exposure(p))
        });
}

impl AppServer {
    async fn handle_commands_list(
        &self,
        params: Option<serde_json::Value>,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let registry = self.command_registry().await.map_err(internal_error)?;
        let mut commands: Vec<_> = registry
            .iter()
            .map(|(_, spec)| command_descriptor(spec))
            .collect();
        if let Some(backend) = &self.agent_backend
            && let Some(thread_id) = params.as_ref().and_then(|p| p["threadId"].as_str())
            && !thread_id.is_empty()
        {
            for command in backend
                .list_commands(thread_id)
                .await
                .map_err(internal_error)?
            {
                if !commands
                    .iter()
                    .any(|existing| existing.name == command.name)
                {
                    commands.push(command);
                }
            }
        }
        Ok(serde_json::to_value(CommandsListResult { commands }).unwrap())
    }

    async fn handle_commands_expand(
        &self,
        params: CommandsExpandParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let expanded = self.expand_command(params).await?;
        Ok(serde_json::to_value(expanded).unwrap())
    }

    async fn handle_commands_run(
        &self,
        params: CommandsRunParams,
    ) -> Result<serde_json::Value, JsonRpcError> {
        let thread_id = params.thread_id;
        let workspace = params.workspace.clone();
        let expanded = self
            .expand_command(CommandsExpandParams {
                name: params.name,
                arguments: params.arguments,
                workspace: params.workspace,
            })
            .await?;
        let workspace = match workspace {
            Some(workspace) => workspace,
            None => self
                .runtime
                .workspace_for_thread(&thread_id)
                .await
                .map_err(internal_error)?,
        };
        let turn_id = self
            .runtime
            .start_turn(StartTurnRequest {
                thread_id,
                message: expanded.message.clone(),
                images: Vec::new(),
                provider_override: None,
                model_override: expanded.model.clone(),
                reasoning_override: None,
                workspace,
                instructions: self.turn_instructions(false),
                developer_context: None,
                task_ledger_required: false,
                service_tier_override: None,
            })
            .await
            .map_err(internal_error)?;
        Ok(serde_json::to_value(CommandsRunResult { turn_id, expanded }).unwrap())
    }

    async fn expand_command(
        &self,
        params: CommandsExpandParams,
    ) -> Result<CommandsExpandResult, JsonRpcError> {
        let registry = self.command_registry().await.map_err(internal_error)?;
        let spec = registry.get(&params.name).ok_or_else(|| JsonRpcError {
            code: -32602,
            message: format!("unknown command {:?}", params.name),
            data: None,
        })?;
        let cfg = roder_config::load_config()
            .map(|config| config.commands.unwrap_or_default())
            .map_err(internal_error)?;
        let runtime_cfg = self.runtime.status().await;
        let workspace = params
            .workspace
            .as_deref()
            .or(runtime_cfg.workspace.as_deref())
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::current_dir().ok())
            .ok_or_else(|| JsonRpcError {
                code: -32000,
                message: "could not resolve command workspace".to_string(),
                data: None,
            })?;
        let skills = self.runtime.skills_snapshot().await;
        let expansion = expand_command(CommandExpansionRequest {
            spec,
            arguments: &params.arguments,
            workspace_root: &workspace,
            options: CommandExpansionOptions {
                allow_shell_includes: cfg.allow_shell_includes,
                allow_url_includes: cfg.allow_url_includes,
                allowed_url_hosts: cfg.allowed_url_hosts,
                include_timeout_seconds: cfg.include_timeout_seconds.unwrap_or(5),
                max_include_bytes: cfg.max_include_bytes.unwrap_or(65_536),
                policy_mode: runtime_cfg.policy_mode,
            },
            shell_runner: None,
            url_fetcher: None,
            skill_registry: Some(&skills),
        })
        .map_err(internal_error)?;
        Ok(CommandsExpandResult {
            command: command_descriptor(spec),
            message: expansion.message,
            context_blocks: expansion.context_blocks,
            allowed_tools: expansion.allowed_tools,
            model: expansion.model,
            agent: expansion.agent,
        })
    }

    async fn command_registry(&self) -> anyhow::Result<CommandsRegistry> {
        Ok(self
            .command_registry
            .get_or_try_init(|| async { self.build_command_registry().await })
            .await?
            .clone())
    }

    async fn build_command_registry(&self) -> anyhow::Result<CommandsRegistry> {
        let config = roder_config::load_config()?;
        let cfg = config.commands.clone().unwrap_or_default();
        if !cfg.enabled {
            anyhow::bail!("commands are disabled by configuration");
        }
        let workspace = self
            .runtime
            .status()
            .await
            .workspace
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::current_dir().ok());
        let workspace_dir = cfg.workspace_dir.as_ref().map(|path| {
            if path.is_absolute() {
                path.clone()
            } else if let Some(workspace) = workspace.as_ref() {
                workspace.join(path)
            } else {
                path.clone()
            }
        });
        let user_dir = cfg
            .user_dir
            .as_deref()
            .map(expand_tilde)
            .or_else(|| Some(roder_config::config_dir().join("commands")));
        let workflow_dirs = roder_config::dynamic_workflows::resolve_workflow_directories(
            config.dynamic_workflows.as_ref(),
            workspace.as_deref(),
        );
        let user_workflow_dir = Some(workflow_dirs.user);
        let workspace_workflow_dir = Some(workflow_dirs.workspace);
        // Package command dirs load first; user/workspace commands shadow
        // package commands regardless of insert order (registry semantics).
        let package_paths = roder_config::packages::PackagePaths::standard(workspace.as_deref());
        let mut command_dirs: Vec<CommandDirectory> =
            roder_config::packages::package_command_dirs(&package_paths)
                .into_iter()
                .map(|(package_id, root)| CommandDirectory {
                    root,
                    source: CommandSource::Package { package_id },
                })
                .collect();
        command_dirs.extend(command_registry_directories(user_dir, workspace_dir));
        let workflow_dirs =
            workflow_registry_directories(user_workflow_dir, workspace_workflow_dir);
        CommandsRegistry::from_directories_with_workflows(
            command_dirs,
            workflow_dirs,
            CommandsRegistryOptions {
                include_builtins: true,
                allow_builtin_override: false,
            },
        )
    }
}

fn command_descriptor(spec: &CommandSpec) -> CommandDescriptor {
    CommandDescriptor {
        name: spec.name.clone(),
        description: spec.description.clone(),
        argument_hint: spec.argument_hint.clone(),
        source: spec.display_source(),
        model: spec.model.clone(),
        agent: spec.agent.clone(),
        has_shell_includes: !spec.include.shell.is_empty(),
        has_url_includes: !spec.include.urls.is_empty(),
    }
}

fn command_registry_directories(
    user_dir: Option<std::path::PathBuf>,
    workspace_dir: Option<std::path::PathBuf>,
) -> Vec<CommandDirectory> {
    let mut directories = Vec::new();
    if let Some(root) = user_dir {
        directories.push(CommandDirectory {
            root,
            source: CommandSource::User,
        });
    }
    if let Some(root) = workspace_dir {
        directories.push(CommandDirectory {
            root,
            source: CommandSource::Workspace,
        });
    }
    directories
}

fn workflow_registry_directories(
    user_dir: Option<std::path::PathBuf>,
    workspace_dir: Option<std::path::PathBuf>,
) -> Vec<WorkflowCommandDirectory> {
    let mut directories = Vec::new();
    if let Some(root) = user_dir {
        directories.push(WorkflowCommandDirectory {
            root,
            source: CommandSource::User,
        });
    }
    if let Some(root) = workspace_dir {
        directories.push(WorkflowCommandDirectory {
            root,
            source: CommandSource::Workspace,
        });
    }
    directories
}

pub(crate) fn expand_tilde(path: &std::path::Path) -> std::path::PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| path.to_path_buf())
    } else if let Some(rest) = text.strip_prefix("~/") {
        std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .map(|home| home.join(rest))
            .unwrap_or_else(|| path.to_path_buf())
    } else {
        path.to_path_buf()
    }
}
