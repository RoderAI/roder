use roder_api::catalog::PROVIDER_ANTHROPIC;
use roder_api::inference::{AgentInferenceRequest, ToolSearchProviderVariant};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::TranscriptItem;
use serde_json::{Value, json};

const DEFAULT_MAX_TOKENS: u32 = 4096;

/// Beta header that enables mid-conversation `role: system` messages.
pub const MID_CONVERSATION_SYSTEM_BETA: &str = "mid-conversation-system-2026-04-07";

/// Beta header that enables native server-side context compaction.
pub const COMPACTION_BETA: &str = "compact-2026-01-12";
/// Context-management edit type for the `compact-2026-01-12` beta.
pub const COMPACTION_EDIT_TYPE: &str = "compact_20260112";
/// Anthropic rejects compaction triggers below 50k input tokens.
pub const MIN_COMPACTION_TRIGGER: u32 = 50_000;

/**
 * Map a canonical inference request to the Anthropic Messages request body.
 * Public so offline eval harnesses and sibling extensions can build exact
 * Anthropic Messages payloads directly.
 */
pub fn build_anthropic_request(request: &AgentInferenceRequest) -> Value {
    let mut messages = anthropic_messages(request);
    let developer_context = request
        .instructions
        .developer_context
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    /*
     * The per-turn developer context changes between turns by design, so
     * its rendering decides whether the conversation tier survives:
     *
     * - Models accepting mid-conversation system messages get it as a
     *   trailing `role: system` message, with an explicit breakpoint on
     *   the last stable message block. The cached conversation prefix
     *   keeps reading across turns; only the volatile tail re-processes.
     * - Other models get it as a trailing system block after the cached
     *   stable prefix. Anthropic invalidates the messages tier whenever
     *   system content changes, so the conversation history re-processes
     *   (as a ~1.25x cache write) once per turn-start on these models;
     *   the tools + system + developer prefix still reads from cache.
     */
    let system_role_context = developer_context.filter(|_| {
        anthropic_model_supports_system_role_messages(&request.model.model)
            && last_message_is_user(&messages)
    });
    let mut body = json!({
        "model": request.model.model,
        "max_tokens": request.output.max_tokens.unwrap_or(DEFAULT_MAX_TOKENS),
        "stream": true,
    });
    if let Some(tier) = request.runtime.service_tier.as_deref() {
        body["service_tier"] = json!(tier);
    }
    if let Some(text) = system_role_context {
        if let Some(block) = messages
            .last_mut()
            .and_then(|message| message["content"].as_array_mut())
            .and_then(|content| content.last_mut())
        {
            block["cache_control"] = json!({ "type": "ephemeral" });
        }
        messages.push(json!({
            "role": "system",
            "content": [{ "type": "text", "text": text }]
        }));
    } else {
        /*
         * Body-level cache_control auto-caches the last cacheable block,
         * so warm turns reuse the conversation prefix when nothing else
         * changed. With a trailing system-role message it stops reading
         * the conversation tier (live-probed), hence the explicit message
         * breakpoint on that path instead.
         */
        body["cache_control"] = json!({ "type": "ephemeral" });
    }
    body["messages"] = json!(messages);
    let mut system = Vec::new();
    if let Some(text) = request.instructions.system.as_deref() {
        system.push(json!({ "type": "text", "text": text }));
    }
    if let Some(text) = request.instructions.developer.as_deref() {
        system.push(json!({ "type": "text", "text": text }));
    }
    /*
     * Breakpoint on the last stable block (tools render before system, so
     * it covers tools + system + developer). The per-turn developer
     * context goes after it without a marker: when it changes between
     * turns the stable prefix still reads from cache.
     */
    if let Some(last) = system.last_mut() {
        last["cache_control"] = json!({ "type": "ephemeral" });
    }
    if system_role_context.is_none()
        && let Some(text) = developer_context
    {
        system.push(json!({ "type": "text", "text": text }));
    }
    if !system.is_empty() {
        body["system"] = json!(system);
    }
    if anthropic_model_accepts_sampling_params(&request.model.model) {
        if let Some(temperature) = request.output.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(top_p) = request.output.top_p {
            body["top_p"] = json!(top_p);
        }
    }
    if request.reasoning.enabled
        && let Some(level) = request.reasoning.level.as_deref()
        && anthropic_model_supports_effort(&request.model.model)
    {
        body["output_config"] = json!({ "effort": anthropic_effort(level) });
    }
    if !request.tools.is_empty() {
        body["tools"] = json!(anthropic_tools(request));
        body["tool_choice"] = anthropic_tool_choice(&request.tool_choice, &request.model.model);
    }
    if let Some(trigger) = anthropic_compaction_trigger(request) {
        body["context_management"] = json!({
            "edits": [{
                "type": COMPACTION_EDIT_TYPE,
                "trigger": { "type": "input_tokens", "value": trigger },
            }]
        });
    }
    body
}

/// Beta flags required by the request body (e.g. native compaction).
pub fn anthropic_betas(request: &AgentInferenceRequest) -> Vec<String> {
    let mut betas = Vec::new();
    if anthropic_compaction_trigger(request).is_some() {
        betas.push(COMPACTION_BETA.to_string());
    }
    let has_developer_context = request
        .instructions
        .developer_context
        .as_deref()
        .is_some_and(|text| !text.trim().is_empty());
    if has_developer_context && anthropic_model_supports_system_role_messages(&request.model.model)
    {
        betas.push(MID_CONVERSATION_SYSTEM_BETA.to_string());
    }
    betas
}

/// Returns the input-token trigger for server-side compaction when the runtime
/// requests it, clamped to Anthropic's minimum of 50k tokens.
fn anthropic_compaction_trigger(request: &AgentInferenceRequest) -> Option<u32> {
    request
        .runtime
        .auto_compact_token_limit
        .filter(|threshold| *threshold > 0)
        .map(|threshold| threshold.max(MIN_COMPACTION_TRIGGER))
}

/**
 * Whether a Claude model accepts mid-conversation `role: system` messages
 * under the `mid-conversation-system-2026-04-07` beta. Live-probed
 * 2026-06-11: claude-opus-4-8 and claude-fable-5 accept; claude-opus-4-7,
 * claude-opus-4-6, claude-sonnet-4-6 and claude-haiku-4-5 reject with
 * "role 'system' is not supported on this model".
 */
fn anthropic_model_supports_system_role_messages(model: &str) -> bool {
    model.starts_with("claude-opus-4-8") || model.starts_with("claude-fable")
}

/**
 * Mid-conversation system messages must follow a user-role message and cannot
 * open the conversation; requests violating that are rejected with a 400, so
 * the mapping falls back to the trailing-system-block rendering instead.
 */
fn last_message_is_user(messages: &[Value]) -> bool {
    messages.last().and_then(|message| message["role"].as_str()) == Some("user")
}

fn anthropic_messages(request: &AgentInferenceRequest) -> Vec<Value> {
    // Prefer the latest local/provider compaction boundary so emergency
    // client-side summaries and prior state snapshots are not buried under a
    // full pre-compact replay. Server-side `compact_20260112` still receives
    // the post-boundary window with context_management configured.
    let transcript = {
        let items = &request.transcript;
        match items.iter().rposition(is_anthropic_compaction_boundary) {
            Some(idx) => &items[idx..],
            None => items.as_slice(),
        }
    };
    transcript
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::UserMessage(message) => Some(json!({
                "role": "user",
                "content": [{ "type": "text", "text": message.text }]
            })),
            TranscriptItem::AssistantMessage(message) => Some(json!({
                "role": "assistant",
                "content": [{ "type": "text", "text": message.text }]
            })),
            TranscriptItem::ContextCompaction(compaction) => Some(json!({
                "role": "user",
                "content": [{
                    "type": "text",
                    "text": format!("Context summary:\n{}", compaction.summary)
                }]
            })),
            TranscriptItem::ToolCall(call) => Some(json!({
                "role": "assistant",
                "content": [{
                    "type": "tool_use",
                    "id": call.id,
                    "name": anthropic_tool_name(&call.name),
                    "input": parse_json_object(&call.arguments)
                }]
            })),
            TranscriptItem::ToolResult(result) => Some(json!({
                "role": "user",
                "content": [{
                    "type": "tool_result",
                    "tool_use_id": result.id,
                    "content": crate::media::tool_result_content(result),
                    "is_error": result.is_error
                }]
            })),
            _ => None,
        })
        .collect()
}

fn is_anthropic_compaction_boundary(item: &TranscriptItem) -> bool {
    matches!(item, TranscriptItem::ContextCompaction(_))
}

fn anthropic_tool_choice(choice: &ToolChoice, model: &str) -> Value {
    let forced_ok = anthropic_model_supports_forced_tool_choice(model);
    match choice {
        ToolChoice::Auto => json!({ "type": "auto" }),
        ToolChoice::None => json!({ "type": "none" }),
        ToolChoice::Any if forced_ok => json!({ "type": "any" }),
        ToolChoice::Specific(name) if forced_ok => {
            json!({ "type": "tool", "name": anthropic_tool_name(name) })
        }
        // Models that reject forced tool choice still call the tool when it is
        // the only sensible move; falling back to `auto` keeps the turn alive
        // instead of failing the whole request with a 400.
        _ => json!({ "type": "auto" }),
    }
}

/**
 * Whether a Claude model accepts forced tool choice (`{"type": "any"}` and
 * `{"type": "tool", ...}`). Fable, Opus, and Sonnet point releases after 5.0
 * (5.1, 5.2, 5.5, 5.6) reject both with
 * `tool_choice: type "tool" and "any" are not supported for this model.`;
 * earlier Claude models in the catalog still accept them.
 */
fn anthropic_model_supports_forced_tool_choice(model: &str) -> bool {
    !(model.starts_with("claude-fable-5-")
        || model.starts_with("claude-opus-5-")
        || model.starts_with("claude-sonnet-5-"))
}

/// Anthropic rejects tool names outside ^[a-zA-Z0-9_-]{1,128}$, but roder tool
/// names may contain dots (discovery.read, webwright.run_script). Dots become
/// "__" on the wire; canonical_tool_name reverses the mapping on response parse.
fn anthropic_tool_name(name: &str) -> String {
    name.replace('.', "__")
}

pub fn canonical_tool_name(wire_name: &str, tools: &[ToolSpec]) -> String {
    if tools.iter().any(|tool| tool.name == wire_name) {
        return wire_name.to_string();
    }
    tools
        .iter()
        .find(|tool| anthropic_tool_name(&tool.name) == wire_name)
        .map(|tool| tool.name.clone())
        .unwrap_or_else(|| wire_name.to_string())
}

fn anthropic_tools(request: &AgentInferenceRequest) -> Vec<Value> {
    let mut tools = Vec::new();
    if anthropic_provider_native_tool_search(request) {
        tools.push(json!({
            "type": anthropic_tool_search_type(request.runtime.tool_search.provider_variant),
            "name": "tool_search"
        }));
    }
    tools.extend(request.tools.iter().map(|tool| {
        let tool = tool.normalized_for_model(roder_api::ToolSchemaPolicy::warning());
        let mut value = json!({
            "name": anthropic_tool_name(&tool.name),
            "description": tool.description,
            "input_schema": tool.parameters,
        });
        if anthropic_provider_native_tool_search(request) {
            value["defer_loading"] = json!(true);
        }
        value
    }));
    tools
}

fn anthropic_provider_native_tool_search(request: &AgentInferenceRequest) -> bool {
    request.runtime.tool_search.is_provider_native_requested()
        && request.model.provider == PROVIDER_ANTHROPIC
        && anthropic_model_supports_tool_search(&request.model.model)
}

/**
 * Whether a Claude model id is known to support the dated Anthropic
 * tool-search tool variants. Public so offline eval fixtures exercise the
 * same support gating as the live request mapping.
 */
pub fn anthropic_model_supports_tool_search(model: &str) -> bool {
    model.starts_with("claude-sonnet-5")
        || model.starts_with("claude-opus-5")
        || model.starts_with("claude-sonnet-4-6")
        || model.starts_with("claude-opus-4-8")
        || model.starts_with("claude-fable")
        || model.starts_with("claude-4")
        || model.starts_with("claude-5")
}

// The Claude 5 family and Opus 4.7/4.8 reject sampling parameters (`temperature`,
// `top_p`, `top_k`) with a 400 — they must be omitted from the request body.
fn anthropic_model_accepts_sampling_params(model: &str) -> bool {
    !(model.starts_with("claude-fable")
        || model.starts_with("claude-opus-5")
        || model.starts_with("claude-sonnet-5")
        || model.starts_with("claude-opus-4-7")
        || model.starts_with("claude-opus-4-8"))
}

// Haiku-tier models reject output_config.effort with a 400; the catalog
// declares them REASONING_NONE (roder-api catalog.rs).
fn anthropic_model_supports_effort(model: &str) -> bool {
    !model.contains("haiku")
}

fn anthropic_tool_search_type(variant: ToolSearchProviderVariant) -> &'static str {
    match variant {
        ToolSearchProviderVariant::Default | ToolSearchProviderVariant::Regex => {
            "tool_search_tool_regex_20251119"
        }
        ToolSearchProviderVariant::Bm25 => "tool_search_tool_bm25_20251119",
    }
}

fn anthropic_effort(level: &str) -> &str {
    match level {
        "minimal" => "low",
        "xhigh" => "xhigh",
        level => level,
    }
}

pub(crate) fn parse_json_object(raw: &str) -> Value {
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(|value| value.is_object())
        .unwrap_or_else(|| json!({}))
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
