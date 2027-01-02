use super::*;

pub(in crate::app) fn slash_command_suffix(args: &str) -> String {
    if args.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", args.trim())
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn run_slash_command_invocation(
        &mut self,
        name: String,
        args: String,
    ) {
        self.composer = composer_textarea(self.theme);
        self.slash_command_selection = 0;
        if self.agent_backend == AgentBackendChoice::ClaudeCode
            && let Some(command) = claude_menu::native_command(&name)
        {
            self.open_claude_menu(command, args);
            return;
        }
        match name.as_str() {
            "threads" if !self.flash => self.open_thread_switcher().await,
            "workers" if !self.flash => self.open_project_dashboard().await,
            "patches" if !self.flash => self.open_live_diff(),
            "models" if !self.flash => self.open_model_search().await,
            "auth" if !self.flash => self.run_auth_slash_command(&args).await,
            "side" | "btw" if !self.flash => self.run_side_slash_command(&args),
            "clear" => {
                self.timeline = TimelineState::new(self.scroll_settings, self.timeline_settings);
                self.timeline.push_system("Conversation display cleared.");
                self.push_event("slash command: /clear".to_string());
            }
            "compact" => {
                self.run_compact_slash_command(&args).await;
            }
            "help" => {
                self.timeline.push_system(commands::help_text(
                    &self.command_catalog,
                    self.agent_backend == AgentBackendChoice::ClaudeCode,
                ));
                self.push_event("slash command: /help".to_string());
            }
            "fork" => {
                self.run_fork_slash_command(&args).await;
            }
            "branch" if self.agent_backend == AgentBackendChoice::Pi => {
                self.run_pi_branch_slash_command(&args).await;
            }
            "rename" if self.agent_backend == AgentBackendChoice::Pi => {
                self.run_pi_rename_slash_command(&args).await;
            }
            "stats" if self.agent_backend == AgentBackendChoice::Pi => {
                self.run_pi_stats_slash_command(&args).await;
            }
            "queue-mode" if self.agent_backend == AgentBackendChoice::Pi => {
                self.run_pi_queue_mode_slash_command(&args).await;
            }
            "queue-clear" if self.agent_backend == AgentBackendChoice::Pi => {
                self.run_pi_queue_clear_slash_command(&args).await;
            }
            "pi-automation" if self.agent_backend == AgentBackendChoice::Pi => {
                self.run_pi_automation_slash_command(&args).await;
            }
            "export" if self.agent_backend == AgentBackendChoice::Pi => {
                self.run_pi_export_slash_command(&args).await;
            }
            "goal" => {
                self.run_goal_slash_command(&args).await;
            }
            "retry" => {
                self.run_retry_slash_command(&args).await;
            }
            "copy" => {
                self.begin_source_copy();
            }
            "model" => {
                self.run_model_slash_command(&args).await;
            }
            "backend" => {
                self.run_backend_slash_command(&args).await;
            }
            "agents" => {
                self.run_agents_slash_command().await;
            }
            "tasks" => {
                self.run_tasks_slash_command().await;
            }
            "ps" => {
                self.run_processes_slash_command(&args).await;
            }
            "remote" => {
                self.run_remote_slash_command(&args).await;
            }
            "review" => {
                self.run_review_slash_command(&args).await;
            }
            "chrome" => {
                self.run_chrome_slash_command(&args).await;
            }
            "roadmap" => {
                self.run_roadmap_slash_command(&args);
            }
            "agent-swarm" | "swarm" => {
                self.run_agent_swarm_slash_command(&args).await;
            }
            "ultra" => {
                self.run_ultra_slash_command(&args).await;
            }
            "knowledge" => {
                self.run_knowledge_slash_command(&args).await;
            }
            // Another agent backend can bring its own.
            "mcp" if !self.backend_has_command("mcp") => {
                self.run_mcp_slash_command(&args);
            }
            "voice" => {
                self.run_voice_slash_command(&args).await;
            }
            "webwright" => {
                self.run_webwright_slash_command(&args).await;
            }
            "workflow" => {
                self.run_workflow_slash_command(&args).await;
            }
            "workflows" => {
                self.run_workflows_slash_command(&args).await;
            }
            _ => {
                self.run_custom_slash_command(name, args).await;
            }
        }
    }

    fn backend_has_command(&self, name: &str) -> bool {
        self.command_catalog
            .iter()
            .any(|command| command.name == name && command.source != "built-in")
    }

    pub(in crate::app) async fn run_custom_slash_command(&mut self, name: String, args: String) {
        let suffix = slash_command_suffix(&args);
        if self.agent_backend == AgentBackendChoice::Pi
            && self
                .command_catalog
                .iter()
                .any(|command| command.name == name && commands::is_pi_command(command))
        {
            let prompt = format!("/{name}{suffix}");
            // Pi's steering RPC cannot execute extension commands. Use normal
            // prompt admission so commands submitted mid-turn run once idle.
            self.start_prepared_prompt(PendingPrompt::with_images(
                prompt.clone(),
                prompt,
                Vec::new(),
            ))
            .await;
            return;
        }
        match self.expand_slash_command(&name, &args).await {
            Ok(expanded) if expanded.command.workflow => {
                self.start_workflow(&name, args.trim()).await;
            }
            Ok(expanded) => {
                let pending = PendingPrompt::with_images(
                    format!("/{name}{suffix}"),
                    expanded.message,
                    Vec::new(),
                );
                if self.active_turn_id.is_some() {
                    self.steer_prepared_prompt(pending);
                } else {
                    self.start_prepared_prompt(pending).await;
                }
                self.push_event(format!("slash command: /{name}{suffix}"));
            }
            Err(err) => self.record_error(format!("commands/expand failed for /{name}: {err}")),
        }
    }

    pub(in crate::app) async fn refresh_command_catalog(&mut self) {
        if let Ok(commands) =
            thread_resume::commands_list(&self.client, self.focused_thread_id()).await
        {
            self.command_catalog = commands::with_local_commands(commands);
            if self.agent_backend == AgentBackendChoice::ClaudeCode {
                claude_menu::add_commands(&mut self.command_catalog);
            } else if self.agent_backend == AgentBackendChoice::Pi {
                commands::add_pi_commands(&mut self.command_catalog);
            }
            if !self.flash {
                commands::add_terminal_commands(&mut self.command_catalog);
            }
        }
    }

    pub(in crate::app) async fn run_model_slash_command(&mut self, args: &str) {
        let model = args.trim();
        if model.is_empty() {
            self.timeline.push_system(format!(
                "Active model: {}. Opening model settings.",
                model_ref_label(self.agent_backend.id(), &self.provider, &self.model)
            ));
            self.open_provider_popup();
            self.push_event("slash command: /model".to_string());
            return;
        }

        let model_ref = match ModelRef::parse(model) {
            Ok(model_ref) => model_ref,
            Err(_) => {
                self.timeline.push_error(format!(
                    "invalid model reference {model:?}; expected canonical <backend>/<provider>/<model_id> format (e.g. /model roder/anthropic/claude-sonnet-5 or /model codex/openai/gpt-6.3-astra)"
                ));
                return;
            }
        };
        self.apply_model_ref_command(model_ref, "/model").await;
    }

    pub(in crate::app) async fn run_backend_slash_command(&mut self, args: &str) {
        let target = args.trim();
        if target.is_empty() {
            self.show_provider_popup = true;
            self.open_agent_backend_submenu();
            self.push_event("slash command: /backend".to_string());
            return;
        }

        if target.contains('/') {
            let model_ref = match ModelRef::parse(target) {
                Ok(model_ref) => model_ref,
                Err(_) => {
                    self.timeline.push_error(format!(
                        "invalid /backend target {target:?}; expected a backend id (roder, codex, claude-code, pi, antigravity) or canonical <backend>/<provider>/<model_id>"
                    ));
                    return;
                }
            };
            self.apply_model_ref_command(model_ref, "/backend").await;
            return;
        }

        let Some(choice) = AgentBackendChoice::from_id(target) else {
            self.timeline.push_error(format!(
                "unknown backend {target:?}; expected roder, codex, claude-code, pi, or antigravity"
            ));
            return;
        };
        self.request_agent_backend_switch(choice);
    }

    async fn apply_model_ref_command(&mut self, model_ref: ModelRef, command: &str) {
        if model_ref.backend != self.agent_backend.id() {
            let Some(choice) = AgentBackendChoice::from_id(&model_ref.backend) else {
                self.timeline.push_error(format!(
                    "unknown backend {:?} in {command} {model_ref}; expected roder, codex, claude-code, pi, or antigravity",
                    model_ref.backend
                ));
                return;
            };
            self.request_agent_backend_switch_with_model(choice, Some(model_ref));
            return;
        }

        match self.providers_list().await {
            Ok(list) => {
                let selected = list.providers.iter().find_map(|provider| {
                    if normalize_provider_id(&provider.id) != model_ref.provider {
                        return None;
                    }
                    if provider.models.is_empty() {
                        return Some((provider.id.clone(), model_ref.model_id.clone()));
                    }
                    provider
                        .models
                        .iter()
                        .find(|candidate| candidate.id == model_ref.model_id)
                        .map(|candidate| (provider.id.clone(), candidate.id.clone()))
                });
                if let Some((provider, model)) = selected {
                    self.select_provider_model_params(ProviderSelectParams {
                        backend: Some(model_ref.backend),
                        provider,
                        model: Some(model),
                        reasoning: None,
                        thread_id: Some(self.focused_thread_id().to_string()),
                    })
                    .await;
                } else {
                    self.timeline
                        .push_error(format!("model not found for {command} {model_ref}"));
                }
            }
            Err(err) => self.record_error(format!("providers/list failed: {err}")),
        }
    }

    pub(in crate::app) async fn run_agents_slash_command(&mut self) {
        match self.agents_list().await {
            Ok(result) if result.agents.is_empty() => {
                self.timeline.push_system("No configured subagents.");
                self.push_event("slash command: /agents".to_string());
            }
            Ok(result) => {
                let lines = result
                    .agents
                    .into_iter()
                    .map(|agent| {
                        let model = agent
                            .model
                            .as_deref()
                            .map(|model| format!(" [{model}]"))
                            .unwrap_or_default();
                        format!("{}{} - {}", agent.agent_type, model, agent.description)
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                self.timeline
                    .push_system(format!("Configured subagents:\n{lines}"));
                self.push_event("slash command: /agents".to_string());
            }
            Err(err) => self.record_error(format!("agents/list failed: {err}")),
        }
    }

    pub(in crate::app) async fn run_tasks_slash_command(&mut self) {
        match self.tasks_list().await {
            Ok(result) if result.tasks.is_empty() => {
                self.timeline.push_system("No background tasks.");
                self.push_event("slash command: /tasks".to_string());
            }
            Ok(result) => {
                let mut lines = vec!["Background tasks:".to_string()];
                for task in result.tasks {
                    let logs = self
                        .task_get(&task.task_id)
                        .await
                        .ok()
                        .map(|result| {
                            result
                                .logs
                                .into_iter()
                                .map(|entry| entry.chunk)
                                .collect::<String>()
                        })
                        .unwrap_or_default();
                    let tail = truncate(logs.trim(), 80);
                    let tail = if tail.is_empty() {
                        String::new()
                    } else {
                        format!(" - {tail}")
                    };
                    lines.push(format!(
                        "{}\t{}\t{:?}\t{}\tcreated:{} started:{} finished:{}{}",
                        short_id(&task.task_id),
                        task.executor_id,
                        task.state,
                        task.spec.kind,
                        task.created_at.unix_timestamp(),
                        task.started_at
                            .map(|timestamp| timestamp.unix_timestamp().to_string())
                            .unwrap_or_else(|| "-".to_string()),
                        task.finished_at
                            .map(|timestamp| timestamp.unix_timestamp().to_string())
                            .unwrap_or_else(|| "-".to_string()),
                        tail
                    ));
                }
                self.timeline.push_system(lines.join("\n"));
                self.push_event("slash command: /tasks".to_string());
            }
            Err(err) => self.record_error(format!("tasks/list failed: {err}")),
        }
    }

    pub(in crate::app) async fn run_remote_slash_command(&mut self, args: &str) {
        let action = args.split_whitespace().next().unwrap_or("status");
        let result = match action {
            "start" => self.remote_panel.start().await,
            "stop" => self.remote_panel.stop().await,
            "restart" => match self.remote_panel.stop().await {
                Ok(()) => self.remote_panel.start().await,
                Err(error) => Err(error),
            },
            // Now that the pairing persists, "regenerate" has to actually mint a
            // new token — a plain restart would hand back the same one.
            "regenerate" | "unpair" => self.remote_panel.rotate_pairing().await,
            "status" | "" => {
                if self.remote_panel.is_running() {
                    Ok(())
                } else {
                    self.remote_panel.start().await
                }
            }
            other => {
                self.timeline.push_error(format!(
                    "unknown /remote action: {other}. Use start, stop, restart, regenerate, unpair, or status."
                ));
                return;
            }
        };

        match result {
            Ok(()) => {
                self.timeline.push_system(
                    render_remote_panel_lines(&self.remote_panel.snapshot()).join("\n"),
                );
                self.push_event(format!("slash command: /remote {action}"));
            }
            Err(err) => self.record_error(format!("remote {action} failed: {err}")),
        }
    }

    pub(in crate::app) async fn expand_slash_command(
        &self,
        name: &str,
        arguments: &str,
    ) -> anyhow::Result<CommandsExpandResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("commands/expand")),
                method: "commands/expand".to_string(),
                params: Some(
                    serde_json::to_value(CommandsExpandParams {
                        name: name.to_string(),
                        arguments: arguments.to_string(),
                        workspace: None,
                    })
                    .unwrap(),
                ),
            })
            .await;
        decode_response(res)
    }

    pub(in crate::app) fn slash_command_matches(&self) -> Option<Vec<&CommandDescriptor>> {
        if !self.image_attachments.is_empty() {
            return None;
        }
        let input = composer_text(&self.composer);
        if !commands::should_show_menu(&input) {
            return None;
        }
        Some(commands::matching_commands(&self.command_catalog, &input))
    }
}
