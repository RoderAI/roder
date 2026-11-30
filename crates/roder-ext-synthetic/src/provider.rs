use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use roder_api::catalog::{PROVIDER_SYNTHETIC, SYNTHETIC_DEFAULT_BASE_URL, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
};
use roder_ext_openai_chat_completions::{
    ChatCompletionsDialect, ChatCompletionsEngine, ChatCompletionsRequestConfig, ChatProviderSpec,
    ChatStreamOptions, ChatThinkingMode, MaxTokensField, StandardChatDialect,
};
use roder_ext_openai_responses::{
    cache_ttl, cached_models, discover_models, force_refresh_requested, save_cached_models,
};

/// Synthetic's documented OpenAI-compatible Chat Completions base URL.
pub const DEFAULT_BASE_URL: &str = SYNTHETIC_DEFAULT_BASE_URL;

/// Provider display name forwarded into transport error messages.
pub const PROVIDER_NAME: &str = "Synthetic";

/// Primary, Synthetic-documented API-key env var.
pub const API_KEY_ENV: &str = "SYNTHETIC_API_KEY";

/// Roder-prefixed API-key aliases. Never fall back to OPENAI_API_KEY.
pub const API_KEY_ALIASES: &[&str] = &["RODER_SYNTHETIC_API_KEY"];

/// Synthetic-specific base-URL env overrides, checked in order.
pub const BASE_URL_ALIASES: &[&str] = &[
    "SYNTHETIC_BASE_URL",
    "SYNTHETIC_OPENAI_BASE_URL",
    "RODER_SYNTHETIC_BASE_URL",
];

const SYNTHETIC_SPEC: ChatProviderSpec = ChatProviderSpec {
    provider_id: PROVIDER_SYNTHETIC,
    name: PROVIDER_NAME,
    missing_key_subject: None,
    description: "Synthetic OpenAI-compatible Chat Completions provider (syn: aliases and hf: model ids).",
    default_base_url: Some(DEFAULT_BASE_URL),
    api_key_env: API_KEY_ENV,
    api_key_aliases: API_KEY_ALIASES,
    base_url_aliases: BASE_URL_ALIASES,
    sort_order: 20,
    recommended: true,
    capabilities: InferenceCapabilities {
        streaming: true,
        tool_calls: true,
        parallel_tool_calls: true,
        reasoning_summaries: false,
        structured_output: true,
        image_input: true,
        prompt_cache: false,
        provider_metadata: true,
        tool_search: false,
    },
    thinking_mode: ChatThinkingMode::Standard,
    max_tokens_field: MaxTokensField::MaxTokens,
    use_api_key_header: false,
    stream_options: ChatStreamOptions {
        skip_whitespace_only_deltas: false,
        fallback_usage_estimate: false,
    },
};

#[derive(Debug, Clone, Default)]
pub struct SyntheticConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

struct SyntheticDialect {
    standard: StandardChatDialect,
    refresh_in_flight: Arc<AtomicBool>,
}

impl SyntheticDialect {
    fn schedule_model_refresh(&self, base_url: String, api_key: Option<String>) {
        if self
            .refresh_in_flight
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let refresh_in_flight = Arc::clone(&self.refresh_in_flight);
        tokio::spawn(async move {
            if let Ok(models) = discover_models(&base_url, api_key.as_deref()).await {
                let _ = save_cached_models(PROVIDER_SYNTHETIC, &base_url, &models);
            }
            refresh_in_flight.store(false, Ordering::Release);
        });
    }
}

#[async_trait::async_trait]
impl ChatCompletionsDialect for SyntheticDialect {
    fn id(&self) -> InferenceEngineId {
        self.standard.id()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        self.standard.capabilities()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        self.standard.metadata()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        let base_url = self.standard.base_url();
        let api_key = self.standard.api_key();
        let cached = cached_models(PROVIDER_SYNTHETIC, &base_url).ok();
        if api_key.is_some() {
            let should_refresh = force_refresh_requested()
                || cached
                    .as_ref()
                    .map(|entry| entry.is_stale(cache_ttl()))
                    .unwrap_or(true);
            if should_refresh {
                self.schedule_model_refresh(base_url.clone(), api_key);
            }
        }
        if let Some(entry) = cached
            && !entry.models.is_empty()
        {
            return Ok(entry.models);
        }
        Ok(models_for_provider(PROVIDER_SYNTHETIC, false))
    }

    async fn resolve_request_config(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: &AgentInferenceRequest,
    ) -> anyhow::Result<ChatCompletionsRequestConfig> {
        self.standard.resolve_request_config(ctx, request).await
    }
}

pub struct SyntheticInferenceEngine {
    inner: ChatCompletionsEngine<SyntheticDialect>,
}

impl SyntheticInferenceEngine {
    pub fn new(config: SyntheticConfig) -> Self {
        Self {
            inner: ChatCompletionsEngine::new(SyntheticDialect {
                standard: StandardChatDialect::new(SYNTHETIC_SPEC, config.api_key, config.base_url),
                refresh_in_flight: Arc::new(AtomicBool::new(false)),
            }),
        }
    }

    pub fn api_key(&self) -> Option<String> {
        self.inner.dialect().standard.api_key()
    }

    pub fn base_url(&self) -> String {
        self.inner.dialect().standard.base_url()
    }
}

#[async_trait::async_trait]
impl InferenceEngine for SyntheticInferenceEngine {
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
                .join(format!("roder-ext-synthetic-tests-{}", std::process::id()));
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

        let unauth = SyntheticInferenceEngine::new(SyntheticConfig::default());
        let metadata = unauth.metadata();
        assert_eq!(metadata.name, "Synthetic");
        assert_eq!(metadata.auth_type, ProviderAuthType::ApiKey);
        assert_eq!(metadata.auth_label.as_deref(), Some("SYNTHETIC_API_KEY"));
        assert_eq!(metadata.auth_configured, Some(false));
        assert_eq!(unauth.base_url(), "https://api.synthetic.new/openai/v1");

        let configured = SyntheticInferenceEngine::new(SyntheticConfig {
            api_key: Some("secret".to_string()),
            base_url: Some("https://api.synthetic.new/v1/".to_string()),
        });
        assert_eq!(configured.metadata().auth_configured, Some(true));
        assert_eq!(configured.base_url(), "https://api.synthetic.new/v1");
    }

    #[tokio::test]
    async fn list_models_returns_alias_and_always_on_hf_models_without_credentials() {
        isolate_config_dir();
        let engine = SyntheticInferenceEngine::new(SyntheticConfig::default());
        let models = engine
            .list_models(InferenceProviderContext {
                provider_id: PROVIDER_SYNTHETIC,
            })
            .await
            .unwrap();
        for id in [
            "syn:large:text",
            "syn:small:text",
            "syn:large:vision",
            "syn:small:vision",
            "hf:zai-org/GLM-5.2",
            "hf:MiniMaxAI/MiniMax-M3",
            "hf:Qwen/Qwen3.6-27B",
            "hf:moonshotai/Kimi-K2.6",
            "hf:nvidia/NVIDIA-Nemotron-3-Super-120B-A12B-NVFP4",
            "hf:zai-org/GLM-4.7",
            "hf:zai-org/GLM-4.7-Flash",
            "hf:zai-org/GLM-5.1",
            "hf:openai/gpt-oss-120b",
            "hf:Qwen/Qwen3.5-397B-A17B",
        ] {
            assert!(
                models.iter().any(|model| model.id == id),
                "model {id} should be listed offline"
            );
        }
        assert_eq!(
            models
                .iter()
                .find(|m| m.id == "hf:zai-org/GLM-5.2")
                .unwrap()
                .context_window,
            Some(524_288)
        );
    }
}
