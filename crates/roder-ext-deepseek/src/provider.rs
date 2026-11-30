use roder_api::catalog::{DEEPSEEK_DEFAULT_BASE_URL, PROVIDER_DEEPSEEK};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
};
use roder_ext_openai_chat_completions::{
    ChatCompletionsEngine, ChatProviderSpec, ChatStreamOptions, ChatThinkingMode, MaxTokensField,
    StandardChatDialect,
};

/// DeepSeek Platform OpenAI-compatible Chat Completions base URL.
pub const DEFAULT_BASE_URL: &str = DEEPSEEK_DEFAULT_BASE_URL;

/// Provider display name forwarded into transport error messages.
pub const PROVIDER_NAME: &str = "DeepSeek Platform";

/// Primary, DeepSeek-documented API-key env var.
pub const API_KEY_ENV: &str = "DEEPSEEK_API_KEY";

/// Roder-prefixed API-key aliases. Never fall back to OPENAI_API_KEY.
pub const API_KEY_ALIASES: &[&str] = &["RODER_DEEPSEEK_API_KEY"];

/// DeepSeek-specific base-URL env overrides, checked in order.
pub const BASE_URL_ALIASES: &[&str] = &["DEEPSEEK_BASE_URL", "RODER_DEEPSEEK_BASE_URL"];

const DEEPSEEK_SPEC: ChatProviderSpec = ChatProviderSpec {
    provider_id: PROVIDER_DEEPSEEK,
    name: PROVIDER_NAME,
    missing_key_subject: Some("DeepSeek"),
    description: "DeepSeek Platform OpenAI-compatible Chat Completions provider (api.deepseek.com).",
    default_base_url: Some(DEFAULT_BASE_URL),
    api_key_env: API_KEY_ENV,
    api_key_aliases: API_KEY_ALIASES,
    base_url_aliases: BASE_URL_ALIASES,
    sort_order: 21,
    recommended: true,
    capabilities: InferenceCapabilities {
        streaming: true,
        tool_calls: true,
        parallel_tool_calls: true,
        reasoning_summaries: true,
        structured_output: true,
        image_input: false,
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
pub struct DeepSeekConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

pub struct DeepSeekInferenceEngine {
    inner: ChatCompletionsEngine<StandardChatDialect>,
}

impl DeepSeekInferenceEngine {
    pub fn new(config: DeepSeekConfig) -> Self {
        Self {
            inner: ChatCompletionsEngine::new(StandardChatDialect::new(
                DEEPSEEK_SPEC,
                config.api_key,
                config.base_url,
            )),
        }
    }

    pub fn api_key(&self) -> Option<String> {
        self.inner.dialect().api_key()
    }

    pub fn base_url(&self) -> String {
        self.inner.dialect().base_url()
    }
}

#[async_trait::async_trait]
impl InferenceEngine for DeepSeekInferenceEngine {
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
    use std::sync::OnceLock;

    use roder_api::inference::ProviderAuthType;

    use super::*;

    fn isolate_config_dir() {
        static CONFIG_ISOLATION: OnceLock<()> = OnceLock::new();
        CONFIG_ISOLATION.get_or_init(|| {
            let temp = std::env::temp_dir()
                .join(format!("roder-ext-deepseek-tests-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&temp);
            std::fs::create_dir_all(&temp).unwrap();
            // SAFETY: set once before any test reads config.
            unsafe {
                std::env::set_var("RODER_CONFIG_DIR", &temp);
            }
        });
    }

    #[test]
    fn metadata_and_base_url_resolution() {
        isolate_config_dir();

        let unauth = DeepSeekInferenceEngine::new(DeepSeekConfig::default());
        let metadata = unauth.metadata();
        assert_eq!(metadata.name, "DeepSeek Platform");
        assert_eq!(metadata.auth_type, ProviderAuthType::ApiKey);
        assert_eq!(metadata.auth_label.as_deref(), Some("DEEPSEEK_API_KEY"));
        assert_eq!(metadata.auth_configured, Some(false));
        assert_eq!(unauth.base_url(), "https://api.deepseek.com/v1");

        let configured = DeepSeekInferenceEngine::new(DeepSeekConfig {
            api_key: Some("secret".to_string()),
            base_url: Some("https://api.deepseek.com/".to_string()),
        });
        assert_eq!(configured.metadata().auth_configured, Some(true));
        assert_eq!(configured.base_url(), "https://api.deepseek.com");
    }

    #[tokio::test]
    async fn list_models_returns_built_in_models_without_credentials() {
        isolate_config_dir();
        let engine = DeepSeekInferenceEngine::new(DeepSeekConfig::default());
        let models = engine
            .list_models(InferenceProviderContext {
                provider_id: PROVIDER_DEEPSEEK,
            })
            .await
            .unwrap();
        for id in [
            "deepseek-chat",
            "deepseek-reasoner",
            "deepseek-v4-flash",
            "deepseek-v4-pro",
        ] {
            assert!(models.iter().any(|model| model.id == id));
        }
    }
}
