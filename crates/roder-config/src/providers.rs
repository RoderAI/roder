use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct InferenceRouterConfig {
    #[serde(default)]
    pub enabled: bool,
    pub router: Option<String>,
    pub profile: Option<String>,
    pub baseline_provider: Option<String>,
    pub baseline_model: Option<String>,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub extension: serde_json::Value,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub api_key: Option<String>,
    pub api_key_env: Option<String>,
    pub base_url: Option<String>,
    /// Wire protocol for custom inference providers; built-ins use their own transport.
    #[serde(default)]
    pub protocol: CustomProviderProtocol,
    /// Optional explicit model IDs for custom providers whose /models is unavailable.
    #[serde(default)]
    pub models: Vec<String>,
    /// Context window shared by the configured custom provider's models.
    pub context_window: Option<u32>,
    /// Tool names exposed to a custom Chat Completions model; empty permits all tools.
    #[serde(default)]
    pub tool_allowlist: Vec<String>,
    /// Capability overrides for a custom Responses endpoint.
    #[serde(default)]
    pub capabilities: roder_api::provider_capabilities::ResponsesProviderCapabilities,
    pub project_id: Option<String>,
    pub project_id_env: Option<String>,
    pub region: Option<String>,
    pub profile: Option<String>,
    pub http_referer: Option<String>,
    pub app_title: Option<String>,
    pub cli_path: Option<String>,
    pub permission_mode: Option<String>,
    pub setting_sources: Option<Vec<String>>,
    pub tool_search: Option<ToolSearchConfig>,
    /// OpenRouter provider routing preferences sent as the request's
    /// `provider` object (`only`, `order`, `allow_fallbacks`, `sort`,
    /// `max_price`, ...). Unset routes by price; `{}` restores OpenRouter's
    /// load balancing.
    pub routing: Option<serde_json::Map<String, serde_json::Value>>,
    /// Per-model OpenRouter routing keyed by model slug; replaces `routing`
    /// for that model.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub model_routing: HashMap<String, serde_json::Map<String, serde_json::Value>>,
    /// OpenAI or OpenRouter `service_tier` (for example `default`, `flex`,
    /// `priority`, `ultrafast`); a per-request tier takes precedence.
    pub service_tier: Option<String>,
}

#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CustomProviderProtocol {
    #[default]
    Responses,
    ChatCompletions,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelConfig {
    pub edit_tool: Option<String>,
    pub parallel_tool_calls: Option<bool>,
    pub tool_search: Option<ToolSearchConfig>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolSearchConfig {
    pub mode: Option<String>,
    pub max_catalog_items: Option<u32>,
    pub include_mcp: Option<bool>,
    pub include_skills: Option<bool>,
    pub fallback_to_explicit_tools: Option<bool>,
    pub provider_variant: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelHarnessProfileConfig {
    pub edit_tool: Option<String>,
    pub schema_policy: Option<String>,
    pub instruction_overlay: Option<String>,
    pub parallel_tool_calls: Option<bool>,
    pub auto_compact_token_limit: Option<u32>,
    pub reasoning: Option<ModelProfileReasoningConfig>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModelProfileReasoningConfig {
    pub orientation: Option<String>,
    pub execution: Option<String>,
    pub verification: Option<String>,
    pub recovery: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct EmbeddingProviderConfig {
    #[serde(default)]
    pub enabled: bool,
    pub model: Option<String>,
    pub api_key_env: Option<String>,
    pub endpoint: Option<String>,
    pub command: Option<Vec<String>>,
    pub dimensions: Option<usize>,
    pub encoding_format: Option<String>,
    pub latency: Option<String>,
}

impl Default for EmbeddingProviderConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            model: None,
            api_key_env: None,
            endpoint: None,
            command: None,
            dimensions: None,
            encoding_format: None,
            latency: None,
        }
    }
}

#[cfg(test)]
mod custom_provider_protocol_tests {
    use super::{CustomProviderProtocol, ProviderConfig};

    #[test]
    fn custom_provider_defaults_to_responses_and_accepts_chat_completions() {
        let default: ProviderConfig = toml::from_str("base_url = 'http://localhost/v1'").unwrap();
        assert_eq!(default.protocol, CustomProviderProtocol::Responses);
        let chat: ProviderConfig =
            toml::from_str("base_url = 'http://localhost/v1'\nprotocol = 'chat_completions'")
                .unwrap();
        assert_eq!(chat.protocol, CustomProviderProtocol::ChatCompletions);
        assert!(chat.tool_allowlist.is_empty());
        let restricted: ProviderConfig = toml::from_str(
            "protocol = 'chat_completions'\ncontext_window = 16384\ntool_allowlist = ['read_file', 'grep']",
        )
        .unwrap();
        assert_eq!(restricted.tool_allowlist, ["read_file", "grep"]);
        assert_eq!(restricted.context_window, Some(16_384));
        assert!(toml::from_str::<ProviderConfig>("protocol = 'chat'").is_err());
    }
}
