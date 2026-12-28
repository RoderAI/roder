use super::super::*;
use super::settings::WebSearchKey;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn apply_provider_list_defaults(&mut self, list: &ProvidersListResult) {
        if !matches!(
            self.agent_backend,
            AgentBackendChoice::Pi | AgentBackendChoice::ClaudeCode
        ) {
            self.provider.clone_from(&list.active_provider);
            self.model.clone_from(&list.active_model);
            self.reasoning_effort.clone_from(&list.active_reasoning);
        }
    }

    pub(in crate::app) async fn select_runner(
        &mut self,
        destination_id: String,
        provider_id: String,
    ) {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("runners/select")),
                method: "runners/select".to_string(),
                params: Some(
                    serde_json::to_value(RunnersSelectParams {
                        destination_id: destination_id.clone(),
                        provider_id: Some(provider_id.clone()),
                        config: serde_json::Value::Null,
                        manifest: roder_api::remote_runner::RunnerManifest::default(),
                    })
                    .unwrap(),
                ),
            })
            .await;
        match decode_response::<RunnersSelectResult>(res) {
            Ok(result) => {
                let label = runner::runner_status_label(result.active.as_ref());
                self.timeline.push_system(label);
                self.push_event(format!(
                    "runner selected: {destination_id} via {provider_id}"
                ));
            }
            Err(err) => self.record_error(format!("runners/select failed: {err}")),
        }
    }

    pub(in crate::app) async fn select_current_provider_menu_item(&mut self) {
        let Some(selected) = self.provider_state.selected() else {
            self.show_provider_popup = false;
            return;
        };
        let Some(item) = self.filtered_provider_menu_items().get(selected).cloned() else {
            self.show_provider_popup = false;
            return;
        };

        match item {
            ProviderMenuItem::Models => {
                self.open_models_submenu();
            }
            ProviderMenuItem::Providers => {
                self.open_providers_submenu();
            }
            ProviderMenuItem::AgentBackends => {
                self.open_agent_backend_submenu();
            }
            ProviderMenuItem::AgentBackend { choice, .. }
            | ProviderMenuItem::SwitchBackend(choice) => {
                self.request_agent_backend_switch(choice);
            }
            ProviderMenuItem::Settings => {
                self.open_settings_submenu();
            }
            ProviderMenuItem::RoadmapMode => {
                self.show_provider_popup = false;
                self.enter_roadmap_mode(None);
            }
            ProviderMenuItem::RunnerSettings => {
                self.open_runners_submenu().await;
            }
            ProviderMenuItem::SpinnerSettings => {
                self.open_spinner_submenu();
            }
            ProviderMenuItem::WebSearchSettings => {
                self.open_web_search_submenu();
            }
            ProviderMenuItem::ImageModelSettings => {
                self.open_image_models_submenu().await;
            }
            ProviderMenuItem::ImageModel(choice) => {
                self.choose_image_model(choice).await;
            }
            ProviderMenuItem::VoiceModelSettings => {
                self.open_voice_models_submenu().await;
            }
            ProviderMenuItem::ShellSettings(_) => {
                self.open_shell_submenu();
            }
            ProviderMenuItem::ContextWindowSettings(_) => {
                self.context_settings.begin_edit();
                self.provider_popup_screen = ProviderPopupScreen::ContextWindow;
            }
            ProviderMenuItem::ThemesSettings => {
                self.open_themes_submenu();
            }
            ProviderMenuItem::MarketplacesSettings => {
                self.open_marketplaces_submenu();
            }
            ProviderMenuItem::McpServers => {
                self.open_mcp_servers();
            }
            ProviderMenuItem::McpServer(server) => {
                self.open_mcp_server(server.name);
            }
            ProviderMenuItem::McpAction(action) => {
                self.run_mcp_action(action);
            }
            ProviderMenuItem::McpAdd => {
                self.start_adding_mcp_server();
            }
            ProviderMenuItem::PluginBrowser => {
                self.open_plugin_browser().await;
            }
            ProviderMenuItem::ResumeThreads => {
                self.open_resume_submenu().await;
            }
            ProviderMenuItem::Theme(id) => {
                self.select_theme(id);
            }
            ProviderMenuItem::MarketplaceInstallDefault { selection, .. } => {
                self.show_provider_popup = false;
                self.composer = composer_textarea(self.theme);
                self.composer
                    .insert_str(format!("/marketplace install-default {selection}"));
            }
            ProviderMenuItem::MarketplaceDefault { id, .. } => {
                self.show_provider_popup = false;
                self.composer = composer_textarea(self.theme);
                self.composer
                    .insert_str(format!("/marketplace refresh {id}"));
            }
            ProviderMenuItem::Spinner(spinner) => {
                self.select_working_spinner(spinner);
            }
            ProviderMenuItem::WebSearchMode(mode) => {
                self.set_web_search_mode(mode).await;
            }
            ProviderMenuItem::WebSearchProvider(status) => {
                self.open_web_search_key_prompt(&status.id);
            }
            ProviderMenuItem::UseWebSearchProvider(provider) => {
                if self
                    .set_web_search_external_provider(provider, WebSearchKey::Keep)
                    .await
                {
                    self.close_api_key_prompt().await;
                }
            }
            ProviderMenuItem::UseWebSearchEnvKey { provider, .. } => {
                if self
                    .set_web_search_external_provider(provider, WebSearchKey::Environment)
                    .await
                {
                    self.close_api_key_prompt().await;
                }
            }
            ProviderMenuItem::OpenApiKeyPage(_) => {
                self.open_api_key_page();
            }
            ProviderMenuItem::VoiceModel(choice) => {
                self.show_provider_popup = false;
                self.set_voice_model(choice.provider_id, choice.model_id);
            }
            ProviderMenuItem::ShellChoice(shell) => {
                self.set_command_shell(shell).await;
            }
            ProviderMenuItem::SearchIndexToggle(enabled) => {
                self.set_search_index_enabled(!enabled).await;
            }
            ProviderMenuItem::MessageFoldingToggle(enabled) => {
                self.set_timeline_message_folding(!enabled);
            }
            ProviderMenuItem::StreamAnimationSettings(_) => {
                self.open_stream_animation_submenu();
            }
            ProviderMenuItem::StreamAnimation(animation) => {
                self.select_stream_animation(animation);
            }
            ProviderMenuItem::FileBackedDynamicContextToggle(enabled) => {
                self.set_file_backed_dynamic_context(!enabled).await;
            }
            ProviderMenuItem::DefaultMode(mode) => {
                self.set_default_mode(mode).await;
            }
            ProviderMenuItem::Provider(provider) => {
                self.select_provider(provider).await;
            }
            ProviderMenuItem::Model(option) => {
                self.select_provider_model(option).await;
            }
            ProviderMenuItem::Section(_)
            | ProviderMenuItem::McpNote(_)
            | ProviderMenuItem::McpTool(_) => {}
            ProviderMenuItem::Reasoning(option) => {
                self.select_provider_model_params(ProviderSelectParams {
                    backend: Some(self.agent_backend.id().to_string()),
                    provider: option.provider_id,
                    model: Some(option.model_id),
                    reasoning: Some(option.effort),
                    thread_id: Some(self.focused_thread_id().to_string()),
                })
                .await;
            }
            ProviderMenuItem::Runner {
                destination_id,
                provider_id,
                ..
            } => {
                self.show_provider_popup = false;
                self.select_runner(destination_id, provider_id).await;
            }
            ProviderMenuItem::Thread(thread) => {
                self.show_provider_popup = false;
                self.load_thread(thread.id).await;
            }
            ProviderMenuItem::Back => {
                self.close_or_back_provider_popup().await;
            }
        }
    }

    pub(in crate::app) async fn select_provider_model(&mut self, option: ProviderOption) {
        if let Some(option_id) = option.routing_option_id.clone() {
            self.select_model_params(
                ModelSelectParams {
                    selection: ModelSelectChoice::Auto { option_id },
                    thread_id: Some(self.focused_thread_id().to_string()),
                },
                true,
            )
            .await;
            return;
        }
        if !option.reasoning_options.is_empty() {
            self.open_reasoning_submenu(option);
            return;
        }
        let params = ProviderSelectParams {
            backend: Some(self.agent_backend.id().to_string()),
            provider: option.provider_id,
            model: Some(option.model_id),
            reasoning: option.default_reasoning,
            thread_id: Some(self.focused_thread_id().to_string()),
        };
        self.select_provider_model_params(params).await;
    }

    pub(in crate::app) async fn select_provider(&mut self, provider: ProviderChoice) {
        if provider.auth_type == ProviderAuthType::ApiKey && !provider.authenticated {
            self.open_api_key_prompt(ApiKeyTarget::Provider(provider));
            return;
        }
        if provider.auth_type == ProviderAuthType::OAuth && !provider.authenticated {
            let Some(auth_flow) = ProviderAuthFlow::for_provider(&provider.provider_id) else {
                self.record_error(format!(
                    "provider {} requires OAuth; no login flow is available",
                    provider.provider_id
                ));
                self.show_provider_popup = false;
                return;
            };
            if !self.run_provider_auth(auth_flow).await {
                return;
            }
        }
        let params = ProviderSelectParams {
            backend: Some(self.agent_backend.id().to_string()),
            provider: provider.provider_id,
            model: provider.default_model,
            reasoning: None,
            thread_id: Some(self.focused_thread_id().to_string()),
        };
        self.select_provider_model_params(params).await;
    }

    pub(in crate::app) async fn select_provider_model_params(
        &mut self,
        params: ProviderSelectParams,
    ) {
        let persist_as_default = params.model.is_some();
        self.select_model_params(
            ModelSelectParams {
                selection: ModelSelectChoice::Manual {
                    backend: params
                        .backend
                        .or_else(|| Some(self.agent_backend.id().to_string())),
                    provider: params.provider,
                    model: params.model,
                    reasoning: params.reasoning,
                },
                thread_id: params.thread_id,
            },
            persist_as_default,
        )
        .await;
    }

    pub(in crate::app) async fn select_model_params(
        &mut self,
        mut params: ModelSelectParams,
        persist_as_default: bool,
    ) {
        if matches!(
            self.agent_backend,
            AgentBackendChoice::Pi | AgentBackendChoice::ClaudeCode
        ) {
            // A delegated selection is applied to the running thread. Use the
            // confirmed settings from that request for the model picker.
            if params.thread_id.is_none() {
                params.thread_id = Some(self.focused_thread_id().to_owned());
            }
            self.apply_model_selection(params, None).await;
            return;
        }
        let focused_thread_id = (persist_as_default && !self.keep_default_model)
            .then(|| params.thread_id.take())
            .flatten();
        self.apply_model_selection(params, focused_thread_id).await;
    }

    pub(in crate::app) async fn apply_model_selection(
        &mut self,
        params: ModelSelectParams,
        focused_thread_id: Option<String>,
    ) {
        match self.send_model_select(params.clone()).await {
            Ok(selected) => {
                self.native_models.set_route(Some(&selected.selection_mode));
                self.provider = selected.provider.clone();
                self.model = selected.model.clone();
                self.reasoning_effort = selected.reasoning.clone();
                self.model_context_window =
                    context_window_from_options(&self.model_options, &self.provider, &self.model)
                        .or_else(|| context_window_for_provider_model(&self.provider, &self.model));
                if let Some(thread_id) = focused_thread_id {
                    let mut thread_params = params;
                    thread_params.thread_id = Some(thread_id);
                    if let Err(err) = self.send_model_select(thread_params).await {
                        self.record_error(format!("model/select thread update failed: {err}"));
                        self.show_provider_popup = false;
                        return;
                    }
                }
                let selection_label = model_selection_mode_label(
                    &selected.selection_mode,
                    &selected.backend,
                    &self.provider,
                    &self.model,
                );
                let kept_default = if self.keep_default_model {
                    " Your default model stays the same."
                } else {
                    ""
                };
                self.timeline.push_terminal_notice(format!(
                    "switched model to {selection_label} with reasoning {}.{kept_default}",
                    self.reasoning_effort
                ));
                self.push_event(format!(
                    "model selected: {selection_label} ({})",
                    self.reasoning_effort
                ));
                self.show_provider_popup = false;
                self.pending_reasoning_model = None;
            }
            Err(err) => {
                self.record_error(format!("model/select failed: {err}"));
                self.show_provider_popup = false;
            }
        }
    }

    pub(in crate::app) async fn send_model_select(
        &self,
        params: ModelSelectParams,
    ) -> anyhow::Result<ModelSelectResult> {
        decode_response(
            self.client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("model/select")),
                    method: "model/select".to_string(),
                    params: Some(serde_json::to_value(params).unwrap()),
                })
                .await,
        )
    }
}
