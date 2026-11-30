use roder_api::catalog::{PROVIDER_KIMI_CODE, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceEngine, InferenceEventStream,
    InferenceProviderContext, InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor,
    ProviderAuthType,
};
use roder_ext_openai_chat_completions::{
    ChatCompletionsDialect, ChatCompletionsEngine, ChatCompletionsRequestConfig,
};

use crate::auth::{
    DEFAULT_MANAGED_BASE_URL, DEFAULT_OPEN_PLATFORM_BASE_URL, access_token, has_stored_tokens,
    inference_headers,
};

#[derive(Debug, Clone, Default)]
pub struct KimiCodeConfig {
    pub api_key: Option<String>,
    pub base_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct KimiCodeProviderSpec {
    pub provider_id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub default_managed_base_url: &'static str,
    pub default_open_platform_base_url: &'static str,
    pub sort_order: i32,
    pub api_key_env: &'static str,
    pub api_key_aliases: &'static [&'static str],
    pub base_url_env: &'static str,
    pub base_url_aliases: &'static [&'static str],
}

impl Default for KimiCodeProviderSpec {
    fn default() -> Self {
        Self {
            provider_id: PROVIDER_KIMI_CODE,
            name: "Kimi Code",
            description: "Kimi Code (Moonshot AI) subscription inference (direct Kimi Code route).",
            default_managed_base_url: DEFAULT_MANAGED_BASE_URL,
            default_open_platform_base_url: DEFAULT_OPEN_PLATFORM_BASE_URL,
            sort_order: 25,
            api_key_env: "KIMI_CODE_API_KEY",
            api_key_aliases: &["RODER_KIMI_CODE_API_KEY"],
            base_url_env: "RODER_KIMI_CODE_BASE_URL",
            base_url_aliases: &["KIMI_CODE_BASE_URL"],
        }
    }
}

enum KimiAuth {
    ApiKey { key: String },
    OAuth { token: String },
}

struct KimiCodeDialect {
    config: KimiCodeConfig,
    spec: KimiCodeProviderSpec,
}

impl KimiCodeDialect {
    fn configured_base_url(&self) -> Option<String> {
        self.config
            .base_url
            .clone()
            .or_else(|| std::env::var(self.spec.base_url_env).ok())
            .or_else(|| {
                self.spec
                    .base_url_aliases
                    .iter()
                    .find_map(|alias| std::env::var(alias).ok())
            })
    }

    fn base_url_for(&self, auth: &KimiAuth) -> String {
        self.configured_base_url().unwrap_or_else(|| match auth {
            KimiAuth::ApiKey { .. } => self.spec.default_open_platform_base_url.to_string(),
            KimiAuth::OAuth { .. } => self.spec.default_managed_base_url.to_string(),
        })
    }

    fn api_key(&self) -> Option<String> {
        self.config
            .api_key
            .clone()
            .or_else(|| std::env::var(self.spec.api_key_env).ok())
            .or_else(|| {
                self.spec
                    .api_key_aliases
                    .iter()
                    .find_map(|alias| std::env::var(alias).ok())
            })
    }

    async fn resolve_auth(&self) -> anyhow::Result<KimiAuth> {
        if let Some(api_key) = self.api_key() {
            return Ok(KimiAuth::ApiKey { key: api_key });
        }
        if let Some(token) = access_token().await? {
            return Ok(KimiAuth::OAuth { token });
        }
        anyhow::bail!(
            "{} auth is missing; run `{}` or set {} / {}",
            self.spec.name,
            roder_api::cli_identity::auth_login_command("kimi-code"),
            self.spec.api_key_env,
            self.spec
                .api_key_aliases
                .first()
                .copied()
                .unwrap_or("RODER_KIMI_CODE_API_KEY")
        )
    }
}

#[async_trait::async_trait]
impl ChatCompletionsDialect for KimiCodeDialect {
    fn id(&self) -> InferenceEngineId {
        self.spec.provider_id.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities {
            streaming: true,
            tool_calls: true,
            parallel_tool_calls: true,
            reasoning_summaries: false,
            structured_output: true,
            image_input: false,
            prompt_cache: false,
            provider_metadata: true,
            tool_search: false,
        }
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: self.spec.name.to_string(),
            description: Some(self.spec.description.to_string()),
            auth_type: ProviderAuthType::OAuth,
            auth_label: Some("Kimi Code subscription or API key".to_string()),
            auth_configured: Some(self.api_key().is_some() || has_stored_tokens()),
            recommended: true,
            sort_order: self.spec.sort_order,
        }
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(self.spec.provider_id, false))
    }

    async fn resolve_request_config(
        &self,
        _ctx: InferenceTurnContext<'_>,
        _request: &AgentInferenceRequest,
    ) -> anyhow::Result<ChatCompletionsRequestConfig> {
        let auth = self.resolve_auth().await?;
        let base_url = self.base_url_for(&auth);
        let token = match &auth {
            KimiAuth::ApiKey { key } => key,
            KimiAuth::OAuth { token } => token,
        };
        let mut config = ChatCompletionsRequestConfig::bearer(self.spec.name, base_url, token);
        if matches!(auth, KimiAuth::OAuth { .. }) {
            config.headers = inference_headers()?;
            // Kimi managed coding API rejects some OpenAI-compat fields (e.g. stream_options).
            config.include_stream_usage = false;
            config.include_parallel_tool_calls = false;
        }
        Ok(config)
    }
}

pub struct KimiCodeInferenceEngine {
    inner: ChatCompletionsEngine<KimiCodeDialect>,
}

impl KimiCodeInferenceEngine {
    pub fn new(config: KimiCodeConfig, spec: KimiCodeProviderSpec) -> Self {
        Self {
            inner: ChatCompletionsEngine::new(KimiCodeDialect { config, spec }),
        }
    }
}

#[async_trait::async_trait]
impl InferenceEngine for KimiCodeInferenceEngine {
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
    use super::*;

    #[test]
    fn metadata_and_base_url_routing_follow_auth_mode() {
        let engine = KimiCodeInferenceEngine::new(
            KimiCodeConfig {
                api_key: Some("test-key".to_string()),
                base_url: None,
            },
            KimiCodeProviderSpec::default(),
        );
        let metadata = engine.metadata();
        assert_eq!(metadata.auth_type, ProviderAuthType::OAuth);
        assert_eq!(metadata.auth_configured, Some(true));

        let dialect = engine.inner.dialect();
        assert_eq!(
            dialect.base_url_for(&KimiAuth::OAuth {
                token: "t".to_string()
            }),
            DEFAULT_MANAGED_BASE_URL
        );
        assert_eq!(
            dialect.base_url_for(&KimiAuth::ApiKey {
                key: "k".to_string()
            }),
            DEFAULT_OPEN_PLATFORM_BASE_URL
        );
    }
}
