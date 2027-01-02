//! Provider dialect abstractions for OpenAI Responses-compatible endpoints.
//!
//! Each dialect encapsulates the wire-level differences of a Responses provider
//! (instructions placement, reasoning fields, prompt caching, compaction,
//! image forwarding, replay normalization, transport headers, and error
//! contextualization) so request mapping and transport code stay free of
//! scattered provider-profile branches.

use std::fmt::Debug;

use roder_api::ModelRef;
use roder_api::catalog::{
    PROVIDER_CODEX, PROVIDER_FIREWORKS, PROVIDER_OPENAI, PROVIDER_OPENROUTER, PROVIDER_SUPERGROK,
    PROVIDER_XAI, REASONING_MAX, REASONING_NONE, REASONING_ULTRA, lookup_provider_model,
    model_supports_reasoning_effort,
};
use roder_api::inference::{AgentInferenceRequest, InferenceProviderMetadata, ProviderAuthType};
use serde_json::{Value, json};

use crate::provider_errors::{fireworks_error_message, openrouter_error_message};

/// Wire-level behavior overrides for an OpenAI Responses-compatible provider.
pub trait ResponsesDialect: Send + Sync + Debug {
    /// Canonical dialect name (for diagnostics and debugging).
    fn name(&self) -> &'static str;

    /// Provider display name used in metadata and error messages when not
    /// overridden by a custom provider configuration.
    fn default_display_name(&self) -> &'static str;

    /// Canonical API-key environment variable for missing-key errors, if any.
    fn api_key_env(&self, provider_id: &str) -> Option<&'static str> {
        let _ = provider_id;
        None
    }

    /// Provider metadata surfaced in UI and provider catalogs.
    fn metadata(&self, display_name: &str, api_key_configured: bool) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: display_name.to_string(),
            description: Some(format!("{display_name} OpenAI-compatible provider")),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("API key".to_string()),
            auth_configured: Some(api_key_configured),
            recommended: true,
            sort_order: 20,
        }
    }

    /// Whether the endpoint accepts top-level `instructions`. Dialects returning
    /// `false` fold `system`/`developer`/`developer_context` into leading input
    /// messages instead.
    fn uses_top_level_instructions(&self) -> bool {
        true
    }

    /// Role used for per-turn `developer_context` input messages.
    fn developer_context_role(&self, provider_id: &str) -> &'static str {
        if provider_id == PROVIDER_CODEX {
            "developer"
        } else {
            "system"
        }
    }

    /// Apply provider-specific reasoning fields (and optional `include` list) to
    /// the request body when `request.reasoning.enabled` is true.
    fn apply_reasoning(&self, request: &AgentInferenceRequest, body: &mut Value);

    /// Turn reasoning off in the request body when `request.reasoning.enabled`
    /// is false. The default sends nothing, which leaves the effort to the
    /// provider's own default.
    fn apply_reasoning_off(&self, _request: &AgentInferenceRequest, _body: &mut Value) {}

    /// Apply provider-specific `include` fields unconditionally (e.g.
    /// `reasoning.encrypted_content` on Responses turns even when explicit
    /// reasoning config is disabled).
    fn apply_response_includes(&self, _request: &AgentInferenceRequest, _body: &mut Value) {}

    /// Whether per-request `runtime.service_tier` is forwarded on the wire.
    fn supports_request_service_tier(&self) -> bool {
        false
    }

    /// Whether `runtime.verbosity` is forwarded as `text.verbosity`.
    fn supports_text_verbosity(&self) -> bool {
        false
    }

    /// Whether the engine accepts a configured default `service_tier`.
    fn supports_default_service_tier(&self, provider_id: &str) -> bool {
        provider_id == PROVIDER_OPENAI
    }

    /// Whether `runtime.auto_compact_token_limit` emits `context_management`.
    fn supports_context_management(&self) -> bool {
        true
    }

    /// Whether `stream_turn` strips `context_management` for this `provider_id`.
    fn strips_context_management_on_stream(&self, provider_id: &str) -> bool {
        provider_id == PROVIDER_CODEX
    }

    /// Apply prompt-caching fields (`prompt_cache_key`, `session_id`, etc.).
    fn apply_prompt_cache(
        &self,
        request: &AgentInferenceRequest,
        thread_id: Option<&str>,
        body: &mut Value,
    );

    /// Whether hosted `web_search` tool definitions include `external_web_access`.
    fn web_search_external_access_field(&self) -> bool {
        true
    }

    /// Whether native `computer` tools are supported.
    fn supports_native_computer(&self) -> bool {
        false
    }

    /// Whether user and tool-result images are forwarded for `(provider, model)`.
    fn supports_images(&self, provider_id: &str, model: &str) -> bool {
        let _ = (provider_id, model);
        true
    }

    /// Whether raw assistant `message` items from `ProviderMetadata.output` are
    /// replayed verbatim instead of synthesized from canonical transcript items.
    fn replays_raw_assistant_messages(&self) -> bool {
        false
    }

    /// Whether replayed history items are normalized for OpenAI Responses
    /// (stripping `status` from reasoning items and hashing item IDs > 64 chars).
    fn normalizes_foreign_output(&self) -> bool {
        false
    }

    /// Whether `encrypted_content` must be stripped from replayed reasoning and
    /// compaction items.
    fn strips_encrypted_content_on_replay(&self) -> bool {
        false
    }

    /// Whether this dialect supports the Responses WebSocket transport.
    fn supports_websocket(&self) -> bool {
        false
    }

    /// Optional conversation-affinity HTTP header attached to requests.
    fn conversation_id_header<'a>(&self, thread_id: &'a str) -> Option<(&'static str, &'a str)> {
        let _ = thread_id;
        None
    }

    /// Wrap transport errors with provider-specific guidance.
    fn contextualize_transport_error(&self, err: anyhow::Error) -> anyhow::Error {
        err
    }
}

/// First-party OpenAI Responses dialect (also used by Codex and custom providers).
#[derive(Debug, Clone, Copy, Default)]
pub struct OpenAiDialect;

impl ResponsesDialect for OpenAiDialect {
    fn name(&self) -> &'static str {
        "openai"
    }

    fn default_display_name(&self) -> &'static str {
        "OpenAI"
    }

    fn api_key_env(&self, provider_id: &str) -> Option<&'static str> {
        (provider_id == PROVIDER_OPENAI).then_some("OPENAI_API_KEY")
    }

    fn apply_reasoning(&self, request: &AgentInferenceRequest, body: &mut Value) {
        body["reasoning"] = match request.reasoning.level.as_deref() {
            Some(level) => json!({
                "effort": openai_reasoning_effort_for_request(level),
                "summary": "auto"
            }),
            None => json!({ "summary": "auto" }),
        };
        body["include"] = json!(["reasoning.encrypted_content"]);
    }

    /// Models that reason by default keep doing so when the field is left
    /// out, so "none" has to be said to the ones that accept it.
    fn apply_reasoning_off(&self, request: &AgentInferenceRequest, body: &mut Value) {
        let model = ModelRef::roder(&request.model.provider, &request.model.model);
        if model_supports_reasoning_effort(&model, REASONING_NONE) {
            body["reasoning"] = json!({ "effort": REASONING_NONE });
        }
    }

    fn apply_response_includes(&self, _request: &AgentInferenceRequest, body: &mut Value) {
        match body.get_mut("include").and_then(Value::as_array_mut) {
            Some(arr) => {
                if !arr
                    .iter()
                    .any(|value| value.as_str() == Some("reasoning.encrypted_content"))
                {
                    arr.push(json!("reasoning.encrypted_content"));
                }
            }
            None => {
                body["include"] = json!(["reasoning.encrypted_content"]);
            }
        }
    }

    fn supports_text_verbosity(&self) -> bool {
        true
    }

    fn supports_request_service_tier(&self) -> bool {
        true
    }

    fn apply_prompt_cache(
        &self,
        request: &AgentInferenceRequest,
        thread_id: Option<&str>,
        body: &mut Value,
    ) {
        let key = request
            .runtime
            .prompt_cache_key
            .as_deref()
            .filter(|key| !key.is_empty())
            .or(thread_id.filter(|key| !key.is_empty()));
        if let Some(key) = key {
            body["prompt_cache_key"] = json!(key);
        }
        if request.model.provider != PROVIDER_CODEX
            && let Some(retention) = request
                .runtime
                .prompt_cache_retention
                .as_deref()
                .map(str::trim)
                .filter(|retention| !retention.is_empty())
        {
            body["prompt_cache_retention"] = json!(retention);
        }
    }

    fn supports_native_computer(&self) -> bool {
        true
    }

    fn replays_raw_assistant_messages(&self) -> bool {
        true
    }

    fn normalizes_foreign_output(&self) -> bool {
        true
    }

    fn supports_websocket(&self) -> bool {
        true
    }
}

/// xAI / SuperGrok Responses dialect.
#[derive(Debug, Clone, Copy, Default)]
pub struct XaiDialect;

impl ResponsesDialect for XaiDialect {
    fn name(&self) -> &'static str {
        "xai"
    }

    fn default_display_name(&self) -> &'static str {
        "xAI"
    }

    fn api_key_env(&self, provider_id: &str) -> Option<&'static str> {
        (provider_id == PROVIDER_XAI).then_some("XAI_API_KEY")
    }

    fn metadata(&self, _display_name: &str, api_key_configured: bool) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "xAI".to_string(),
            description: Some("xAI API key provider for Grok models".to_string()),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("XAI_API_KEY".to_string()),
            auth_configured: Some(api_key_configured),
            recommended: false,
            sort_order: 50,
        }
    }

    fn apply_reasoning(&self, request: &AgentInferenceRequest, body: &mut Value) {
        if xai_supports_reasoning(&request.model.provider, &request.model.model)
            && let Some(level) = request
                .reasoning
                .level
                .as_deref()
                .filter(|level| *level != "none")
        {
            body["reasoning"] = json!({ "effort": level });
        }
    }

    fn apply_prompt_cache(
        &self,
        _request: &AgentInferenceRequest,
        thread_id: Option<&str>,
        body: &mut Value,
    ) {
        if let Some(key) = thread_id.filter(|id| !id.is_empty()) {
            body["prompt_cache_key"] = json!(key);
        }
    }

    fn web_search_external_access_field(&self) -> bool {
        false
    }

    fn supports_images(&self, provider_id: &str, model: &str) -> bool {
        lookup_provider_model(provider_id, model)
            .map(|entry| entry.supports_images)
            .unwrap_or(true)
    }

    fn conversation_id_header<'a>(&self, thread_id: &'a str) -> Option<(&'static str, &'a str)> {
        (!thread_id.is_empty()).then_some(("x-grok-conv-id", thread_id))
    }

    fn contextualize_transport_error(&self, err: anyhow::Error) -> anyhow::Error {
        err.context("xAI Responses error")
    }
}

/// OpenRouter Responses dialect.
#[derive(Debug, Clone, Copy, Default)]
pub struct OpenRouterDialect;

impl ResponsesDialect for OpenRouterDialect {
    fn name(&self) -> &'static str {
        "openrouter"
    }

    fn default_display_name(&self) -> &'static str {
        "OpenRouter"
    }

    fn api_key_env(&self, _provider_id: &str) -> Option<&'static str> {
        Some("OPENROUTER_API_KEY")
    }

    fn metadata(&self, _display_name: &str, api_key_configured: bool) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "OpenRouter".to_string(),
            description: Some("OpenRouter API key provider for routed models".to_string()),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("OPENROUTER_API_KEY".to_string()),
            auth_configured: Some(api_key_configured),
            recommended: true,
            sort_order: 18,
        }
    }

    fn uses_top_level_instructions(&self) -> bool {
        false
    }

    fn apply_reasoning(&self, request: &AgentInferenceRequest, body: &mut Value) {
        if let Some(level) = request
            .reasoning
            .level
            .as_deref()
            .filter(|level| *level != "none")
        {
            body["reasoning"] = json!({ "effort": level });
        }
    }

    fn supports_request_service_tier(&self) -> bool {
        true
    }

    fn apply_prompt_cache(
        &self,
        request: &AgentInferenceRequest,
        thread_id: Option<&str>,
        body: &mut Value,
    ) {
        // OpenRouter caches per upstream provider. A session key pins every
        // turn of a conversation to one provider from the first request;
        // without it stickiness starts only after a cache hit, so early turns
        // scatter across cold caches.
        let key = request
            .runtime
            .prompt_cache_key
            .as_deref()
            .filter(|key| !key.is_empty())
            .or(thread_id.filter(|key| !key.is_empty()));
        if let Some(key) = key {
            body["prompt_cache_key"] = json!(key);
            body["session_id"] = json!(openrouter_session_id(key));
        }
    }

    fn conversation_id_header<'a>(&self, thread_id: &'a str) -> Option<(&'static str, &'a str)> {
        (!thread_id.is_empty()).then(|| ("x-session-id", openrouter_session_id(thread_id)))
    }

    fn contextualize_transport_error(&self, err: anyhow::Error) -> anyhow::Error {
        let message = openrouter_error_message(&err.to_string());
        err.context(message)
    }
}

/// Fireworks AI Responses dialect.
#[derive(Debug, Clone, Copy, Default)]
pub struct FireworksDialect;

impl ResponsesDialect for FireworksDialect {
    fn name(&self) -> &'static str {
        "fireworks"
    }

    fn default_display_name(&self) -> &'static str {
        "Fireworks AI"
    }

    fn api_key_env(&self, _provider_id: &str) -> Option<&'static str> {
        Some("FIREWORKS_API_KEY")
    }

    fn metadata(&self, _display_name: &str, api_key_configured: bool) -> InferenceProviderMetadata {
        InferenceProviderMetadata {
            name: "Fireworks AI".to_string(),
            description: Some(
                "Fireworks AI API key provider for account-scoped models".to_string(),
            ),
            auth_type: ProviderAuthType::ApiKey,
            auth_label: Some("FIREWORKS_API_KEY".to_string()),
            auth_configured: Some(api_key_configured),
            recommended: true,
            sort_order: 19,
        }
    }

    fn uses_top_level_instructions(&self) -> bool {
        false
    }

    fn apply_reasoning(&self, _request: &AgentInferenceRequest, _body: &mut Value) {}

    fn supports_context_management(&self) -> bool {
        false
    }

    fn apply_prompt_cache(
        &self,
        _request: &AgentInferenceRequest,
        _thread_id: Option<&str>,
        _body: &mut Value,
    ) {
    }

    fn strips_encrypted_content_on_replay(&self) -> bool {
        true
    }

    fn contextualize_transport_error(&self, err: anyhow::Error) -> anyhow::Error {
        let message = fireworks_error_message(&err.to_string());
        err.context(message)
    }
}

/// Resolve the built-in Responses dialect for a provider ID.
pub fn dialect_for_provider(provider_id: &str) -> &'static dyn ResponsesDialect {
    match provider_id {
        PROVIDER_XAI | PROVIDER_SUPERGROK => &XaiDialect,
        PROVIDER_OPENROUTER => &OpenRouterDialect,
        PROVIDER_FIREWORKS => &FireworksDialect,
        _ => &OpenAiDialect,
    }
}

/// Whether the Responses replay forwards tool-result images for `model` on the
/// provider `provider_id`. Engines that delegate to [`crate::OpenAiResponsesEngine`]
/// (Codex, SuperGrok) call this so they answer exactly as it does.
pub fn forwards_tool_result_images(provider_id: &str, model: &str) -> bool {
    dialect_for_provider(provider_id).supports_images(provider_id, model)
}

fn openai_reasoning_effort_for_request(effort: &str) -> &str {
    if effort == REASONING_ULTRA {
        REASONING_MAX
    } else {
        effort
    }
}

/// OpenRouter's sticky-routing key (`session_id`) is at most 256 characters.
fn openrouter_session_id(key: &str) -> &str {
    match key.char_indices().nth(256) {
        Some((end, _)) => &key[..end],
        None => key,
    }
}

/// xAI rejects `reasoning.effort` on models without configurable reasoning, so
/// send it only when the catalog lists an effort other than `none`.
fn xai_supports_reasoning(provider_id: &str, model: &str) -> bool {
    lookup_provider_model(provider_id, model).is_some_and(|entry| {
        entry
            .supported_reasoning
            .iter()
            .any(|option| option.effort != "none")
    })
}
