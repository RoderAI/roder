use super::super::*;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn provider_auth_failed(kind: Option<&str>, message: &str) -> bool {
        if let Some(kind) = kind {
            return kind
                == roder_api::provider_error::ProviderFailureKind::Authentication.retry_cause();
        }
        // External backends can still send untyped turn failures.
        let message = message.to_ascii_lowercase();
        [
            "oauth access token has expired",
            "oauth session expired",
            "sign in with claude auth login",
            "login reached its time limit",
            "refresh_token_expired",
            "refresh_token_reused",
            "invalid_api_key",
            "authentication_error",
            "api error: 401",
        ]
        .iter()
        .any(|marker| message.contains(marker))
    }

    fn auth_target(&self) -> &str {
        match self.agent_backend {
            AgentBackendChoice::ClaudeCode => "claude-code",
            AgentBackendChoice::Codex => "codex",
            _ => &self.provider,
        }
    }

    fn external_login(&self, target: &str) -> Option<&'static str> {
        match target {
            "claude-code" => Some("claude auth login"),
            "codex" if self.agent_backend == AgentBackendChoice::Codex => Some("codex login"),
            _ => None,
        }
    }

    pub(in crate::app) fn offer_auth_recovery(&mut self, thread_id: String) {
        let target = self.auth_target();
        let login = match self.external_login(target) {
            Some(command) => format!("Run `{command}` in another terminal on the backend host"),
            None if target == "auto" => "Use /auth <provider> to sign in".to_string(),
            None => "Use /auth to sign in".to_string(),
        };
        let mut notice = format!("Authentication failed ({target}). {login} or /model to switch.");
        if let Some(mut prompt) = self
            .last_user_prompt
            .clone()
            .filter(|p| p.thread_id.as_deref().is_none_or(|id| id == thread_id))
        {
            // A started turn consumed the old request ID. Hold follow-ups behind
            // the failed input until the user explicitly retries or discards it.
            prompt.renew_client_id();
            self.prompt_admission.retain_recovery(thread_id, prompt);
            notice.push_str(
                " Review prior actions, then /retry to resend or /retry discard to skip.",
            );
        }
        self.timeline.push_error(notice);
    }

    pub(in crate::app) async fn run_auth_slash_command(&mut self, args: &str) {
        let target = match args.trim() {
            "" => self.auth_target().to_owned(),
            id => id.to_ascii_lowercase(),
        };
        if let Some(command) = self.external_login(&target) {
            self.timeline.push_system(format!(
                "Run `{command}` in another terminal on the backend host, then use /retry here."
            ));
        } else if let Some(flow) = ProviderAuthFlow::for_provider(&target) {
            if self.native_models.login.is_some() {
                self.timeline.push_system("Sign-in already in progress.");
                return;
            }
            self.timeline.push_system(format!(
                "Opening browser for {} sign-in.",
                flow.display_name
            ));
            self.start_sign_in(&target);
        } else {
            let list = match self.providers_list().await {
                Ok(list) => list,
                Err(err) => {
                    self.record_error(format!("providers/list failed: {err}"));
                    return;
                }
            };
            if let Some(provider) = list
                .providers
                .iter()
                .find(|p| p.id == target && p.auth_type == ProviderAuthType::ApiKey)
            {
                self.show_provider_popup = true;
                self.open_provider_api_key_prompt(provider_choice_from_descriptor(provider));
            } else {
                self.record_error(
                    "Choose a provider with /auth <provider> or switch with /model.".into(),
                );
            }
        }
    }

    pub(in crate::app) async fn clear_or_logout_provider(&mut self, provider: ProviderChoice) {
        if provider.auth_type == ProviderAuthType::OAuth {
            if let Some(auth_flow) = ProviderAuthFlow::for_provider(&provider.provider_id) {
                let res = self
                    .client
                    .send_request(JsonRpcRequest {
                        jsonrpc: "2.0".to_string(),
                        id: Some(serde_json::json!(auth_flow.logout_method)),
                        method: auth_flow.logout_method.to_string(),
                        params: None,
                    })
                    .await;
                match decode_response::<serde_json::Value>(res) {
                    Ok(_) => {
                        self.timeline
                            .push_system(format!("Logged out of {}.", auth_flow.display_name));
                        self.push_event(format!("logged out of: {}", provider.provider_id));
                    }
                    Err(err) => {
                        self.record_error(format!("Logout failed: {err}"));
                    }
                }
            } else {
                self.record_error(format!(
                    "provider {} requires OAuth; no logout flow is available",
                    provider.provider_id
                ));
            }
        } else if provider.auth_type == ProviderAuthType::ApiKey {
            let res = self
                .client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("providers/clear")),
                    method: "providers/clear".to_string(),
                    params: Some(
                        serde_json::to_value(ProviderClearParams {
                            provider: provider.provider_id.clone(),
                        })
                        .unwrap(),
                    ),
                })
                .await;
            match decode_response::<ProviderClearResult>(res) {
                Ok(_) => {
                    self.timeline
                        .push_system(format!("Cleared API key for {}.", provider.name));
                    self.push_event(format!("provider cleared: {}", provider.provider_id));
                }
                Err(err) => {
                    self.record_error(format!("providers/clear failed: {err}"));
                }
            }
        }

        // Refresh the provider list
        if let Err(err) = self.refresh_providers_list().await {
            self.record_error(format!("Failed to refresh providers: {err}"));
            self.show_provider_popup = false;
            return;
        }

        // Recreate the providers submenu
        let saved_selected = self.provider_state.selected();
        self.provider_menu_items = providers_menu_items(&self.provider_choices);
        if let Some(sel) = saved_selected {
            if sel < self.provider_menu_items.len() {
                self.provider_state.select(Some(sel));
            } else if !self.provider_menu_items.is_empty() {
                self.provider_state
                    .select(Some(self.provider_menu_items.len() - 1));
            } else {
                self.provider_state.select(None);
            }
        }
    }

    pub(in crate::app) fn open_provider_api_key_prompt(&mut self, provider: ProviderChoice) {
        self.provider_popup_screen = ProviderPopupScreen::ApiKey;
        self.provider_menu_filter.clear();
        self.provider_menu_items = Vec::new();
        let api_key_url = provider_api_key_url(&provider.provider_id);
        self.timeline.push_system(format!(
            "open {api_key_url} and copy an API key for {}.",
            provider.name,
        ));
        self.pending_api_key_provider = Some(provider);
        self.provider_state.select(None);
    }

    pub(in crate::app) async fn open_provider_api_key_url(&mut self) {
        let Some(provider) = self.pending_api_key_provider.as_ref() else {
            return;
        };
        let url = provider_api_key_url(&provider.provider_id);
        match browser::open_url(url).await {
            Ok(()) => self.push_event(format!("opened {} API keys", provider.name)),
            Err(err) => self.record_error(format!("failed to open {url}: {err}")),
        }
    }

    pub(in crate::app) async fn submit_provider_api_key(&mut self) {
        let api_key = self.provider_menu_filter.trim().to_string();
        if api_key.is_empty() {
            self.record_error("API key is required.".to_string());
            return;
        }
        let Some(provider) = self.pending_api_key_provider.clone() else {
            self.close_or_back_provider_popup();
            return;
        };
        let provider_id = provider.provider_id.clone();
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("providers/configure")),
                method: "providers/configure".to_string(),
                params: Some(
                    serde_json::to_value(ProviderConfigureParams {
                        provider: provider_id.clone(),
                        api_key,
                    })
                    .unwrap(),
                ),
            })
            .await;
        match decode_response::<ProviderConfigureResult>(res) {
            Ok(_) => {
                self.timeline
                    .push_system(format!("configured API key for {}.", provider.name));
                self.push_event(format!("provider configured: {provider_id}"));
                self.provider_menu_filter.clear();
                self.pending_api_key_provider = None;
                self.open_provider_popup().await;
            }
            Err(err) => {
                self.record_error(format!("providers/configure failed: {err}"));
                self.show_provider_popup = false;
            }
        }
    }

    pub(in crate::app) async fn run_provider_auth(&mut self, flow: ProviderAuthFlow) -> bool {
        self.timeline.push_system(format!(
            "opening browser for {} sign-in.",
            flow.display_name
        ));
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!(flow.login_method)),
                method: flow.login_method.to_string(),
                params: None,
            })
            .await;
        match decode_response::<ProviderAuthResult>(res) {
            Ok(result) => {
                self.timeline.push_system(
                    provider_auth_message(
                        flow.display_name,
                        flow.logout_method,
                        flow.login_method,
                        &result,
                    )
                    .replace("system: ", ""),
                );
                self.push_event(format!(
                    "{} auth: {}",
                    flow.provider_id,
                    provider_auth_event(&result)
                ));
                true
            }
            Err(err) => {
                self.record_error(format!("{} auth failed: {err}", flow.display_name));
                self.show_provider_popup = false;
                false
            }
        }
    }
}
