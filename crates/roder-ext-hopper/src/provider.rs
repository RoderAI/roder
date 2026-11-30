use roder_api::catalog::{HOPPER_DEFAULT_BASE_URL, PROVIDER_HOPPER};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
};
use roder_ext_openai_chat_completions::{
    ChatCompletionsDialect, ChatCompletionsEngine, ChatCompletionsRequestConfig, ChatProviderSpec,
    ChatStreamOptions, ChatThinkingMode, MaxTokensField, StandardChatDialect,
};

/// Hopper OpenAI-compatible Chat Completions base URL.
pub const DEFAULT_BASE_URL: &str = HOPPER_DEFAULT_BASE_URL;

/// Provider display name forwarded into transport error messages.
pub const PROVIDER_NAME: &str = "Hopper";

/// Primary, Hopper-documented API-key env var.
pub const API_KEY_ENV: &str = "HOPPER_API_KEY";

/// Roder-prefixed API-key aliases. Never fall back to OPENAI_API_KEY.
pub const API_KEY_ALIASES: &[&str] = &["RODER_HOPPER_API_KEY"];

/// Hopper-specific base-URL env overrides, checked in order.
pub const BASE_URL_ALIASES: &[&str] = &["HOPPER_BASE_URL", "RODER_HOPPER_BASE_URL"];

const HOPPER_SPEC: ChatProviderSpec = ChatProviderSpec {
    provider_id: PROVIDER_HOPPER,
    name: PROVIDER_NAME,
    missing_key_subject: None,
    description: "Hopper OpenAI-compatible Chat Completions provider (api.withhopper.com): fast open-source model inference.",
    default_base_url: Some(DEFAULT_BASE_URL),
    api_key_env: API_KEY_ENV,
    api_key_aliases: API_KEY_ALIASES,
    base_url_aliases: BASE_URL_ALIASES,
    sort_order: 22,
    recommended: true,
    capabilities: InferenceCapabilities {
        streaming: true,
        tool_calls: true,
        parallel_tool_calls: true,
        reasoning_summaries: true,
        structured_output: false,
        image_input: true,
        prompt_cache: true,
        provider_metadata: true,
        tool_search: false,
    },
    thinking_mode: ChatThinkingMode::DeepSeekToggle,
    max_tokens_field: MaxTokensField::MaxTokens,
    use_api_key_header: false,
    stream_options: ChatStreamOptions {
        skip_whitespace_only_deltas: false,
        fallback_usage_estimate: false,
    },
};

#[derive(Debug, Clone, Default)]
pub struct HopperConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

struct HopperDialect(StandardChatDialect);

#[async_trait::async_trait]
impl ChatCompletionsDialect for HopperDialect {
    fn id(&self) -> InferenceEngineId {
        self.0.id()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        self.0.capabilities()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        self.0.metadata()
    }

    async fn list_models(
        &self,
        ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        self.0.list_models(ctx).await
    }

    fn tool_result_image_input(&self, model: &str) -> bool {
        roder_api::catalog::lookup_provider_model(PROVIDER_HOPPER, model)
            .is_some_and(|entry| entry.provider == PROVIDER_HOPPER && entry.supports_images)
    }

    async fn resolve_request_config(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: &AgentInferenceRequest,
    ) -> anyhow::Result<ChatCompletionsRequestConfig> {
        self.0.resolve_request_config(ctx, request).await
    }
}

pub struct HopperInferenceEngine {
    inner: ChatCompletionsEngine<HopperDialect>,
}

impl HopperInferenceEngine {
    pub fn new(config: HopperConfig) -> Self {
        Self {
            inner: ChatCompletionsEngine::new(HopperDialect(StandardChatDialect::new(
                HOPPER_SPEC,
                config.api_key,
                config.base_url,
            ))),
        }
    }

    pub fn api_key(&self) -> Option<String> {
        self.inner.dialect().0.api_key()
    }

    pub fn base_url(&self) -> String {
        self.inner.dialect().0.base_url()
    }
}

#[async_trait::async_trait]
impl InferenceEngine for HopperInferenceEngine {
    fn id(&self) -> InferenceEngineId {
        self.inner.id()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        self.inner.capabilities()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        self.inner.metadata()
    }

    async fn list_models(
        &self,
        ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        self.inner.list_models(ctx).await
    }

    fn tool_result_image_input(&self, model: &str) -> bool {
        self.inner.tool_result_image_input(model)
    }

    async fn stream_turn(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        self.inner.stream_turn(ctx, request).await
    }
}

#[cfg(test)]
mod tests {
    use roder_api::inference::ProviderAuthType;

    use super::*;
    use crate::test_support::TestEnv;

    #[test]
    fn tool_result_images_require_a_hopper_catalog_entry() {
        let _env = TestEnv::new();
        let engine = HopperInferenceEngine::new(HopperConfig::default());
        let foreign = roder_api::catalog::built_in_models(false)
            .into_iter()
            .find(|model| model.provider != PROVIDER_HOPPER && model.supports_images)
            .expect("catalog includes a foreign vision model");
        assert!(!engine.tool_result_image_input(foreign.id));
        assert!(!engine.tool_result_image_input("unknown-model"));
        assert!(engine.tool_result_image_input("deepseek-v4.1-flash-1017"));
        assert!(engine.tool_result_image_input("deepseek-v4.1-flash-1017-abliterated"));
    }

    #[test]
    fn metadata_and_base_url_resolution() {
        let _env = TestEnv::new();
        let unauth = HopperInferenceEngine::new(HopperConfig::default());
        let metadata = unauth.metadata();
        assert_eq!(metadata.name, "Hopper");
        assert_eq!(metadata.auth_type, ProviderAuthType::ApiKey);
        assert_eq!(metadata.auth_label.as_deref(), Some("HOPPER_API_KEY"));
        assert_eq!(metadata.auth_configured, Some(false));
        assert_eq!(unauth.base_url(), "https://api.withhopper.com/v1");

        let configured = HopperInferenceEngine::new(HopperConfig {
            api_key: Some("secret".to_string()),
            base_url: Some("https://api.withhopper.com/v1/".to_string()),
        });
        assert_eq!(configured.metadata().auth_configured, Some(true));
        assert_eq!(configured.base_url(), "https://api.withhopper.com/v1");
    }

    #[tokio::test]
    async fn list_models_returns_built_in_models_without_credentials() {
        let _env = TestEnv::new_async().await;
        let engine = HopperInferenceEngine::new(HopperConfig::default());
        let models = engine
            .list_models(InferenceProviderContext {
                provider_id: PROVIDER_HOPPER,
            })
            .await
            .unwrap();
        assert!(
            models
                .iter()
                .any(|model| model.id == "deepseek-v4.1-flash-1017")
        );
        assert!(
            models
                .iter()
                .any(|model| model.id == "deepseek-v4.1-flash-1017-abliterated")
        );
    }
}
