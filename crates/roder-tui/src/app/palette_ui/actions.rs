use super::*;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn execute_selected_palette_action(&mut self) {
        let matches = self.palette_matches();
        let selected = self.palette_state.selected().unwrap_or(0);
        let action = matches
            .get(selected)
            .map(|matched| matched.entry.action.clone());
        drop(matches);

        let Some(action) = action else {
            self.show_palette = false;
            return;
        };
        self.show_palette = false;
        self.execute_palette_action(action).await;
    }

    pub(super) async fn execute_palette_action(&mut self, action: PaletteAction) {
        match action {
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
                if let Some(effort) = reasoning {
                    self.select_provider_model_params(ProviderSelectParams {
                        backend: Some(self.agent_backend.id().to_string()),
                        provider,
                        model: Some(model),
                        reasoning: Some(effort),
                        thread_id: Some(self.focused_thread_id().to_string()),
                    })
                    .await;
                } else {
                    // Match Ctrl+P model picker: open the thinking submenu when
                    // the model advertises efforts (including max).
                    match self.providers_list().await {
                        Ok(list) => {
                            self.model_options = provider_options_from_list(&list);
                            self.provider_choices = provider_choices_from_list(&list);
                            if let Some(option) = self
                                .model_options
                                .iter()
                                .find(|option| {
                                    option.routing_option_id.is_none()
                                        && option.provider_id == provider
                                        && option.model_id == model
                                })
                                .cloned()
                            {
                                self.select_provider_model(option).await;
                            } else {
                                self.select_provider_model_params(ProviderSelectParams {
                                    backend: Some(self.agent_backend.id().to_string()),
                                    provider,
                                    model: Some(model),
                                    reasoning: None,
                                    thread_id: Some(self.focused_thread_id().to_string()),
                                })
                                .await;
                            }
                        }
                        Err(err) => {
                            self.record_error(format!("providers/list failed: {err}"));
                            self.select_provider_model_params(ProviderSelectParams {
                                backend: Some(self.agent_backend.id().to_string()),
                                provider,
                                model: Some(model),
                                reasoning: None,
                                thread_id: Some(self.focused_thread_id().to_string()),
                            })
                            .await;
                        }
                    }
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
        match crate::theme::load_theme_by_id(&default_directories(), id) {
            Some(overrides) => {
                let new_theme = Theme::for_terminal().with_overrides(&overrides);
                self.theme = new_theme;
                self.composer = composer_textarea(self.theme);
                self.active_theme_id = Some(id.to_string());
                if let Err(err) = crate::theme::write_active_theme(id) {
                    self.push_event(format!("theme: persist failed: {err}"));
                }
                self.push_event(format!("theme: switched to {id}"));
            }
            None => {
                self.push_event(format!("theme: cannot load {id} (not found or bad CSS)"));
            }
        }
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
