use roder_api::catalog::models_for_provider;
use roder_api::extension::InferenceEngineId;
use roder_api::inference::{
    AgentInferenceRequest, InferenceCapabilities, InferenceProviderContext,
    InferenceProviderMetadata, InferenceTurnContext, ModelDescriptor, ProviderAuthType,
};
use roder_http_kit::HttpAuth;
use serde_json::Value;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MaxTokensField {
    #[default]
    MaxTokens,
    MaxCompletionTokens,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ChatThinkingMode {
    /// Standard OpenAI-style `reasoning_effort` when reasoning is enabled.
    #[default]
    Standard,
    /// Always send `thinking: { type: "disabled" }` (Xiaomi MiMo).
    AlwaysDisabled,
    /// DeepSeek thinking toggle (`thinking: { type: enabled|disabled }`) plus
    /// mapped `reasoning_effort` when enabled.
    DeepSeekToggle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChatStreamOptions {
    /// Skip content/reasoning chunks that contain only whitespace.
    pub skip_whitespace_only_deltas: bool,
    /// Synthesize a char-based token usage estimate when the stream omits `usage`.
    pub fallback_usage_estimate: bool,
}

#[derive(Debug, Clone)]
pub struct ChatCompletionsRequestConfig {
    pub provider_name: String,
    pub base_url: String,
    pub auth: HttpAuth,
    pub headers: Vec<(String, String)>,
    pub max_tokens_field: MaxTokensField,
    pub thinking_mode: ChatThinkingMode,
    /// When false, omit `stream_options` (some managed APIs reject it).
    pub include_stream_usage: bool,
    /// When false, omit `parallel_tool_calls` even when tools are present.
    pub include_parallel_tool_calls: bool,
    /// Optional conversation-affinity HTTP header attached to requests when
    /// `prompt_cache_key` or `trace_id` is populated (e.g. `"x-session-id"` on OpenRouter).
    pub session_id_header: Option<&'static str>,
    pub stream_options: ChatStreamOptions,
}

impl ChatCompletionsRequestConfig {
    pub fn bearer(
        provider_name: impl Into<String>,
        base_url: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Self {
        Self {
            provider_name: provider_name.into(),
            base_url: base_url.into(),
            auth: HttpAuth::bearer(api_key),
            headers: Vec::new(),
            max_tokens_field: MaxTokensField::MaxTokens,
            thinking_mode: ChatThinkingMode::Standard,
            include_stream_usage: true,
            include_parallel_tool_calls: true,
            session_id_header: None,
            stream_options: ChatStreamOptions::default(),
        }
    }

    pub fn api_key_header(
        provider_name: impl Into<String>,
        base_url: impl Into<String>,
        api_key: impl Into<String>,
    ) -> Self {
        Self {
            provider_name: provider_name.into(),
            base_url: base_url.into(),
            auth: HttpAuth::header("api-key", api_key),
            headers: Vec::new(),
            max_tokens_field: MaxTokensField::MaxCompletionTokens,
            thinking_mode: ChatThinkingMode::AlwaysDisabled,
            include_stream_usage: true,
            include_parallel_tool_calls: true,
            session_id_header: None,
            stream_options: ChatStreamOptions::default(),
        }
    }

    /// Preset for OpenRouter's Chat Completions API: uses `max_completion_tokens`
    /// and attaches `x-session-id` for sticky backend KV-cache routing.
    pub fn openrouter(base_url: impl Into<String>, api_key: impl Into<String>) -> Self {
        Self::bearer("OpenRouter", base_url, api_key)
            .with_max_tokens_field(MaxTokensField::MaxCompletionTokens)
            .with_session_id_header("x-session-id")
    }

    pub fn with_max_tokens_field(mut self, field: MaxTokensField) -> Self {
        self.max_tokens_field = field;
        self
    }

    pub fn with_session_id_header(mut self, header: &'static str) -> Self {
        self.session_id_header = Some(header);
        self
    }
}

/// Extensible dialect trait for OpenAI-compatible Chat Completions providers.
#[async_trait::async_trait]
pub trait ChatCompletionsDialect: Send + Sync + 'static {
    fn id(&self) -> InferenceEngineId;

    fn capabilities(&self) -> InferenceCapabilities;

    fn metadata(&self) -> InferenceProviderMetadata;

    async fn list_models(
        &self,
        ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>>;

    fn tool_result_image_input(&self, _model: &str) -> bool {
        false
    }

    async fn resolve_request_config(
        &self,
        ctx: InferenceTurnContext<'_>,
        request: &AgentInferenceRequest,
    ) -> anyhow::Result<ChatCompletionsRequestConfig>;

    fn customize_request_body(&self, _request: &AgentInferenceRequest, _body: &mut Value) {}
}

/// Declarative descriptor for standard API-key Chat Completions providers.
#[derive(Debug, Clone)]
pub struct ChatProviderSpec {
    pub provider_id: &'static str,
    pub name: &'static str,
    pub missing_key_subject: Option<&'static str>,
    pub description: &'static str,
    pub default_base_url: Option<&'static str>,
    pub api_key_env: &'static str,
    pub api_key_aliases: &'static [&'static str],
    pub base_url_aliases: &'static [&'static str],
    pub sort_order: i32,
    pub recommended: bool,
    pub capabilities: InferenceCapabilities,
    pub thinking_mode: ChatThinkingMode,
    pub max_tokens_field: MaxTokensField,
    pub use_api_key_header: bool,
    pub stream_options: ChatStreamOptions,
}

/// Reusable [`ChatCompletionsDialect`] driven by a declarative [`ChatProviderSpec`].
#[derive(Debug, Clone)]
pub struct StandardChatDialect {
    spec: ChatProviderSpec,
    api_key_override: Option<String>,
    base_url_override: Option<String>,
}

impl StandardChatDialect {
    pub fn new(
        spec: ChatProviderSpec,
        api_key_override: Option<String>,
        base_url_override: Option<String>,
    ) -> Self {
        Self {
            spec,
            api_key_override,
            base_url_override,
        }
    }

    pub fn spec(&self) -> &ChatProviderSpec {
        &self.spec
    }

    /// Resolve API key: explicit override -> primary env -> env aliases -> `[providers.<id>]`.
    pub fn api_key(&self) -> Option<String> {
        resolve_api_key(
            self.spec.provider_id,
            self.api_key_override.clone(),
            self.spec.api_key_env,
            self.spec.api_key_aliases,
        )
    }

    /// Resolve base URL: explicit override -> `[providers.<id>]` -> env aliases -> default.
    pub fn base_url_opt(&self) -> Option<String> {
        resolve_base_url(
            self.spec.provider_id,
            self.base_url_override.clone(),
            self.spec.base_url_aliases,
            self.spec.default_base_url,
        )
    }

    pub fn base_url(&self) -> String {
        self.base_url_opt().unwrap_or_default()
    }

    pub fn request_config(
        &self,
        base_url: String,
        api_key: String,
    ) -> ChatCompletionsRequestConfig {
        let mut config = if self.spec.use_api_key_header {
            ChatCompletionsRequestConfig::api_key_header(self.spec.name, base_url, api_key)
        } else {
            ChatCompletionsRequestConfig::bearer(self.spec.name, base_url, api_key)
        };
        config.max_tokens_field = self.spec.max_tokens_field;
        config.thinking_mode = self.spec.thinking_mode;
        config.stream_options = self.spec.stream_options;
        config
    }

    pub fn missing_api_key_error(&self) -> anyhow::Error {
        let aliases = if self.spec.api_key_aliases.is_empty() {
            String::new()
        } else {
            format!(" (or {})", self.spec.api_key_aliases.join(", "))
        };
        let subject = self.spec.missing_key_subject.unwrap_or(self.spec.name);
        anyhow::anyhow!(
            "{} API key is missing; set {}{} or add it under [providers.{}] in your Roder config, then retry",
            subject,
            self.spec.api_key_env,
            aliases,
            self.spec.provider_id,
        )
    }
}

#[async_trait::async_trait]
impl ChatCompletionsDialect for StandardChatDialect {
    fn id(&self) -> InferenceEngineId {
        self.spec.provider_id.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        self.spec.capabilities.clone()
    }

    fn metadata(&self) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: self.spec.name.to_string(),
            description: Some(self.spec.description.to_string()),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some(self.spec.api_key_env.to_string()),
            auth_configured: Some(self.api_key().is_some()),
            recommended: self.spec.recommended,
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
        let Some(api_key) = self.api_key() else {
            return Err(self.missing_api_key_error());
        };
        let Some(base_url) = self.base_url_opt() else {
            anyhow::bail!("{} base URL is missing", self.spec.name);
        };
        Ok(self.request_config(base_url, api_key))
    }
}

pub fn resolve_api_key(
    provider_id: &str,
    explicit: Option<String>,
    primary_env: &str,
    aliases: &[&str],
) -> Option<String> {
    nonempty(explicit)
        .or_else(|| env_nonempty(primary_env))
        .or_else(|| first_env_nonempty(aliases))
        .or_else(|| config_api_key(provider_id))
}

pub fn resolve_base_url(
    provider_id: &str,
    explicit: Option<String>,
    env_aliases: &[&str],
    default: Option<&str>,
) -> Option<String> {
    nonempty(explicit)
        .or_else(|| config_base_url(provider_id))
        .or_else(|| first_env_nonempty(env_aliases))
        .or_else(|| default.map(ToString::to_string))
        .map(|value| value.trim_end_matches('/').to_string())
}

pub fn config_api_key(provider_id: &str) -> Option<String> {
    roder_config::load_config().ok().and_then(|config| {
        config.providers.get(provider_id).and_then(|provider| {
            nonempty(provider.api_key.clone())
                .or_else(|| provider.api_key_env.as_deref().and_then(env_nonempty))
        })
    })
}

pub fn config_base_url(provider_id: &str) -> Option<String> {
    roder_config::load_config().ok().and_then(|config| {
        config
            .providers
            .get(provider_id)
            .and_then(|provider| nonempty(provider.base_url.clone()))
    })
}

pub fn env_nonempty(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .and_then(|value| nonempty(Some(value)))
}

pub fn first_env_nonempty(keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| env_nonempty(key))
}

pub fn nonempty(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
