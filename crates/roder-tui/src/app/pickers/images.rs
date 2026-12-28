//! The menu's image model screen.

use roder_api::media::{ImageModelDescriptor, MediaProviderDescriptor};
use roder_protocol::{
    MediaImageProvidersListResult, SettingsSetImageModelParams, SettingsSetImageModelResult,
};

use super::super::*;

#[derive(Debug, Clone)]
pub(in crate::app) struct ImageModelChoice {
    pub(in crate::app) provider_id: String,
    model_id: String,
    name: String,
    older: bool,
    /// Whether the provider has an API key.
    pub(in crate::app) configured: bool,
    pub(in crate::app) active: bool,
}

impl ImageModelChoice {
    fn new(
        provider: &MediaProviderDescriptor,
        model: &ImageModelDescriptor,
        current: &MediaImageProvidersListResult,
    ) -> Self {
        Self {
            provider_id: provider.id.clone(),
            model_id: model.id.clone(),
            name: model.display_name.clone(),
            older: model.legacy,
            configured: provider.configured,
            active: current.default_provider == provider.id && current.default_model == model.id,
        }
    }

    pub(in crate::app) fn label(&self) -> String {
        let older = if self.older { " - older" } else { "" };
        format!("{} ({}){older}", self.name, self.model_id)
    }

    /// The model provider whose API key this image provider uses.
    pub(in crate::app) fn key_provider(&self) -> Option<&'static str> {
        roder_api::catalog::lookup_image_provider(&self.provider_id)
            .map(|provider| provider.key_provider)
    }
}

fn image_model_menu_items(list: &MediaImageProvidersListResult) -> Vec<ProviderMenuItem> {
    let mut items = Vec::new();
    for provider in &list.providers {
        // The fake provider only makes test pixels.
        if provider.id == roder_api::media::FAKE_MEDIA_PROVIDER_ID
            || provider.image_models.is_empty()
        {
            continue;
        }
        let key = if provider.configured {
            ""
        } else {
            " - needs an API key"
        };
        items.push(ProviderMenuItem::Section(format!(
            "{}{key}",
            provider.display_name
        )));
        items.extend(
            provider
                .image_models
                .iter()
                .map(|model| ImageModelChoice::new(provider, model, list))
                .map(ProviderMenuItem::ImageModel),
        );
    }
    items.push(ProviderMenuItem::Back);
    items
}

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn open_image_models_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::ImageModels;
        self.provider_menu_filter.clear();
        let list = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("media/image/providers/list")),
                method: "media/image/providers/list".to_string(),
                params: None,
            })
            .await;
        self.provider_menu_items = match decode_response::<MediaImageProvidersListResult>(list) {
            Ok(list) => image_model_menu_items(&list),
            Err(err) => {
                self.record_error(format!("could not list image models: {err}"));
                vec![ProviderMenuItem::Back]
            }
        };
        let selected = self
            .provider_menu_items
            .iter()
            .position(|item| matches!(item, ProviderMenuItem::ImageModel(choice) if choice.active))
            .or_else(|| first_selectable_provider_menu_index(&self.provider_menu_items));
        self.select_provider_menu_index(selected);
    }

    /// Use this model, asking for an API key first when there is none.
    pub(in crate::app) async fn choose_image_model(&mut self, choice: ImageModelChoice) {
        if !choice.configured && choice.key_provider().is_some() {
            self.open_api_key_prompt(ApiKeyTarget::Images(choice));
        } else {
            self.set_image_model(choice).await;
        }
    }

    pub(in crate::app) async fn save_image_api_key(
        &mut self,
        choice: ImageModelChoice,
        api_key: String,
    ) {
        let Some(provider) = choice.key_provider() else {
            return;
        };
        match self.configure_provider_key(provider, api_key).await {
            Ok(()) => {
                self.invalidate_model_catalog();
                self.provider_menu_filter.clear();
                self.pending_api_key = None;
                self.set_image_model(choice).await;
            }
            Err(err) => {
                self.record_error(format!("could not save the API key: {err}"));
                self.show_provider_popup = false;
            }
        }
    }

    async fn set_image_model(&mut self, choice: ImageModelChoice) {
        let params = SettingsSetImageModelParams {
            provider: choice.provider_id,
            model: choice.model_id,
        };
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("settings/set_image_model")),
                method: "settings/set_image_model".to_string(),
                params: Some(serde_json::to_value(params).unwrap()),
            })
            .await;
        match decode_response::<SettingsSetImageModelResult>(response) {
            Ok(result) => {
                self.timeline
                    .push_system(format!("Images now use {}.", choice.name));
                self.push_event(format!(
                    "image model selected: {}/{}",
                    result.provider, result.model
                ));
            }
            Err(err) => self.record_error(format!("could not set the image model: {err}")),
        }
        self.show_provider_popup = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::{mouse::Screen, test_app_with_client};
    use roder_api::events::EventEnvelope;
    use roder_protocol::{JsonRpcNotification, JsonRpcResponse};
    use std::sync::Mutex;

    /// OpenAI has a key and is in use; Google gets one when it is configured.
    #[derive(Clone)]
    struct ImageClient {
        requests: Arc<Mutex<Vec<JsonRpcRequest>>>,
        events: tokio::sync::broadcast::Sender<EventEnvelope>,
        notifications: tokio::sync::broadcast::Sender<JsonRpcNotification>,
    }

    fn list() -> MediaImageProvidersListResult {
        let provider = |id: &str, configured| {
            let entry = roder_api::catalog::lookup_image_provider(id).unwrap();
            MediaProviderDescriptor {
                id: id.to_string(),
                display_name: entry.name.to_string(),
                supports_images: true,
                supports_videos: false,
                configured,
                default_model: Some(entry.default_model.to_string()),
                image_models: roder_api::catalog::image_model_descriptors(id),
            }
        };
        MediaImageProvidersListResult {
            default_provider: "openai".to_string(),
            default_model: "gpt-image-2.6-flare".to_string(),
            providers: vec![provider("openai", true), provider("google", false)],
        }
    }

    #[async_trait::async_trait]
    impl AppClient for ImageClient {
        type EventReceiver = tokio::sync::broadcast::Receiver<EventEnvelope>;
        type NotificationReceiver = tokio::sync::broadcast::Receiver<JsonRpcNotification>;

        async fn send_request(&self, request: JsonRpcRequest) -> JsonRpcResponse {
            self.requests.lock().unwrap().push(request.clone());
            let result = match request.method.as_str() {
                "media/image/providers/list" => serde_json::to_value(list()).unwrap(),
                "providers/configure" => {
                    serde_json::json!({ "provider": "gemini", "authenticated": true })
                }
                "settings/set_image_model" => request.params.unwrap(),
                other => panic!("unexpected request {other}"),
            };
            JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: request.id,
                result: Some(result),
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

    async fn image_menu() -> (TuiApp<ImageClient>, ImageClient) {
        let client = ImageClient {
            requests: Default::default(),
            events: tokio::sync::broadcast::channel(4).0,
            notifications: tokio::sync::broadcast::channel(4).0,
        };
        let server = Arc::new(AppServer::new(Arc::new(
            roder_core::Runtime::fake().unwrap(),
        )));
        let mut app = test_app_with_client(client.clone(), server);
        app.show_provider_popup = true;
        app.open_image_models_submenu().await;
        (app, client)
    }

    async fn press(app: &mut TuiApp<ImageClient>, key: KeyCode) {
        app.handle_input_event(Event::Key(KeyEvent::from(key)))
            .await;
    }

    async fn type_text(app: &mut TuiApp<ImageClient>, text: &str) {
        for c in text.chars() {
            press(app, KeyCode::Char(c)).await;
        }
    }

    #[tokio::test]
    async fn another_model_of_a_ready_provider_is_chosen_at_once() {
        let (mut app, client) = image_menu().await;
        let text = Screen::new(100, 30).draw(&mut app);
        assert!(
            text.contains("✓ GPT Image 2.6 Flare (gpt-image-2.6-flare)"),
            "{text}"
        );
        assert!(
            text.contains("Google Gemini Images - needs an API key"),
            "{text}"
        );

        press(&mut app, KeyCode::Down).await;
        press(&mut app, KeyCode::Enter).await;
        let requests = client.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests[1].params,
            Some(serde_json::json!({
                "provider": "openai",
                "model": "gpt-image-2.6-sunburst"
            }))
        );
        assert!(!app.show_provider_popup);
    }

    #[tokio::test]
    async fn a_model_without_a_key_takes_one_and_is_then_used() {
        let (mut app, client) = image_menu().await;
        type_text(&mut app, "banana 3").await;
        press(&mut app, KeyCode::Enter).await;
        let mut screen = Screen::new(100, 30);
        let text = screen.draw(&mut app);
        assert!(text.contains("Google Gemini API key"), "{text}");
        assert!(text.contains("aistudio.google.com/api-keys"), "{text}");

        type_text(&mut app, "secret").await;
        assert!(!screen.draw(&mut app).contains("secret"));
        press(&mut app, KeyCode::Enter).await;
        let requests = client.requests.lock().unwrap();
        assert_eq!(
            requests[1].params,
            Some(serde_json::json!({ "provider": "gemini", "api_key": "secret" }))
        );
        assert_eq!(
            requests[2].params,
            Some(serde_json::json!({
                "provider": "google",
                "model": "gemini-nano-banana-3"
            }))
        );
        assert!(app.pending_api_key.is_none() && !app.show_provider_popup);
    }

    #[tokio::test]
    async fn escape_goes_from_the_key_to_the_models_to_the_menu() {
        let (mut app, _) = image_menu().await;
        type_text(&mut app, "banana 3").await;
        press(&mut app, KeyCode::Enter).await;
        press(&mut app, KeyCode::Esc).await;
        assert_eq!(app.provider_popup_screen, ProviderPopupScreen::ImageModels);
        press(&mut app, KeyCode::Esc).await;
        assert_eq!(app.provider_popup_screen, ProviderPopupScreen::Main);
    }
}
