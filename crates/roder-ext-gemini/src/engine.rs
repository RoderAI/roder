use roder_api::catalog::{PROVIDER_GEMINI, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
    ProviderAuthType,
};
use serde_json::Value;

use crate::request::build_gemini_request;
use crate::stream::handle_gemini_stream;

pub struct GeminiEngine {
    /// Absent keys still register the engine; inference fails at call time.
    api_key: Option<String>,
}

impl GeminiEngine {
    pub fn new(api_key: Option<String>) -> Self {
        Self { api_key }
    }

    pub fn map_request(request: &AgentInferenceRequest) -> anyhow::Result<Value> {
        build_gemini_request(request)
    }
}

#[async_trait::async_trait]
impl InferenceEngine for GeminiEngine {
    fn id(&self) -> InferenceEngineId {
        "gemini".to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: false,
            reasoning_summaries: false,
            structured_output: true,
            image_input: true,
            prompt_cache: false,
            provider_metadata: true,
            tool_search: false,
        }
    }

    /// Function declarations carry the canonical tool name unchanged.
    fn tool_wire_name(&self, name: &str) -> String {
        name.to_string()
    }

    /// `media::gemini_tool_result` sends a tool result's image as inline data.
    fn tool_result_image_input(&self, _model: &str) -> bool {
        true
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Google".to_string(),
            description: Some("Gemini API key provider".to_string()),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("API key".to_string()),
            auth_configured: Some(self.api_key.is_some()),
            recommended: false,
            sort_order: 40,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(PROVIDER_GEMINI, false))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let Some(api_key) = self.api_key.as_deref() else {
            anyhow::bail!(
                "Gemini API key is missing; set GEMINI_API_KEY or configure it from the provider menu"
            )
        };
        let body = Self::map_request(&request)?;
        let url = format!(
            "https://generativelanguage.googleapis.com/v1beta/models/{}:streamGenerateContent?alt=sse&key={}",
            request.model.model, api_key
        );

        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let policy = request.runtime.reliability.as_ref().cloned();

        tokio::spawn(async move {
            if let Err(err) = handle_gemini_stream(url, body, policy, tx.clone()).await {
                let _ = tx.send(Err(err));
            }
        });

        let stream =
            futures::stream::unfold(
                rx,
                |mut rx| async move { rx.recv().await.map(|val| (val, rx)) },
            );

        Ok(Box::pin(stream))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::inference::{
        InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
    };
    use roder_api::tools::ToolChoice;
    use roder_api::transcript::{TranscriptItem, UserMessage};
    use serde_json::json;

    fn minimal_request() -> AgentInferenceRequest {
        AgentInferenceRequest {
            model: ModelSelection::roder(
                "gemini".to_string(),
                "gemini-3.1-pro-preview".to_string(),
            ),
            instructions: InstructionBundle::default(),
            transcript: vec![TranscriptItem::UserMessage(UserMessage::text("Hello"))],
            tools: Vec::new(),
            tool_choice: ToolChoice::Auto,
            reasoning: ReasoningConfig::default(),
            output: OutputConfig::default(),
            runtime: RuntimeHints::default(),
            metadata: json!({}),
        }
    }

    #[test]
    fn tool_result_images_are_sent_as_inline_data() {
        assert!(GeminiEngine::new(None).tool_result_image_input("gemini-3.1-pro-preview"));
    }

    #[tokio::test]
    async fn gemini_lists_37_flash_with_one_million_token_context() {
        let models = GeminiEngine::new(None)
            .list_models(InferenceProviderContext {
                provider_id: PROVIDER_GEMINI,
            })
            .await
            .unwrap();
        let flash = models
            .iter()
            .find(|model| model.id == "gemini-3.7-flash")
            .expect("Gemini 3.7 Flash in catalog");

        assert_eq!(flash.name, "Gemini 3.7 Flash");
        assert_eq!(flash.context_window, Some(1_048_576));
        assert_eq!(flash.default_reasoning.as_deref(), Some("high"));
    }

    #[test]
    fn reports_auth_configured_from_key_presence() {
        let configured = GeminiEngine::new(Some("key".to_string()));
        assert_eq!(configured.metadata().auth_configured, Some(true));

        let unconfigured = GeminiEngine::new(None);
        assert_eq!(unconfigured.metadata().auth_configured, Some(false));
    }

    #[tokio::test]
    async fn stream_turn_without_key_fails_naming_the_env_var() {
        let engine = GeminiEngine::new(None);

        let err = match engine
            .stream_turn(
                InferenceTurnContext {
                    thread_id: "thread",
                    turn_id: "turn",
                    tool_executor: None,
                },
                minimal_request(),
            )
            .await
        {
            Ok(_) => panic!("missing key must fail at call time"),
            Err(err) => err,
        };

        assert_eq!(
            err.to_string(),
            "Gemini API key is missing; set GEMINI_API_KEY or configure it from the provider menu"
        );
    }
}
