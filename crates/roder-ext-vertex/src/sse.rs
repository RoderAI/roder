use std::time::Duration;

use roder_api::inference::{
    CompletionMetadata, InferenceEvent, InferenceEventStream, InferenceFailure, MessageDelta,
    ReasoningDelta,
};
use roder_api::reliability::ReliabilityRequestPolicy;
use roder_api::sse::SseFrame;
use roder_ext_anthropic::{SseStreamParser, SseTurnConfig, build_stream_client, start_sse_stream};
use serde_json::{Value, json};

use crate::mapping::{
    canonical_stop_reason, extract_usage, part_message_text, part_thought_text, part_tool_call,
};

const DEFAULT_STREAM_IDLE_TIMEOUT: Duration = Duration::from_secs(120);
const STREAM_IDLE_TIMEOUT_ENV: &str = "RODER_VERTEX_STREAM_IDLE_TIMEOUT_MS";

/**
 * The read timeout turns a stalled-but-TCP-alive connection into a stream
 * error so the host can recover. Vertex sends no ping frames, so the default
 * is generous enough to survive long thinking pauses between chunks.
 */
pub(crate) fn vertex_stream_client() -> anyhow::Result<reqwest::Client> {
    build_stream_client(STREAM_IDLE_TIMEOUT_ENV, DEFAULT_STREAM_IDLE_TIMEOUT)
}

pub(crate) struct VertexTurnRequest {
    pub(crate) client: reqwest::Client,
    pub(crate) url: String,
    pub(crate) access_token: String,
    pub(crate) body: Value,
    pub(crate) policy: ReliabilityRequestPolicy,
}

/// Sends the first request and returns the retrying event stream for the turn,
/// reusing the shared SSE early-retry driver from `roder-ext-anthropic`.
pub(crate) async fn start_vertex_stream(
    turn: VertexTurnRequest,
) -> anyhow::Result<InferenceEventStream> {
    let config = SseTurnConfig {
        provider_name: "Vertex AI",
        client: turn.client,
        url: turn.url,
        headers: vec![(
            "authorization".to_string(),
            format!("Bearer {}", turn.access_token),
        )],
        body: turn.body,
        policy: turn.policy,
    };
    start_sse_stream(config, VertexStreamState::default).await
}

/**
 * Accumulates `streamGenerateContent?alt=sse` chunks. Each `data:` frame is a
 * full GenerateContentResponse with incremental candidate parts; there is no
 * terminal frame — the turn is complete at EOF once a `finishReason` has been
 * seen. The accumulated parts reconstruct a non-streaming response for the
 * ProviderMetadata event so thought-signature replay works on later turns.
 */
#[derive(Default)]
pub(crate) struct VertexStreamState {
    parts: Vec<Value>,
    response_id: Option<String>,
    model_version: Option<String>,
    finish_reason: Option<String>,
    usage: Option<Value>,
    emitted_tool_call: bool,
    blocked: bool,
    terminated: bool,
}

impl VertexStreamState {
    /// Parses one decoded [`SseFrame`] into inference events. An in-stream
    /// `error` payload surfaces as a terminal `Failed` event.
    pub(crate) fn push_sse_frame(
        &mut self,
        frame: &SseFrame,
    ) -> anyhow::Result<Vec<InferenceEvent>> {
        if frame.data.is_empty() || frame.is_done() {
            return Ok(Vec::new());
        }
        let chunk: Value = serde_json::from_str(&frame.data)
            .map_err(|_| anyhow::anyhow!("Vertex AI stream sent an unparseable data frame"))?;
        if let Some(error) = chunk.get("error") {
            let status = error.get("status").and_then(Value::as_str).unwrap_or("");
            let message = error.get("message").and_then(Value::as_str).unwrap_or("");
            self.terminated = true;
            return Ok(vec![InferenceEvent::Failed(InferenceFailure {
                message: format!("Vertex AI stream error ({status}): {message}"),
            })]);
        }
        Ok(self.push_chunk(&chunk))
    }

    #[cfg(test)]
    pub(crate) fn push_frame(&mut self, frame: &str) -> anyhow::Result<Vec<InferenceEvent>> {
        let mut decoder = roder_api::sse::SseDecoder::new();
        let mut events = Vec::new();
        for parsed in decoder.push(frame.as_bytes()) {
            events.extend(self.push_sse_frame(&parsed)?);
        }
        if let Some(parsed) = decoder.finish() {
            events.extend(self.push_sse_frame(&parsed)?);
        }
        Ok(events)
    }

    fn push_chunk(&mut self, chunk: &Value) -> Vec<InferenceEvent> {
        let mut events = Vec::new();
        if let Some(block_reason) = chunk
            .pointer("/promptFeedback/blockReason")
            .and_then(Value::as_str)
        {
            // A pre-generation safety block arrives as a promptFeedback-only
            // frame with no candidates or finishReason. It is deterministic,
            // so surface it as a terminal Failed instead of letting EOF treat
            // the missing finishReason as retryable truncation.
            self.blocked = true;
            self.terminated = true;
            return vec![InferenceEvent::Failed(InferenceFailure {
                message: format!("Vertex AI blocked the prompt ({block_reason})"),
            })];
        }
        if let Some(id) = chunk.get("responseId").and_then(Value::as_str) {
            self.response_id = Some(id.to_string());
        }
        if let Some(version) = chunk.get("modelVersion").and_then(Value::as_str) {
            self.model_version = Some(version.to_string());
        }
        if let Some(usage) = chunk.get("usageMetadata") {
            self.usage = Some(usage.clone());
        }
        if let Some(reason) = chunk
            .pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
        {
            self.finish_reason = Some(reason.to_string());
        }
        let parts = chunk
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for part in parts {
            if let Some(thought) = part_thought_text(&part) {
                if !thought.is_empty() {
                    events.push(InferenceEvent::ReasoningDelta(ReasoningDelta {
                        text: thought.to_string(),
                    }));
                }
            } else if let Some(text) = part_message_text(&part) {
                if !text.is_empty() {
                    events.push(InferenceEvent::MessageDelta(MessageDelta {
                        text: text.to_string(),
                        phase: None,
                    }));
                }
            } else if let Some(call) = part_tool_call(&part) {
                self.emitted_tool_call = true;
                events.push(InferenceEvent::ToolCallCompleted(call));
            }
            self.parts.push(part);
        }
        events
    }

    pub(crate) fn saw_finish_reason(&self) -> bool {
        self.finish_reason.is_some()
    }

    /// True once a pre-generation `promptFeedback.blockReason` was seen; the
    /// emitted `Failed` is deterministic and must not be retried.
    pub(crate) fn was_blocked(&self) -> bool {
        self.blocked
    }

    /// Terminal events emitted at EOF: usage, the reconstructed provider
    /// response, and completion metadata.
    pub(crate) fn finish(self) -> Vec<InferenceEvent> {
        let mut events = Vec::new();
        if let Some(usage) = self.usage.as_ref() {
            events.push(InferenceEvent::Usage(extract_usage(usage)));
        }
        let mut response = json!({
            "candidates": [{
                "content": { "role": "model", "parts": self.parts }
            }]
        });
        if let Some(reason) = self.finish_reason.as_ref() {
            response["candidates"][0]["finishReason"] = json!(reason);
        }
        if let Some(id) = self.response_id.as_ref() {
            response["responseId"] = json!(id);
        }
        if let Some(version) = self.model_version.as_ref() {
            response["modelVersion"] = json!(version);
        }
        if let Some(usage) = self.usage {
            response["usageMetadata"] = usage;
        }
        events.push(InferenceEvent::ProviderMetadata(response));
        events.push(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: self
                .finish_reason
                .map(|reason| canonical_stop_reason(&reason, self.emitted_tool_call)),
            provider_response_id: self.response_id,
        }));
        events
    }
}

impl SseStreamParser for VertexStreamState {
    fn push_sse_frame(&mut self, frame: &SseFrame) -> anyhow::Result<Vec<InferenceEvent>> {
        VertexStreamState::push_sse_frame(self, frame)
    }

    fn is_terminal(&self) -> bool {
        self.terminated
    }

    fn is_early_failure_retryable(&self) -> bool {
        !self.was_blocked()
    }

    fn finish_on_eof(self, received_any_frame: bool) -> anyhow::Result<Vec<InferenceEvent>> {
        if !received_any_frame || !self.saw_finish_reason() {
            anyhow::bail!("Vertex AI stream closed before finishReason");
        }
        Ok(self.finish())
    }

    fn trailing_parse_error_context(&self) -> &'static str {
        "Vertex AI stream closed before finishReason"
    }

    fn frame_cap_error(&self, max_bytes: usize) -> anyhow::Error {
        anyhow::anyhow!("Vertex AI SSE frame exceeded {max_bytes} bytes without a frame delimiter")
    }
}

#[cfg(test)]
#[path = "sse_stream_tests.rs"]
mod stream_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::inference::{TokenUsage, ToolCallCompleted};

    fn frame(chunk: Value) -> String {
        format!("data: {chunk}")
    }

    #[test]
    fn accumulates_chunks_into_events_and_reconstructed_response() {
        let mut state = VertexStreamState::default();

        let first = state
            .push_frame(&frame(json!({
                "responseId": "resp_1",
                "modelVersion": "gemini-3.5-flash",
                "candidates": [{ "content": { "role": "model", "parts": [
                    { "text": "thinking hard", "thought": true },
                    { "text": "Hel" }
                ] } }]
            })))
            .unwrap();
        let second = state
            .push_frame(&frame(json!({
                "candidates": [{ "content": { "parts": [{ "text": "lo" }] } }]
            })))
            .unwrap();
        let third = state
            .push_frame(&frame(json!({
                "candidates": [{
                    "content": { "parts": [
                        { "functionCall": { "id": "call_1", "name": "shell", "args": { "cmd": "ls" } },
                          "thoughtSignature": "sig" }
                    ] },
                    "finishReason": "STOP"
                }],
                "usageMetadata": {
                    "promptTokenCount": 10,
                    "candidatesTokenCount": 5,
                    "thoughtsTokenCount": 7,
                    "totalTokenCount": 22,
                    "cachedContentTokenCount": 4
                }
            })))
            .unwrap();

        assert_eq!(
            first,
            vec![
                InferenceEvent::ReasoningDelta(ReasoningDelta {
                    text: "thinking hard".to_string(),
                }),
                InferenceEvent::MessageDelta(MessageDelta {
                    text: "Hel".to_string(),
                    phase: None,
                }),
            ]
        );
        assert_eq!(
            second,
            vec![InferenceEvent::MessageDelta(MessageDelta {
                text: "lo".to_string(),
                phase: None,
            })]
        );
        assert_eq!(
            third,
            vec![InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "call_1".to_string(),
                name: "shell".to_string(),
                arguments: r#"{"cmd":"ls"}"#.to_string(),
            })]
        );
        assert!(state.saw_finish_reason());

        let terminal = state.finish();
        assert_eq!(
            terminal[0],
            InferenceEvent::Usage(
                TokenUsage::new(10, 12, 22)
                    .with_cached_prompt_tokens(4)
                    .with_reasoning_tokens(7)
            )
        );
        let InferenceEvent::ProviderMetadata(metadata) = &terminal[1] else {
            panic!("expected ProviderMetadata, got {:?}", terminal[1]);
        };
        assert_eq!(metadata["responseId"], "resp_1");
        assert_eq!(metadata["candidates"][0]["finishReason"], "STOP");
        let parts = metadata["candidates"][0]["content"]["parts"]
            .as_array()
            .unwrap();
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[3]["thoughtSignature"], "sig");
        // STOP + emitted function call canonicalizes to tool_use.
        assert_eq!(
            terminal[2],
            InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("tool_use".to_string()),
                provider_response_id: Some("resp_1".to_string()),
            })
        );
    }

    #[test]
    fn error_payload_becomes_terminal_failed_event() {
        let mut state = VertexStreamState::default();

        let events = state
            .push_frame(&frame(json!({
                "error": { "code": 429, "status": "RESOURCE_EXHAUSTED", "message": "Quota exceeded" }
            })))
            .unwrap();

        assert_eq!(
            events,
            vec![InferenceEvent::Failed(InferenceFailure {
                message: "Vertex AI stream error (RESOURCE_EXHAUSTED): Quota exceeded".to_string(),
            })]
        );
        assert!(state.is_terminal());
    }

    #[test]
    fn prompt_feedback_block_becomes_terminal_failed_event() {
        let mut state = VertexStreamState::default();

        let events = state
            .push_frame(&frame(
                json!({ "promptFeedback": { "blockReason": "SAFETY" } }),
            ))
            .unwrap();

        assert_eq!(
            events,
            vec![InferenceEvent::Failed(InferenceFailure {
                message: "Vertex AI blocked the prompt (SAFETY)".to_string(),
            })]
        );
        assert!(state.was_blocked());
        assert!(state.is_terminal());
        assert!(!state.is_early_failure_retryable());
        assert!(!state.saw_finish_reason());
    }

    #[test]
    fn unparseable_data_frame_is_an_error() {
        let mut state = VertexStreamState::default();
        assert!(state.push_frame("data: {truncated").is_err());
    }

    #[test]
    fn comment_and_event_only_frames_emit_nothing() {
        let mut state = VertexStreamState::default();
        assert_eq!(state.push_frame(": keep-alive").unwrap(), Vec::new());
        assert_eq!(state.push_frame("event: ping").unwrap(), Vec::new());
    }

    #[test]
    fn finish_without_finish_reason_reports_no_stop_reason() {
        let mut state = VertexStreamState::default();
        state
            .push_frame(&frame(json!({
                "candidates": [{ "content": { "parts": [{ "text": "partial" }] } }]
            })))
            .unwrap();

        assert!(!state.saw_finish_reason());
    }
}
