use super::*;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) fn palette_model_option(
        &self,
        provider: &str,
        model: &str,
    ) -> Option<&ProviderOption> {
        self.model_options.iter().find(|option| {
            option.routing_option_id.is_none()
                && option.provider_id == provider
                && option.model_id == model
        })
    }

    pub(super) async fn execute_selected_palette_action(
        &mut self,
        host: Option<&mut NativeSurface>,
    ) {
        let matches = self.palette_matches();
        let selected = self.palette_state.selected().unwrap_or(0);
        let action = matches.get(selected).map(|matched| {
            let mut action = matched.entry.action.clone();
            if host.is_none() && self.native_models.picker == Some("models") {
                self.apply_model_effort(&mut action);
            }
            action
        });
        let recent = matches.get(selected).and_then(|matched| {
            (self.native_models.picker == Some("models")).then(|| matched.entry.item.id.clone())
        });
        drop(matches);

        let Some(action) = action else {
            if !self.native_model_picker_open() {
                self.close_palette();
            }
            return;
        };
        if let Some(id) = recent {
            self.accept_palette_action(action.clone(), host).await;
            if self.native_entry_active(&action) {
                self.native_models.recent.retain(|item| item != &id);
                self.native_models.recent.insert(0, id);
                self.native_models.recent.truncate(8);
            }
        } else {
            self.accept_palette_action(action, host).await;
        }
    }

    pub(super) async fn accept_palette_action(
        &mut self,
        mut action: PaletteAction,
        host: Option<&mut NativeSurface>,
    ) {
        let mut slider = None;
        if host.is_some()
            && let PaletteAction::SwitchModel {
                provider,
                model,
                reasoning,
            } = &mut action
            && reasoning.is_none()
            && let Some(option) = self.palette_model_option(provider, model)
            && let Some(index) = self.model_row_effort_index(option)
        {
            // Selecting a model commits it. The slider only edits effort.
            if option.reasoning_options.len() > 1 {
                if self.native_model_active(option)
                    && self.native_effort_index(option) == Some(index)
                {
                    self.show_native_efforts(option.clone());
                    return;
                }
                slider = Some(option.clone());
            }
            *reasoning = Some(option.reasoning_options[index].effort.clone());
        }
        let switching = self.native_model_picker_open();
        let switch_project =
            !self.flash && self.palette_source_filter.as_deref() == Some("projects");
        self.close_palette();
        if switch_project && let PaletteAction::SwitchThread(thread_id) = action {
            if thread_id != self.focused_thread_id() {
                self.resume_in_project(thread_id, true).await;
            }
            return;
        }
        if switching && let Some(host) = host {
            self.publish_switching_model(host);
        }
        self.execute_palette_action(action).await;
        if let Some(option) = slider
            && self.native_model_active(&option)
        {
            self.show_native_efforts(option);
        }
    }

    pub(super) async fn execute_palette_action(&mut self, action: PaletteAction) {
        match action {
            PaletteAction::UseBackend(id) => {
                if !composer_text(&self.composer).is_empty() || !self.image_attachments.is_empty() {
                    self.record_error("Save or clear your draft before changing agents.".into());
                } else if let Some(backend) = AgentBackendChoice::from_id(&id) {
                    self.request_agent_backend_switch(backend);
                }
            }
            PaletteAction::SignIn(id) => self.start_sign_in(&id),
            PaletteAction::SendCommand(command) => {
                let invocation = format!("/{command}");
                if let Some((name, args)) =
                    commands::command_invocation(&invocation, &self.command_catalog)
                {
                    self.run_slash_command_invocation(name, args).await;
                } else {
                    self.composer = composer_textarea(self.theme);
                    self.composer.insert_str(format!("/{command} "));
                }
            }
            PaletteAction::SwitchThread(thread_id) => {
                self.load_thread(thread_id).await;
            }
            PaletteAction::WorkerDetails(text) => self.timeline.push_terminal_notice(text),
            PaletteAction::BranchPiThread {
                thread_id,
                from_turn_id,
            } => {
                self.branch_pi_thread(thread_id, from_turn_id).await;
            }
            PaletteAction::SelectModelRoute(option_id) => {
                self.select_model_params(
                    ModelSelectParams {
                        selection: ModelSelectChoice::Auto { option_id },
                        thread_id: Some(self.focused_thread_id().to_owned()),
                    },
                    true,
                )
                .await;
            }
            PaletteAction::SwitchModel {
                provider,
                model,
                reasoning,
            } => {
                if reasoning.is_none()
                    && let Some(option) = self.palette_model_option(&provider, &model).cloned()
                {
                    self.select_provider_model(option).await;
                } else {
                    self.select_provider_model_params(ProviderSelectParams {
                        backend: Some(self.agent_backend.id().to_string()),
                        provider,
                        model: Some(model),
                        reasoning,
                        thread_id: Some(self.focused_thread_id().to_string()),
                    })
                    .await;
                }
            }
            PaletteAction::SetPolicyMode(mode) => {
                self.set_policy_mode(mode, "palette mode switcher").await;
            }
            PaletteAction::SetWebSearchMode(mode) => {
                self.set_web_search_mode(mode).await;
            }
            PaletteAction::SetWebSearchProvider(provider) => {
                self.set_web_search_external_provider(provider).await;
            }
            PaletteAction::SetSearchIndexEnabled(enabled) => {
                self.set_search_index_enabled(enabled).await;
            }
            PaletteAction::SetShell(shell) => {
                self.set_command_shell(shell).await;
            }
            PaletteAction::SetVoiceModel { provider, model } => {
                self.set_voice_model(provider, model);
            }
            PaletteAction::SetSkillEnabled { selector, enabled } => {
                self.set_skill_enabled(selector, enabled).await;
            }
            PaletteAction::SetSkillExposure { selector, exposure } => {
                self.set_skill_exposure(selector, exposure).await;
            }
            PaletteAction::SelectRunner {
                destination_id,
                provider_id,
            } => {
                self.select_runner(destination_id, provider_id).await;
            }
            PaletteAction::InsertComposerText(text) => {
                self.composer = composer_textarea(self.theme);
                self.composer.insert_str(text);
            }
            PaletteAction::SetTheme(id) => {
                self.apply_theme_by_id(&id);
            }
            PaletteAction::OpenPluginBrowser => {
                self.open_plugin_browser().await;
            }
            PaletteAction::OpenChromePanel => {
                self.open_chrome_panel().await;
            }
            PaletteAction::ChromePair => {
                self.chrome_pair_oneclick().await;
            }
            PaletteAction::OpenSkillsManager => {
                self.palette_query.clear();
                self.palette_source_filter = Some("skills".to_string());
                self.populate_palette().await;
            }
            PaletteAction::OpenRoadmapMode => {
                self.enter_roadmap_mode(None);
            }
            PaletteAction::ShowAutomationsStatus => {
                self.show_automations_status().await;
            }
            PaletteAction::ShowProcesses => {
                self.show_processes(false).await;
            }
            PaletteAction::ShowProcessDetail(process_id) => {
                self.show_process_detail(&process_id).await;
            }
            PaletteAction::StopProcess(process_id) => {
                self.stop_process(&process_id, Some("palette stop")).await;
            }
        }
    }

    /// Live-switch the active theme. Reloads the stylesheet, restyles every
    /// composed widget, and persists the choice for next launch. Failures
    /// (unknown id, parse error, unwritable state file) surface in the event
    /// log instead of crashing.
    pub(in crate::app) fn apply_theme_by_id(&mut self, id: &str) {
        if !self.load_session_theme(id) {
            self.push_event(format!("theme: cannot load {id} (not found or bad CSS)"));
            return;
        }
        if let Err(err) = crate::theme::write_active_theme(id) {
            self.push_event(format!("theme: persist failed: {err}"));
        }
        self.push_event(format!("theme: switched to {id}"));
    }

    pub(in crate::app) fn follow_system_theme(&mut self, dark: bool) {
        let current = self.active_theme_id.as_deref().unwrap_or("default");
        let target = match (current, dark) {
            ("default", false) => "light".to_owned(),
            ("light", true) => "default".to_owned(),
            ("dracula" | "tokyo-night", false) => format!("{current}-light"),
            ("dracula-light" | "tokyo-night-light", true) => {
                current.trim_end_matches("-light").to_owned()
            }
            (_, true) if current.ends_with("-light") => {
                format!("{}-dark", current.trim_end_matches("-light"))
            }
            (_, false) if current.ends_with("-dark") => {
                format!("{}-light", current.trim_end_matches("-dark"))
            }
            _ => return,
        };
        // A standalone custom theme stays intact if its counterpart isn't installed.
        self.load_session_theme(&target);
    }

    // Each tab resolves project overrides independently. Keep the textarea
    // intact so switching colors preserves the draft, selection and undo stack.
    pub(super) fn load_session_theme(&mut self, id: &str) -> bool {
        let Some(overrides) = crate::theme::load_theme_by_id(&self.project.theme_directories(), id)
        else {
            return false;
        };
        self.theme = Theme::for_terminal().with_overrides(&overrides);
        self.active_theme_id = Some(id.to_owned());
        true
    }

    pub(super) fn palette_source_enabled(&self, source_id: &str) -> bool {
        self.enabled_palette_sources.is_empty() || self.enabled_palette_sources.contains(source_id)
    }

    pub(super) async fn marketplaces_list(&self) -> anyhow::Result<MarketplacesListResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("marketplaces/list")),
                method: "marketplaces/list".to_string(),
                params: None,
            })
            .await;
        decode_response(res)
    }

    pub(super) async fn packages_list(&self) -> anyhow::Result<PackagesListResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("packages/list")),
                method: "packages/list".to_string(),
                params: None,
            })
            .await;
        decode_response(res)
    }
}
