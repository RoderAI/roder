use std::collections::{BTreeMap, HashMap};

use roder_api::inference::{
    InferenceEvent, InferenceFailure, MessageDelta, ReasoningDelta, TokenUsage, ToolCallCompleted,
    ToolCallDelta, ToolCallStarted,
};
use roder_api::tool_schema::ToolNameMapper;
use serde_json::Value;

use crate::mapping::map_converse_stop_reason;

const MAX_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Decoded AWS EventStream binary frame.
#[derive(Debug, Clone)]
pub struct EventStreamFrame {
    pub headers: HashMap<String, String>,
    pub payload: Vec<u8>,
}

/// Incremental AWS EventStream binary decoder with CRC32 prelude and message verification.
#[derive(Default)]
pub struct EventStreamDecoder {
    buf: Vec<u8>,
}

impl EventStreamDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &[u8]) -> anyhow::Result<Vec<EventStreamFrame>> {
        self.buf.extend_from_slice(chunk);
        let mut frames = Vec::new();
        while self.buf.len() >= 12 {
            let total_len = u32::from_be_bytes(self.buf[0..4].try_into()?) as usize;
            let headers_len = u32::from_be_bytes(self.buf[4..8].try_into()?) as usize;
            let prelude_crc = u32::from_be_bytes(self.buf[8..12].try_into()?);

            if !(16..=MAX_FRAME_BYTES).contains(&total_len) {
                anyhow::bail!("invalid AWS EventStream frame length: {total_len}");
            }
            if crc32fast::hash(&self.buf[0..8]) != prelude_crc {
                anyhow::bail!("AWS EventStream prelude CRC32 mismatch");
            }
            if self.buf.len() < total_len {
                break;
            }
            let frame_bytes: Vec<u8> = self.buf.drain(..total_len).collect();
            let msg_crc = u32::from_be_bytes(frame_bytes[total_len - 4..total_len].try_into()?);
            if crc32fast::hash(&frame_bytes[..total_len - 4]) != msg_crc {
                anyhow::bail!("AWS EventStream message CRC32 mismatch");
            }
            let header_end = 12usize
                .checked_add(headers_len)
                .filter(|end| *end <= total_len - 4)
                .ok_or_else(|| anyhow::anyhow!("AWS EventStream header length out of bounds"))?;
            let headers = parse_event_headers(&frame_bytes[12..header_end])?;
            let payload = frame_bytes[header_end..total_len - 4].to_vec();
            frames.push(EventStreamFrame { headers, payload });
        }
        Ok(frames)
    }

    pub fn has_trailing_bytes(&self) -> bool {
        !self.buf.is_empty()
    }
}

fn parse_event_headers(mut slice: &[u8]) -> anyhow::Result<HashMap<String, String>> {
    let mut headers = HashMap::new();
    while !slice.is_empty() {
        let name_len = slice[0] as usize;
        slice = &slice[1..];
        anyhow::ensure!(slice.len() > name_len, "truncated EventStream header name");
        let name = std::str::from_utf8(&slice[..name_len])?.to_string();
        slice = &slice[name_len..];
        let val_type = slice[0];
        slice = &slice[1..];
        match val_type {
            0 | 1 => {}
            2 => {
                anyhow::ensure!(!slice.is_empty(), "truncated i8 header");
                slice = &slice[1..];
            }
            3 => {
                anyhow::ensure!(slice.len() >= 2, "truncated i16 header");
                slice = &slice[2..];
            }
            4 => {
                anyhow::ensure!(slice.len() >= 4, "truncated i32 header");
                slice = &slice[4..];
            }
            5 | 8 => {
                anyhow::ensure!(slice.len() >= 8, "truncated i64/timestamp header");
                slice = &slice[8..];
            }
            6 | 7 => {
                anyhow::ensure!(slice.len() >= 2, "truncated bytes/string header len");
                let len = u16::from_be_bytes([slice[0], slice[1]]) as usize;
                slice = &slice[2..];
                anyhow::ensure!(slice.len() >= len, "truncated bytes/string header value");
                if val_type == 7 {
                    let s = std::str::from_utf8(&slice[..len])?.to_string();
                    headers.insert(name, s);
                }
                slice = &slice[len..];
            }
            9 => {
                anyhow::ensure!(slice.len() >= 16, "truncated uuid header");
                slice = &slice[16..];
            }
            other => anyhow::bail!("unsupported EventStream header type {other}"),
        }
    }
    Ok(headers)
}

enum ConverseBlock {
    Text,
    Reasoning,
    ToolUse {
        id: String,
        name: String,
        raw_input: String,
    },
}

/// Stateful translator from decoded Bedrock ConverseStream frames to [`InferenceEvent`]s.
pub struct ConverseStreamState {
    mapper: ToolNameMapper,
    blocks: BTreeMap<u64, ConverseBlock>,
    stop_reason: Option<String>,
    usage: Option<TokenUsage>,
    terminated: bool,
    emitted_output: bool,
}

impl Default for ConverseStreamState {
    fn default() -> Self {
        Self::new(ToolNameMapper::new())
    }
}

impl ConverseStreamState {
    pub fn new(mapper: ToolNameMapper) -> Self {
        Self {
            mapper,
            blocks: BTreeMap::new(),
            stop_reason: None,
            usage: None,
            terminated: false,
            emitted_output: false,
        }
    }

    pub fn stop_reason(&self) -> Option<&str> {
        self.stop_reason.as_deref()
    }

    pub fn usage(&self) -> Option<&TokenUsage> {
        self.usage.as_ref()
    }

    pub fn is_terminated(&self) -> bool {
        self.terminated
    }

    pub fn emitted_output(&self) -> bool {
        self.emitted_output
    }

    pub fn apply_frame(&mut self, frame: &EventStreamFrame) -> anyhow::Result<Vec<InferenceEvent>> {
        let msg_type = frame.headers.get(":message-type").map(String::as_str);
        if matches!(msg_type, Some("exception" | "error")) {
            let err_type = frame
                .headers
                .get(":exception-type")
                .or_else(|| frame.headers.get(":error-code"))
                .map(String::as_str)
                .unwrap_or("bedrock_exception");
            let body = String::from_utf8_lossy(&frame.payload);
            let msg = format!("Amazon Bedrock stream exception ({err_type}): {body}");
            if !self.emitted_output && is_retryable_exception(err_type) {
                anyhow::bail!("{msg}");
            }
            self.terminated = true;
            return Ok(vec![InferenceEvent::Failed(InferenceFailure {
                message: msg,
            })]);
        }

        let event_type = frame
            .headers
            .get(":event-type")
            .map(String::as_str)
            .unwrap_or_default();
        let payload: Value = if frame.payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&frame.payload)?
        };

        let mut out = Vec::new();
        match event_type {
            "contentBlockStart" => {
                let idx = payload
                    .get("contentBlockIndex")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if let Some(tu) = payload.pointer("/start/toolUse") {
                    let id = tu
                        .get("toolUseId")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let wire_name = tu
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let canonical = self.mapper.canonical_name(&wire_name).to_string();
                    self.blocks.insert(
                        idx,
                        ConverseBlock::ToolUse {
                            id: id.clone(),
                            name: canonical.clone(),
                            raw_input: String::new(),
                        },
                    );
                    self.emitted_output = true;
                    out.push(InferenceEvent::ToolCallStarted(ToolCallStarted {
                        id,
                        name: canonical,
                    }));
                }
            }
            "contentBlockDelta" => {
                let idx = payload
                    .get("contentBlockIndex")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if let Some(text) = payload.pointer("/delta/text").and_then(Value::as_str) {
                    self.blocks.entry(idx).or_insert(ConverseBlock::Text);
                    if !text.is_empty() {
                        self.emitted_output = true;
                        out.push(InferenceEvent::MessageDelta(MessageDelta {
                            text: text.to_string(),
                            phase: None,
                        }));
                    }
                } else if let Some(r_text) = payload
                    .pointer("/delta/reasoningContent/text")
                    .and_then(Value::as_str)
                {
                    self.blocks.entry(idx).or_insert(ConverseBlock::Reasoning);
                    if !r_text.is_empty() {
                        self.emitted_output = true;
                        out.push(InferenceEvent::ReasoningDelta(ReasoningDelta {
                            text: r_text.to_string(),
                        }));
                    }
                } else if let Some(input_delta) = payload
                    .pointer("/delta/toolUse/input")
                    .and_then(Value::as_str)
                    && let Some(ConverseBlock::ToolUse { id, raw_input, .. }) =
                        self.blocks.get_mut(&idx)
                {
                    raw_input.push_str(input_delta);
                    if !input_delta.is_empty() {
                        self.emitted_output = true;
                        out.push(InferenceEvent::ToolCallDelta(ToolCallDelta {
                            id: id.clone(),
                            arguments_delta: input_delta.to_string(),
                        }));
                    }
                }
            }
            "contentBlockStop" => {
                let idx = payload
                    .get("contentBlockIndex")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if let Some(ConverseBlock::ToolUse {
                    id,
                    name,
                    raw_input,
                }) = self.blocks.remove(&idx)
                {
                    let arguments = if raw_input.trim().is_empty() {
                        "{}".to_string()
                    } else {
                        raw_input
                    };
                    self.emitted_output = true;
                    out.push(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                        id,
                        name,
                        arguments,
                    }));
                }
            }
            "messageStop" => {
                let raw_stop = payload.get("stopReason").and_then(Value::as_str);
                self.stop_reason = map_converse_stop_reason(raw_stop);
            }
            "metadata" => {
                if let Some(u) = payload.get("usage") {
                    let uncached = u.get("inputTokens").and_then(Value::as_u64).unwrap_or(0) as u32;
                    let output = u.get("outputTokens").and_then(Value::as_u64).unwrap_or(0) as u32;
                    let cache_read = u
                        .get("cacheReadInputTokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32;
                    let cache_write = u
                        .get("cacheWriteInputTokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as u32;
                    let total_prompt = uncached
                        .saturating_add(cache_read)
                        .saturating_add(cache_write);
                    let usage =
                        TokenUsage::new(total_prompt, output, total_prompt.saturating_add(output))
                            .with_cached_prompt_tokens(cache_read)
                            .with_cache_creation_prompt_tokens(cache_write);
                    self.usage = Some(usage.clone());
                    out.push(InferenceEvent::Usage(usage));
                }
            }
            _ => {}
        }

        Ok(out)
    }

    pub fn flush_remaining(&mut self) -> Vec<InferenceEvent> {
        let mut out = Vec::new();
        for (_, block) in std::mem::take(&mut self.blocks) {
            if let ConverseBlock::ToolUse {
                id,
                name,
                raw_input,
            } = block
            {
                let arguments = if raw_input.trim().is_empty() {
                    "{}".to_string()
                } else {
                    raw_input
                };
                self.emitted_output = true;
                out.push(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id,
                    name,
                    arguments,
                }));
            }
        }
        out
    }
}

fn is_retryable_exception(err_type: &str) -> bool {
    matches!(
        err_type,
        "throttlingException"
            | "serviceUnavailableException"
            | "internalServerException"
            | "modelStreamErrorException"
            | "modelTimeoutException"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_frame(event_type: &str, payload: &Value, msg_type: &str) -> Vec<u8> {
        let mut headers = Vec::new();
        for (name, val) in [
            (":message-type", msg_type),
            (
                if msg_type == "exception" {
                    ":exception-type"
                } else {
                    ":event-type"
                },
                event_type,
            ),
            (":content-type", "application/json"),
        ] {
            headers.push(name.len() as u8);
            headers.extend_from_slice(name.as_bytes());
            headers.push(7);
            headers.extend_from_slice(&(val.len() as u16).to_be_bytes());
            headers.extend_from_slice(val.as_bytes());
        }
        let body = serde_json::to_vec(payload).unwrap();
        let total = 16 + headers.len() + body.len();
        let mut prelude = Vec::with_capacity(8);
        prelude.extend_from_slice(&(total as u32).to_be_bytes());
        prelude.extend_from_slice(&(headers.len() as u32).to_be_bytes());
        let prelude_crc = crc32fast::hash(&prelude);
        let mut frame = Vec::with_capacity(total);
        frame.extend_from_slice(&prelude);
        frame.extend_from_slice(&prelude_crc.to_be_bytes());
        frame.extend_from_slice(&headers);
        frame.extend_from_slice(&body);
        let msg_crc = crc32fast::hash(&frame);
        frame.extend_from_slice(&msg_crc.to_be_bytes());
        frame
    }

    #[test]
    fn decodes_tool_use_unsanitizes_name_and_counts_cache_tokens() {
        let mut mapper = ToolNameMapper::new();
        mapper.register("discovery.read", "discovery_read");
        let mut decoder = EventStreamDecoder::new();
        let mut state = ConverseStreamState::new(mapper);

        let mut bytes = Vec::new();
        bytes.extend_from_slice(&encode_frame(
            "contentBlockStart",
            &serde_json::json!({
                "contentBlockIndex": 0,
                "start": { "toolUse": { "toolUseId": "tu_1", "name": "discovery_read" } }
            }),
            "event",
        ));
        bytes.extend_from_slice(&encode_frame(
            "contentBlockDelta",
            &serde_json::json!({
                "contentBlockIndex": 0,
                "delta": { "toolUse": { "input": "{\"path\":\"lib.rs\"}" } }
            }),
            "event",
        ));
        bytes.extend_from_slice(&encode_frame(
            "contentBlockStop",
            &serde_json::json!({ "contentBlockIndex": 0 }),
            "event",
        ));
        bytes.extend_from_slice(&encode_frame(
            "messageStop",
            &serde_json::json!({ "stopReason": "end_turn" }),
            "event",
        ));
        bytes.extend_from_slice(&encode_frame(
            "metadata",
            &serde_json::json!({
                "usage": {
                    "inputTokens": 10,
                    "outputTokens": 5,
                    "cacheReadInputTokens": 40,
                    "cacheWriteInputTokens": 10
                }
            }),
            "event",
        ));

        let frames = decoder.push(&bytes).unwrap();
        assert_eq!(frames.len(), 5);
        let mut events = Vec::new();
        for frame in &frames {
            events.extend(state.apply_frame(frame).unwrap());
        }
        assert!(
            events.contains(&InferenceEvent::ToolCallStarted(ToolCallStarted {
                id: "tu_1".into(),
                name: "discovery.read".into(),
            }))
        );
        assert!(
            events.contains(&InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "tu_1".into(),
                name: "discovery.read".into(),
                arguments: r#"{"path":"lib.rs"}"#.into(),
            }))
        );
        assert_eq!(state.stop_reason(), Some("stop"));
        let usage = state.usage().unwrap();
        assert_eq!(usage.prompt_tokens, 60);
        assert_eq!(usage.cached_prompt_tokens, 40);
        assert_eq!(usage.cache_creation_prompt_tokens, 10);
        assert_eq!(usage.completion_tokens, 5);
    }

    #[test]
    fn rejects_corrupted_prelude_crc() {
        let mut bytes = encode_frame("messageStop", &serde_json::json!({}), "event");
        bytes[0] ^= 0xff;
        let mut decoder = EventStreamDecoder::new();
        assert!(decoder.push(&bytes).is_err());
    }
}
