//! The API key screen, shared by model, web search and image providers.

use super::super::*;
use super::settings::WebSearchKey;

/// What a pasted key is for.
#[derive(Debug, Clone)]
pub(in crate::app) enum ApiKeyTarget {
    Provider(ProviderChoice),
    WebSearch(WebSearchProviderStatus),
    Images(ImageModelChoice),
}

impl ApiKeyTarget {
    pub(in crate::app) fn name(&self) -> String {
        match self {
            Self::Provider(provider) => provider.name.clone(),
            Self::WebSearch(status) => web_search_provider_name(&status.id),
            Self::Images(choice) => match choice.key_provider() {
                Some("gemini") => "Google Gemini".to_string(),
                Some("openai") => "OpenAI".to_string(),
                _ => choice.provider_id.clone(),
            },
        }
    }

    fn has_key(&self) -> bool {
        match self {
            Self::Provider(provider) => provider.authenticated,
            Self::WebSearch(status) => status.configured,
            Self::Images(choice) => choice.configured,
        }
    }

    pub(in crate::app) fn url(&self) -> Option<&'static str> {
        match self {
            Self::Provider(provider) => provider_api_key_url(&provider.provider_id),
            Self::WebSearch(status) => web_search_api_key_url(&status.id),
            Self::Images(choice) => choice.key_provider().and_then(provider_api_key_url),
        }
    }

    pub(in crate::app) fn menu_items(&self) -> Vec<ProviderMenuItem> {
        let mut items = Vec::new();
        if let Self::WebSearch(status) = self
            && status.configured
            && !status.active
        {
            items.push(ProviderMenuItem::UseWebSearchProvider(status.id.clone()));
        }
        items.extend(self.url().map(ProviderMenuItem::OpenApiKeyPage));
        if let Self::WebSearch(status) = self
            && let Some(env) = status.api_key_env.clone()
        {
            if !status.api_key_env_set {
                items.push(ProviderMenuItem::Section(format!(
                    "Or set {env} and restart Roder"
                )));
            } else if status.api_key_saved {
                items.push(ProviderMenuItem::UseWebSearchEnvKey {
                    provider: status.id.clone(),
                    env,
                });
            }
        }
        items.push(ProviderMenuItem::Back);
        items
    }
}

/// The page where each model provider creates API keys. Custom providers have no known page.
pub(in crate::app) fn provider_api_key_url(provider_id: &str) -> Option<&'static str> {
    Some(match provider_id {
        "anthropic" => "https://platform.claude.com/settings/keys",
        "bedrock" => "https://console.aws.amazon.com/bedrock/home#/api-keys",
        "cursor" => "https://cursor.com/dashboard/integrations",
        "deepseek" => "https://platform.deepseek.com/api_keys",
        "fireworks" => "https://app.fireworks.ai/settings/users/api-keys",
        "gemini" => "https://aistudio.google.com/api-keys",
        "hopper" => "https://withhopper.com/console/keys",
        "openai" => "https://platform.openai.com/api-keys",
        "opencode" | "opencode-go" => "https://opencode.ai/auth",
        "openrouter" => "https://openrouter.ai/settings/keys",
        "roder-cloud" => "https://roder.cloud",
        "synthetic" => "https://synthetic.new/user-settings/api",
        "xai" => "https://console.x.ai/team/default/api-keys",
        "xiaomi-mimo" => "https://platform.xiaomimimo.com/console/api-keys",
        "xiaomi-mimo-token-plan" => "https://platform.xiaomimimo.com/console/plan-manage",
        _ => return None,
    })
}

pub(in crate::app) fn web_search_api_key_url(provider: &str) -> Option<&'static str> {
    Some(match provider {
        "firecrawl" => "https://www.firecrawl.dev/app/api-keys",
        // Tavily lists keys on its dashboard home page.
        "tavily" => "https://app.tavily.com/home",
        "perplexity" => "https://console.perplexity.ai/project/keys",
        "parallel" => "https://platform.parallel.ai/settings?tab=api-keys",
        "synthetic" => "https://synthetic.new/user-settings/api",
        _ => return None,
    })
}

pub(in crate::app) fn api_key_input_line(key: &str, replaces: bool, theme: Theme) -> Line<'static> {
    let mut spans = vec![Span::styled(" key ", theme.accent())];
    if !key.trim().is_empty() {
        spans.push(Span::styled("[api key hidden]", theme.text()));
        spans.push(Span::styled("  Enter to save", theme.muted()));
    } else if replaces {
        spans.push(Span::styled(
            "paste a new key to replace the current one",
            theme.muted(),
        ));
    } else {
        spans.push(Span::styled("paste API key", theme.muted()));
    }
    Line::from(spans)
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn open_api_key_prompt(&mut self, target: ApiKeyTarget) {
        self.show_provider_popup = true;
        self.provider_popup_screen = ProviderPopupScreen::ApiKey;
        self.provider_menu_filter.clear();
        self.provider_menu_items = target.menu_items();
        self.pending_api_key = Some(target);
        self.select_provider_menu_index(first_selectable_provider_menu_index(
            &self.provider_menu_items,
        ));
    }

    /// Provider clicked or chosen in the web search menu.
    pub(in crate::app) fn open_web_search_key_prompt(&mut self, provider: &str) {
        if let Some(status) = self
            .web_search_providers
            .iter()
            .find(|status| status.id == provider)
            .cloned()
        {
            self.open_api_key_prompt(ApiKeyTarget::WebSearch(status));
        }
    }

    pub(in crate::app) fn api_key_input_line(&self) -> Line<'static> {
        let replaces = self
            .pending_api_key
            .as_ref()
            .is_some_and(ApiKeyTarget::has_key);
        api_key_input_line(&self.provider_menu_filter, replaces, self.theme)
    }

    /// The key screen's provider, or the one highlighted in a provider list.
    pub(in crate::app) fn current_api_key_target(&self) -> Option<ApiKeyTarget> {
        if self.provider_popup_screen == ProviderPopupScreen::ApiKey {
            return self.pending_api_key.clone();
        }
        let selected = self.provider_state.selected()?;
        match self.filtered_provider_menu_items().get(selected)? {
            ProviderMenuItem::Provider(provider)
                if provider.auth_type == ProviderAuthType::ApiKey =>
            {
                Some(ApiKeyTarget::Provider(provider.clone()))
            }
            ProviderMenuItem::WebSearchProvider(status) => {
                Some(ApiKeyTarget::WebSearch(status.clone()))
            }
            ProviderMenuItem::ImageModel(choice) => Some(ApiKeyTarget::Images(choice.clone())),
            _ => None,
        }
    }

    pub(in crate::app) fn open_api_key_page(&mut self) {
        let Some(target) = self.current_api_key_target() else {
            return;
        };
        let Some(url) = target.url() else {
            self.record_error(format!("No API key page is known for {}.", target.name()));
            return;
        };
        self.push_event(format!("opening {} API keys", target.name()));
        self.open_externally(url);
    }

    /// Esc on the key screen returns to the list it was opened from.
    pub(in crate::app) async fn close_api_key_prompt(&mut self) {
        match self.pending_api_key.take() {
            Some(ApiKeyTarget::WebSearch(status)) => {
                self.open_web_search_submenu();
                let row = self.provider_menu_items.iter().position(|item| {
                    matches!(item, ProviderMenuItem::WebSearchProvider(row) if row.id == status.id)
                });
                if row.is_some() {
                    self.select_provider_menu_index(row);
                }
            }
            Some(ApiKeyTarget::Images(_)) => self.open_image_models_submenu().await,
            _ => self.open_providers_submenu(),
        }
    }

    pub(in crate::app) async fn submit_api_key(&mut self) {
        let api_key = self.provider_menu_filter.trim().to_string();
        match self.pending_api_key.clone() {
            Some(ApiKeyTarget::Provider(provider)) => {
                self.save_provider_api_key(provider, api_key).await;
            }
            Some(ApiKeyTarget::WebSearch(status)) => {
                if self
                    .set_web_search_external_provider(status.id, WebSearchKey::Save(api_key))
                    .await
                {
                    self.provider_menu_filter.clear();
                    self.close_api_key_prompt().await;
                }
            }
            Some(ApiKeyTarget::Images(choice)) => {
                self.save_image_api_key(choice, api_key).await;
            }
            None => self.close_or_back_provider_popup().await,
        }
    }

    pub(in crate::app) async fn configure_provider_key(
        &self,
        provider: &str,
        api_key: String,
    ) -> anyhow::Result<()> {
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("providers/configure")),
                method: "providers/configure".to_string(),
                params: Some(
                    serde_json::to_value(ProviderConfigureParams {
                        provider: provider.to_string(),
                        api_key,
                    })
                    .unwrap(),
                ),
            })
            .await;
        decode_response::<ProviderConfigureResult>(response).map(drop)
    }

    async fn save_provider_api_key(&mut self, provider: ProviderChoice, api_key: String) {
        let provider_id = provider.provider_id;
        match self.configure_provider_key(&provider_id, api_key).await {
            Ok(()) => {
                self.timeline
                    .push_system(format!("configured API key for {}.", provider.name));
                self.push_event(format!("provider configured: {provider_id}"));
                self.invalidate_model_catalog();
                self.open_provider_popup();
            }
            Err(err) => {
                self.record_error(format!("providers/configure failed: {err}"));
                self.show_provider_popup = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::mouse_layer::{MenuList, MouseAction};
    use crate::app::tests::{mouse::Screen, test_app_with_client};
    use roder_api::events::EventEnvelope;
    use roder_protocol::{JsonRpcNotification, JsonRpcResponse};
    use std::sync::Mutex;

    /// Records requests and reports the chosen provider as configured and active.
    #[derive(Clone)]
    struct SearchClient {
        requests: Arc<Mutex<Vec<JsonRpcRequest>>>,
        events: tokio::sync::broadcast::Sender<EventEnvelope>,
        notifications: tokio::sync::broadcast::Sender<JsonRpcNotification>,
    }

    #[async_trait::async_trait]
    impl AppClient for SearchClient {
        type EventReceiver = tokio::sync::broadcast::Receiver<EventEnvelope>;
        type NotificationReceiver = tokio::sync::broadcast::Receiver<JsonRpcNotification>;

        async fn send_request(&self, request: JsonRpcRequest) -> JsonRpcResponse {
            self.requests.lock().unwrap().push(request.clone());
            let params: SettingsSetWebSearchParams =
                serde_json::from_value(request.params.unwrap()).unwrap();
            let active = params.external_provider.unwrap();
            JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: request.id,
                result: Some(
                    serde_json::to_value(SettingsSetWebSearchResult {
                        web_search: WebSearchSettings {
                            mode: params.mode,
                            external_enabled: true,
                            external_provider: Some(active.clone()),
                            providers: statuses(Some(&active)),
                        },
                    })
                    .unwrap(),
                ),
                error: None,
            }
        }

        fn subscribe_events(&self) -> Self::EventReceiver {
            self.events.subscribe()
        }

        fn subscribe_notifications(&self) -> Self::NotificationReceiver {
            self.notifications.subscribe()
        }
    }

    fn statuses(active: Option<&str>) -> Vec<WebSearchProviderStatus> {
        ["firecrawl", "tavily"]
            .map(|id| WebSearchProviderStatus {
                id: id.into(),
                enabled: active == Some(id),
                configured: active == Some(id),
                api_key_saved: active == Some(id),
                api_key_env: Some(format!("{}_API_KEY", id.to_uppercase())),
                api_key_env_set: false,
                active: active == Some(id),
            })
            .into()
    }

    fn search_menu() -> (TuiApp<SearchClient>, SearchClient) {
        let client = SearchClient {
            requests: Default::default(),
            events: tokio::sync::broadcast::channel(4).0,
            notifications: tokio::sync::broadcast::channel(4).0,
        };
        let server = Arc::new(AppServer::new(Arc::new(
            roder_core::Runtime::fake().unwrap(),
        )));
        let mut app = test_app_with_client(client.clone(), server);
        app.web_search_providers = statuses(None);
        app.show_provider_popup = true;
        app.open_web_search_submenu();
        (app, client)
    }

    fn row<C: AppClient>(app: &TuiApp<C>, label: &str) -> MouseAction {
        let index = app
            .filtered_provider_menu_items()
            .iter()
            .position(|item| item.label().starts_with(label))
            .unwrap_or_else(|| panic!("no row {label}"));
        MouseAction::Row(MenuList::Provider, index)
    }

    #[tokio::test]
    async fn a_clicked_search_provider_takes_a_pasted_key_and_becomes_active() {
        let (mut app, client) = search_menu();
        let mut screen = Screen::new(100, 30);
        let text = screen.draw(&mut app);
        assert!(
            text.contains("Firecrawl - paste API key or set FIRECRAWL_API_KEY"),
            "{text}"
        );
        assert!(!text.contains("restart"), "{text}");

        let firecrawl = row(&app, "Firecrawl");
        screen.click(&mut app, &firecrawl).await;
        let text = screen.draw(&mut app);
        assert!(text.contains("Firecrawl API key"), "{text}");
        assert!(
            text.contains("firecrawl.dev/app/api-keys (Ctrl+O)"),
            "{text}"
        );
        assert!(
            text.contains("Or set FIRECRAWL_API_KEY and restart Roder"),
            "{text}"
        );
        assert!(client.requests.lock().unwrap().is_empty());

        app.handle_input_event(Event::Paste("fc-secret\n".into()))
            .await;
        let text = screen.draw(&mut app);
        assert!(!text.contains("fc-secret"));
        // The key is not a filter, so the rows must survive it.
        assert!(text.contains("Get an API key"), "{text}");

        app.handle_input_event(Event::Key(KeyEvent::from(KeyCode::Enter)))
            .await;
        let params = client.requests.lock().unwrap()[0].params.clone().unwrap();
        assert_eq!(params["external_provider"], "firecrawl");
        assert_eq!(params["external_api_key"], "fc-secret");
        let text = screen.draw(&mut app);
        assert!(text.contains("✓ Firecrawl - saved API key"), "{text}");
        assert!(app.pending_api_key.is_none() && app.provider_menu_filter.is_empty());
    }

    #[tokio::test]
    async fn a_configured_provider_can_be_chosen_without_a_new_key() {
        let (mut app, client) = search_menu();
        app.web_search_providers[1].configured = true;
        app.web_search_providers[1].api_key_env_set = true;
        app.open_web_search_submenu();
        let mut screen = Screen::new(100, 30);
        let text = screen.draw(&mut app);
        assert!(
            text.contains("Tavily - API key from TAVILY_API_KEY"),
            "{text}"
        );
        let tavily = row(&app, "Tavily");
        screen.click(&mut app, &tavily).await;
        assert!(screen.draw(&mut app).contains("replace the current one"));

        let choose = row(&app, "Use Tavily for web search");
        screen.click(&mut app, &choose).await;
        let params = client.requests.lock().unwrap()[0].params.clone().unwrap();
        assert_eq!(params["external_provider"], "tavily");
        assert!(params.get("external_api_key").is_none());
    }

    #[tokio::test]
    async fn a_saved_key_can_be_swapped_for_the_environment_variable() {
        let (mut app, client) = search_menu();
        let firecrawl = &mut app.web_search_providers[0];
        firecrawl.configured = true;
        firecrawl.api_key_saved = true;
        firecrawl.api_key_env_set = true;
        app.open_web_search_key_prompt("firecrawl");
        let mut screen = Screen::new(100, 30);
        screen.draw(&mut app);
        let env = row(&app, "Use FIRECRAWL_API_KEY and remove the saved key");
        screen.click(&mut app, &env).await;
        let params = client.requests.lock().unwrap()[0].params.clone().unwrap();
        assert_eq!(params["external_provider"], "firecrawl");
        assert_eq!(params["external_api_key_from_env"], true);
        assert!(params.get("external_api_key").is_none());
        assert_eq!(app.provider_popup_screen, ProviderPopupScreen::WebSearch);
    }

    #[tokio::test]
    async fn back_returns_to_the_search_provider_and_ctrl_o_targets_the_highlight() {
        let (mut app, client) = search_menu();
        assert!(app.current_api_key_target().is_none(), "a hosted mode");
        app.open_web_search_key_prompt("tavily");
        app.handle_input_event(Event::Key(KeyEvent::from(KeyCode::Esc)))
            .await;
        assert_eq!(app.provider_popup_screen, ProviderPopupScreen::WebSearch);
        assert_eq!(
            app.current_api_key_target().and_then(|target| target.url()),
            Some("https://app.tavily.com/home")
        );
        assert!(client.requests.lock().unwrap().is_empty());
    }
}
