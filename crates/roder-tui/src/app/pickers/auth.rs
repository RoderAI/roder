use super::super::*;

impl<C> TuiApp<C>
where
    C: AppClient,
{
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
