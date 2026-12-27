use roder_api::catalog::{DEEPSEEK_DEFAULT_BASE_URL, PROVIDER_DEEPSEEK, lookup_provider_model};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
};
use roder_ext_openai_chat_completions::{
    ChatCompletionsDialect, ChatCompletionsEngine, ChatCompletionsRequestConfig, ChatProviderSpec,
    ChatStreamOptions, ChatThinkingMode, MaxTokensField, StandardChatDialect,
};
use serde_json::{Value, json};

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
pub struct DeepSeekConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

/// Stands in for an image sent to a model that cannot see it.
const IMAGE_OMITTED: &str = "[Image omitted: this model cannot see images.]";

/// Whether the model sees images. Ids Roder does not know count as text only.
fn sees_images(model: &str) -> bool {
    lookup_provider_model(PROVIDER_DEEPSEEK, model)
        .is_some_and(|entry| entry.provider == PROVIDER_DEEPSEEK && entry.supports_images)
}

struct DeepSeekDialect(StandardChatDialect);

#[async_trait::async_trait]
impl ChatCompletionsDialect for DeepSeekDialect {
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
        sees_images(model)
    }

    async fn resolve_request_config(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: &AgentInferenceRequest,
    ) -> anyhow::Result<ChatCompletionsRequestConfig> {
        self.0.resolve_request_config(ctx, request).await
    }

    /// The API drops images a text-only model cannot see without an error, and
    /// the model then guesses what they show. Say that they are missing.
    fn customize_request_body(&self, request: &AgentInferenceRequest, body: &mut Value) {
        if sees_images(&request.model.model) {
            return;
        }
        let messages = body["messages"].as_array_mut().into_iter().flatten();
        for part in messages
            .filter_map(|message| message["content"].as_array_mut())
            .flatten()
        {
            if part["type"] == "image_url" {
                *part = json!({ "type": "text", "text": IMAGE_OMITTED });
            }
        }
    }
}

pub struct DeepSeekInferenceEngine {
    inner: ChatCompletionsEngine<DeepSeekDialect>,
}

impl DeepSeekInferenceEngine {
    pub fn new(config: DeepSeekConfig) -> Self {
        Self {
            inner: ChatCompletionsEngine::new(DeepSeekDialect(StandardChatDialect::new(
                DEEPSEEK_SPEC,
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
        for id in ["deepseek-flash", "deepseek-v4-pro"] {
            assert!(models.iter().any(|model| model.id == id));
        }
    }
}
