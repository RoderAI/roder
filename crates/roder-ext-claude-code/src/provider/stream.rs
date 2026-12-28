use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use async_stream::try_stream;
use claude_code_sdk_rust::{MessageResponse, StreamEvent};
use roder_api::catalog::PROVIDER_CLAUDE_CODE;
use roder_api::inference::{
    CompletionMetadata, HostedToolCallCompleted, HostedToolCallStarted, HostedToolCallUpdated,
    HostedToolResult, InferenceEvent, InferenceEventStream, InferenceFailure, MessageDelta,
    ReasoningDelta, TokenUsage, ToolCallCompleted, ToolCallDelta,
};
use serde_json::json;
use tokio::sync::mpsc;

use super::continuity::{SessionContinuity, clear_session, commit_session};
use super::failure::{cause, failure_message};
use super::hosted_results::output_text;
use super::reconnect::{Reconnect, network_failure};

pub(super) fn map_stream_events(
    mut events: mpsc::UnboundedReceiver<StreamEvent>,
    mut reconnect: Reconnect,
    continuity: Arc<Mutex<SessionContinuity>>,
    synced: Vec<u64>,
) -> InferenceEventStream {
    Box::pin(try_stream! {
        let mut saw_partial_text = false;
        let mut accumulated_text = String::new();
        let mut pending_thinking = String::new();
        // Tracks how far into `accumulated_text` the trailing full-message echo
        // has been re-matched. Under `include_partial_messages`, the SDK streams
        // incremental `content_block_delta` chunks and then re-emits the full
        // text of every block from the final `AssistantMsg`. Those echoes replay
        // the already-streamed text from the start, one block at a time, so we
        // walk `accumulated_text` and drop each chunk that matches. Reset to 0 on
        // any genuinely new text, since echoes only ever arrive contiguously at
        // the end of the message.
        let mut echo_match_pos = 0usize;
        // Text streamed since the last message boundary. The CLI runs a whole
        // agent loop in one inference stream, so each text block is committed
        // as its own assistant message; otherwise every narration line before
        // a tool call would be merged into one final message, ordered after
        // all of the turn's tool calls.
        let mut segment_text = String::new();
        let mut completed = false;
        // Set when the CLI started a new conversation mid-turn
        // (`conversation_reset`): its history no longer matches the synced
        // transcript prefix, so the turn must not be committed for reuse.
        let mut conversation_reset = false;
        // The CLI runs its own agent loop, so the turn result's usage sums every
        // API request in the turn. Track the latest request separately: its
        // prompt plus output is what occupies the context window.
        let mut last_request = LastRequestUsage::default();
        let mut last_session_id: Option<String> = None;
        let mut resume_id = None;
        let mut last_stop_reason: Option<String> = None;
        // Tool-use ids for `mcp__roder__*` tools. Those tools are executed
        // in-process by the SDK MCP handler, which routes through Roder's
        // TurnToolExecutor and emits the canonical tool-call lifecycle events.
        // The provider must NOT also surface them from the CLI stream: doing so
        // makes the runtime try to execute a tool literally named
        // `mcp__roder__read_file` (which is not registered, so it fails) and
        // produces duplicate, failing rows that trip the reliability limit.
        let mut mcp_tool_ids: HashSet<String> = HashSet::new();
        // Tool-use ids for non-Roder MCP servers the CLI executes itself (e.g.
        // Claude-in-Chrome browser tools). Roder never runs these, so they are
        // surfaced as hosted tool calls for visibility instead of runtime tool
        // calls -- emitting `ToolCallCompleted` would make the runtime try to
        // execute a tool it never registered. `hosted_pending` maps a started
        // id to its tool name and arguments until its result arrives.
        let mut hosted_pending: HashMap<String, (String, String)> = HashMap::new();
        let mut hosted_done: HashSet<String> = HashSet::new();
        while let Some(event) = events.recv().await {
            match event {
                StreamEvent::ContentChunk(text) => {
                    if text.starts_with("API Error:") && network_failure(&text) {
                        continue;
                    }
                    if completed {
                        continue;
                    }
                    if !accumulated_text.is_empty()
                        && echo_match_pos < accumulated_text.len()
                        && accumulated_text[echo_match_pos..].starts_with(&text)
                    {
                        echo_match_pos += text.len();
                        continue;
                    }
                    saw_partial_text = true;
                    echo_match_pos = 0;
                    accumulated_text.push_str(&text);
                    segment_text.push_str(&text);
                    yield InferenceEvent::MessageDelta(MessageDelta { text, phase: None });
                }
                StreamEvent::ThinkingChunk { thinking, signature } => {
                    if completed {
                        continue;
                    }
                    // Only the SDK's final blocks carry signatures. Match them in
                    // order, preserving repeated live deltas and final-only blocks.
                    if signature.is_none() {
                        pending_thinking.push_str(&thinking);
                    } else if pending_thinking.starts_with(&thinking) {
                        pending_thinking.drain(..thinking.len());
                        continue;
                    }
                    yield InferenceEvent::ReasoningDelta(ReasoningDelta { text: thinking });
                }
                StreamEvent::ToolUseStart { id, name, input } => {
                    if !completed && !segment_text.is_empty() {
                        yield InferenceEvent::OutputItemCompleted(assistant_segment_item(
                            std::mem::take(&mut segment_text),
                        ));
                    }
                    if name.starts_with("mcp__roder__") || name == "ToolSearch" {
                        // Executed in-process via the MCP handler (or by the
                        // CLI itself for deferred-tool schema lookup). Skip
                        // runtime tool-call emission.
                        mcp_tool_ids.insert(id);
                        continue;
                    }
                    if name.starts_with("mcp__") {
                        // A non-Roder MCP server the CLI runs itself (e.g.
                        // Claude-in-Chrome). Suppress the runtime tool-call path
                        // and surface it as a hosted tool call instead. Under
                        // `include_partial_messages` the same tool-use arrives
                        // twice: once at `content_block_start` (empty input) and
                        // once in the final assistant message (full input); emit
                        // `started` on first sight, an update once the full input
                        // is known, and another with the tool's result.
                        mcp_tool_ids.insert(id.clone());
                        if hosted_done.contains(&id) {
                            continue;
                        }
                        if !hosted_pending.contains_key(&id) {
                            hosted_pending.insert(id.clone(), (name.clone(), "{}".to_string()));
                            yield InferenceEvent::HostedToolCallStarted(HostedToolCallStarted {
                                id: id.clone(),
                                name: name.clone(),
                            });
                        }
                        if !input.is_empty() {
                            let arguments = serde_json::Value::Object(input).to_string();
                            hosted_pending.insert(id.clone(), (name.clone(), arguments.clone()));
                            yield InferenceEvent::HostedToolCallUpdated(HostedToolCallUpdated {
                                id,
                                name,
                                arguments,
                                result: None,
                            });
                        }
                        continue;
                    }
                    if !input.is_empty() {
                        yield InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                            id,
                            name,
                            arguments: serde_json::Value::Object(input).to_string(),
                        });
                    }
                }
                StreamEvent::ToolUseDelta { id, partial_input } => {
                    if mcp_tool_ids.contains(&id) {
                        continue;
                    }
                    yield InferenceEvent::ToolCallDelta(ToolCallDelta { id, arguments_delta: partial_input });
                }
                StreamEvent::ToolResult { tool_use_id, content, is_error } => {
                    if let Some((name, arguments)) = hosted_pending.remove(&tool_use_id) {
                        hosted_done.insert(tool_use_id.clone());
                        yield InferenceEvent::HostedToolCallUpdated(HostedToolCallUpdated {
                            id: tool_use_id,
                            name,
                            arguments,
                            result: Some(HostedToolResult {
                                output: output_text(content.as_ref()),
                                is_error: is_error.unwrap_or(false),
                            }),
                        });
                        continue;
                    }
                    if hosted_done.contains(&tool_use_id) {
                        continue;
                    }
                    yield InferenceEvent::ProviderMetadata(json!({
                        "provider": PROVIDER_CLAUDE_CODE,
                        "toolResult": {
                            "toolUseId": tool_use_id,
                            "isError": is_error.unwrap_or(false),
                            "content": content.unwrap_or(serde_json::Value::Null),
                        }
                    }));
                }
                StreamEvent::RateLimit(info) => {
                    yield InferenceEvent::ProviderMetadata(json!({
                        "provider": PROVIDER_CLAUDE_CODE,
                        "rateLimit": info,
                    }));
                }
                StreamEvent::Complete(response) => {
                    pending_thinking.clear();
                    if !response.session_id.trim().is_empty() {
                        resume_id = Some(response.session_id.clone());
                    }
                    if response.content.starts_with("API Error:") && network_failure(&response.content) {
                        continue;
                    }
                    // One assistant message (or a usage-bearing message delta)
                    // finished. A turn with tool calls produces several of
                    // these — the turn only ends at TurnComplete below.
                    if completed {
                        continue;
                    }
                    if let Some(usage) = usage_from_response(&response) {
                        last_request.observe(&usage);
                        yield InferenceEvent::Usage(usage);
                    }
                    if !response.content.is_empty() && !saw_partial_text {
                        segment_text.push_str(&response.content);
                        yield InferenceEvent::MessageDelta(MessageDelta { text: response.content.clone(), phase: None });
                    }
                    if !segment_text.is_empty() {
                        yield InferenceEvent::OutputItemCompleted(assistant_segment_item(
                            std::mem::take(&mut segment_text),
                        ));
                    }
                    if response.content.is_empty() {
                        continue;
                    }
                    last_session_id = Some(response.session_id);
                    last_stop_reason = response.stop_reason;
                    // Assistant-message boundary: the next message streams its
                    // own deltas and echoes, so reset the echo-dedup state.
                    accumulated_text.clear();
                    echo_match_pos = 0;
                }
                StreamEvent::TurnComplete(response) => {
                    if completed {
                        continue;
                    }
                    // A call the CLI refused to run never gets a result.
                    for (id, (name, arguments)) in std::mem::take(&mut hosted_pending) {
                        hosted_done.insert(id.clone());
                        yield InferenceEvent::HostedToolCallCompleted(HostedToolCallCompleted {
                            id,
                            name,
                            arguments,
                        });
                    }
                    if let Some(usage) = usage_from_response(&response) {
                        yield InferenceEvent::Usage(
                            usage.with_context_tokens(last_request.context_tokens()),
                        );
                    }
                    completed = true;
                    let session_id = (!response.session_id.trim().is_empty())
                        .then_some(response.session_id)
                        .or(last_session_id.take());
                    if conversation_reset {
                        clear_session(&continuity);
                    } else {
                        commit_session(&continuity, session_id.as_deref(), &synced);
                    }
                    yield InferenceEvent::Completed(CompletionMetadata {
                        stop_reason: response.stop_reason.or(last_stop_reason.take()),
                        provider_response_id: session_id,
                    });
                }
                StreamEvent::ConversationReset(reset) => {
                    conversation_reset = true;
                    clear_session(&continuity);
                    yield InferenceEvent::ProviderMetadata(json!({
                        "provider": PROVIDER_CLAUDE_CODE,
                        "conversationReset": {
                            "newConversationId": reset.new_conversation_id,
                            "sessionId": reset.session_id,
                        },
                    }));
                }
                StreamEvent::Error(message) => {
                    if completed {
                        continue;
                    }
                    if !conversation_reset
                        && let Some(session) = resume_id.as_deref()
                        && let Some(delay) = reconnect.retry_delay(cause(&message))
                    {
                        events.close();
                        clear_session(&continuity);
                        yield InferenceEvent::ProviderMetadata(json!({
                            "provider": PROVIDER_CLAUDE_CODE,
                            "reconnectingInSeconds": delay.as_secs(),
                        }));
                        events = reconnect.resume(session, delay).await?;
                        accumulated_text.clear();
                        pending_thinking.clear();
                        echo_match_pos = 0;
                        saw_partial_text = false;
                        last_session_id = None;
                        last_stop_reason = None;
                        continue;
                    }
                    // The turn failed (possibly a stale/invalid resume). Drop the
                    // session so the next attempt replays the full transcript.
                    clear_session(&continuity);
                    yield InferenceEvent::Failed(InferenceFailure { message: failure_message(&message) });
                    return;
                }
            }
        }
        // Complete any hosted tool rows still open so they never hang in the UI
        // if the stream ended before their results arrived.
        if !completed {
            for (id, (name, arguments)) in std::mem::take(&mut hosted_pending) {
                yield InferenceEvent::HostedToolCallCompleted(HostedToolCallCompleted {
                    id,
                    name,
                    arguments,
                });
            }
        }
        // The CLI stream ended without a result message (e.g. the process
        // died after its last assistant message). Close the turn with what
        // we saw so the runtime never hangs waiting for completion.
        if !completed && (last_session_id.is_some() || last_stop_reason.is_some()) {
            if conversation_reset {
                clear_session(&continuity);
            } else {
                commit_session(&continuity, last_session_id.as_deref(), &synced);
            }
            yield InferenceEvent::Completed(CompletionMetadata {
                stop_reason: last_stop_reason,
                provider_response_id: last_session_id,
            });
        }
    })
}

/// A completed assistant text segment. It deliberately has no `id`: the
/// runtime persists id-less assistant messages as plain transcript messages
/// without raw provider output, so other providers never replay it as a
/// native output item.
fn assistant_segment_item(text: String) -> serde_json::Value {
    json!({
        "type": "message",
        "role": "assistant",
        "content": [{ "type": "output_text", "text": text }],
    })
}

/// Prompt and output size of the most recent API request in a CLI turn.
///
/// The CLI reports one request's usage on several messages (each assistant
/// content block, then the streamed `message_delta` carrying the final output
/// count), so the latest values win rather than being summed. A
/// `message_delta` may omit the prompt counts; the request's prompt is then
/// kept from its assistant message.
#[derive(Default)]
pub(super) struct LastRequestUsage {
    prompt_tokens: u32,
    completion_tokens: u32,
}

impl LastRequestUsage {
    pub(super) fn observe(&mut self, usage: &TokenUsage) {
        if usage.prompt_tokens > 0 {
            self.prompt_tokens = usage.prompt_tokens;
        }
        self.completion_tokens = usage.completion_tokens;
    }

    pub(super) fn context_tokens(&self) -> Option<u32> {
        (self.prompt_tokens > 0).then(|| self.prompt_tokens.saturating_add(self.completion_tokens))
    }
}

pub(super) fn usage_from_response(response: &MessageResponse) -> Option<TokenUsage> {
    let usage = response.usage.as_ref()?;
    let prompt_tokens = number_from_usage(
        usage,
        &[
            "input_tokens",
            "inputTokens",
            "prompt_tokens",
            "promptTokens",
            "cache_creation_input_tokens",
            "cacheCreationInputTokens",
            "cache_read_input_tokens",
            "cacheReadInputTokens",
        ],
    )
    .unwrap_or(0);
    let cached_prompt_tokens =
        number_from_usage(usage, &["cache_read_input_tokens", "cacheReadInputTokens"]);
    let cache_creation_prompt_tokens = number_from_usage(
        usage,
        &["cache_creation_input_tokens", "cacheCreationInputTokens"],
    );
    let completion_tokens = number_from_usage(
        usage,
        &[
            "output_tokens",
            "outputTokens",
            "completion_tokens",
            "completionTokens",
        ],
    )
    .unwrap_or(0);
    let total_tokens = number_from_usage(usage, &["total_tokens", "totalTokens"])
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));
    if prompt_tokens == 0 && completion_tokens == 0 && total_tokens == 0 {
        return None;
    }
    Some(
        TokenUsage::new(prompt_tokens, completion_tokens, total_tokens)
            .with_cached_prompt_tokens(cached_prompt_tokens.unwrap_or(0))
            .with_cache_creation_prompt_tokens(cache_creation_prompt_tokens.unwrap_or(0)),
    )
}

fn number_from_usage(usage: &HashMap<String, serde_json::Value>, keys: &[&str]) -> Option<u32> {
    let total = usage.iter().fold(0u32, |total, (key, value)| {
        total.saturating_add(number_from_usage_value(key, value, keys))
    });
    (total > 0).then_some(total)
}

fn number_from_usage_value(key: &str, value: &serde_json::Value, keys: &[&str]) -> u32 {
    let direct = if keys.iter().any(|candidate| candidate == &key) {
        json_u32(value).unwrap_or(0)
    } else {
        0
    };
    let nested = value
        .as_object()
        .map(|object| {
            object.iter().fold(0u32, |total, (key, value)| {
                total.saturating_add(number_from_usage_value(key, value, keys))
            })
        })
        .unwrap_or(0);
    direct.saturating_add(nested)
}

fn json_u32(value: &serde_json::Value) -> Option<u32> {
    value
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .or_else(|| value.as_i64().and_then(|value| u32::try_from(value).ok()))
        .or_else(|| {
            value
                .as_f64()
                .filter(|value| value.is_finite() && *value >= 0.0)
                .and_then(|value| u32::try_from(value as u64).ok())
        })
        .or_else(|| value.as_str().and_then(|value| value.parse::<u32>().ok()))
}
