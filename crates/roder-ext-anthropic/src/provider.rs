use roder_api::catalog::{PROVIDER_ANTHROPIC, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
    ProviderAuthType,
};
use serde_json::Value;

pub use crate::request::anthropic_model_supports_tool_search;
use crate::request::{anthropic_betas, build_anthropic_request};
use crate::stream::{
    ANTHROPIC_MESSAGES_URL, AnthropicTurnRequest, anthropic_stream_client, start_anthropic_stream,
};

pub struct AnthropicEngine {
    /// Construction-time key only; `resolve_api_key` is the call-time source.
    api_key: Option<String>,
}

impl AnthropicEngine {
    pub fn new(api_key: Option<String>) -> Self {
        Self { api_key }
    }

    /**
     * Call-time key resolution: construction-time key, then env, then
     * persisted user config. Registration never depends on key presence, so
     * keys that appear after the registry is built — `providers/configure`
     * or a deployment env — must take effect without a process restart.
     */
    fn resolve_api_key(&self) -> Option<String> {
        self.api_key
            .as_deref()
            .map(str::trim)
            .filter(|key| !key.is_empty())
            .map(str::to_string)
            .or_else(|| env_nonempty("ANTHROPIC_API_KEY"))
            .or_else(|| roder_config::provider_api_key(PROVIDER_ANTHROPIC))
    }

    /**
     * Map a canonical inference request to the Anthropic Messages request
     * body. Public so offline eval harnesses can snapshot exact provider
     * payloads (for example explicit vs provider-native tool-search bodies).
     */
    pub fn map_request(request: &AgentInferenceRequest) -> Value {
        build_anthropic_request(request)
    }
}

fn env_nonempty(name: &str) -> Option<String> {
    let value = std::env::var(name).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

#[async_trait::async_trait]
impl InferenceEngine for AnthropicEngine {
    fn id(&self) -> InferenceEngineId {
        "anthropic".to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: false,
            reasoning_summaries: false,
            structured_output: false,
            image_input: false,
            prompt_cache: true,
            provider_metadata: true,
            tool_search: true,
        }
    }

    /// Dots become `__` on the wire (see `request::anthropic_tool_name`).
    fn tool_wire_name(&self, name: &str) -> String {
        crate::request::anthropic_tool_name(name)
    }

    /// `media::tool_result_content` sends a tool result's image as an image
    /// block. `image_input` above is about user attachments and stays false.
    fn tool_result_image_input(&self, _model: &str) -> bool {
        true
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Anthropic".to_string(),
            description: Some("Anthropic API key provider".to_string()),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("API key".to_string()),
            auth_configured: Some(self.resolve_api_key().is_some()),
            recommended: true,
            sort_order: 30,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(PROVIDER_ANTHROPIC, false))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let Some(api_key) = self.resolve_api_key() else {
            anyhow::bail!(
                "Anthropic API key is missing; set ANTHROPIC_API_KEY or configure it from the provider menu"
            )
        };
        let turn = AnthropicTurnRequest {
            client: anthropic_stream_client()?,
            url: ANTHROPIC_MESSAGES_URL.to_string(),
            api_key,
            betas: anthropic_betas(&request),
            body: Self::map_request(&request),
            policy: request.runtime.reliability.clone().unwrap_or_default(),
        };
        start_anthropic_stream(turn, request.tools).await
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
            model: ModelSelection::roder("anthropic".to_string(), "claude-sonnet-4-6".to_string()),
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
    fn tool_result_images_are_sent_as_image_blocks() {
        assert!(AnthropicEngine::new(None).tool_result_image_input("claude-sonnet-4-5"));
    }

    #[test]
    fn tool_wire_names_match_the_request_mapping() {
        let engine = AnthropicEngine::new(None);
        assert_eq!(engine.tool_wire_name("discovery.list"), "discovery__list");
        assert_eq!(engine.tool_wire_name("apply_patch"), "apply_patch");
    }

    #[test]
    fn anthropic_capabilities_advertise_streaming_and_prompt_cache() {
        let engine = AnthropicEngine::new(Some("test-key".to_string()));
        assert!(engine.capabilities().streaming);
        assert!(engine.capabilities().prompt_cache);
    }

    #[test]
    fn reports_auth_configured_from_key_presence() {
        let configured = AnthropicEngine::new(Some("test-key".to_string()));
        assert_eq!(configured.metadata().auth_configured, Some(true));

        let unconfigured = AnthropicEngine::new(None);
        assert_eq!(unconfigured.metadata().auth_configured, Some(false));
    }

    #[tokio::test]
    async fn stream_turn_without_key_fails_naming_the_env_var() {
        let engine = AnthropicEngine::new(None);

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
            "Anthropic API key is missing; set ANTHROPIC_API_KEY or configure it from the provider menu"
        );
    }
}
