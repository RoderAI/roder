// Cursor `agent.v1` hand-rolled protobuf encoders/decoders.
//
// The wire schema (message shapes + field numbers) is documented in
// `../proto/agent_v1.proto`, transcribed from the Cursor app bundle's
// protobuf-es output. That `.proto` is reference/codegen material only — this
// module encodes by hand. Keep the two in sync: every field number used here
// should have a matching definition in `agent_v1.proto`.

use std::collections::BTreeMap;

use roder_api::inference::ReasoningConfig;
use serde_json::Value;

use crate::models::cursor_run_model_params;
#[path = "proto_decode.rs"]
mod decode;
pub use decode::decode_agent_server_message;
#[cfg(test)]
use decode::{
    CursorToolCall, TOOL_EDIT, TOOL_GLOB, TOOL_GREP, TOOL_READ, TOOL_SHELL, collect_utf8_strings,
};
#[path = "proto_exec.rs"]
mod exec;
pub(crate) use exec::*;
#[path = "proto_exec_mcp.rs"]
mod exec_mcp;
pub(crate) use exec_mcp::*;
#[path = "proto_exec_results.rs"]
mod exec_results;
pub(crate) use exec_results::*;
#[path = "proto_model.rs"]
mod model;
use model::encode_requested_model;
#[path = "proto_values.rs"]
mod values;
use values::decode_protobuf_value;
#[path = "proto_wire.rs"]
mod wire;
#[cfg(test)]
use wire::bytes_field;
use wire::{ProtoValue, decode_fields_safe};
pub(crate) use wire::{
    proto_field_bytes, proto_field_double, proto_field_string, proto_field_varint, proto_message,
    scalar_string, scalar_u64, submessage,
};

const CONNECT_COMPRESSED_FLAG: u8 = 1;
const CONNECT_END_STREAM_FLAG: u8 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectFrame {
    Payload(Vec<u8>),
    EndStream(Option<String>),
}

/// Encode the canonical Cursor run request with native checkpoint/blob state.
// reason: flat protobuf encoder mirroring the wire message fields
#[allow(clippy::too_many_arguments)]
pub fn encode_agent_client_message(
    prompt: &str,
    model_id: &str,
    conversation_id: &str,
    message_id: &str,
    images: &[CursorImage],
    tools: &[CursorMcpTool],
    reasoning: Option<&ReasoningConfig>,
    state: Option<&crate::state::CursorConversationState>,
) -> Vec<u8> {
    proto_message(vec![proto_field_bytes(
        1,
        encode_agent_run_request(
            prompt,
            model_id,
            conversation_id,
            message_id,
            images,
            tools,
            reasoning,
            state,
        ),
    )])
}

// reason: flat protobuf encoder mirroring the wire message fields
#[allow(clippy::too_many_arguments)]
fn encode_agent_run_request(
    prompt: &str,
    model_id: &str,
    conversation_id: &str,
    message_id: &str,
    images: &[CursorImage],
    tools: &[CursorMcpTool],
    reasoning: Option<&ReasoningConfig>,
    state: Option<&crate::state::CursorConversationState>,
) -> Vec<u8> {
    // Whether any inline image bytes are present in this turn (current message
    // or replayed history). Cursor only honours inline `SelectedImage.data` /
    // `ConversationHistoryImageContent` when the client advertises support via
    // `AgentRunRequest.client_supports_inline_images` (field 19).
    let has_inline_images = !images.is_empty();
    let mut fields = vec![
        proto_field_bytes(
            1,
            state
                .map(|state| state.checkpoint.clone())
                .unwrap_or_default(),
        ),
        proto_field_bytes(2, encode_conversation_action(prompt, message_id, images)),
        // agent.v1.AgentRunRequest.mcp_tools (field 4) = agent.v1.McpTools.
        // Advertises Roder's tools to the Cursor model. Empty when Roder sends
        // no tools, which matches the prior empty-message encoding.
        proto_field_bytes(4, encode_mcp_tools(tools)),
        proto_field_string(5, conversation_id),
        proto_field_bytes(9, encode_requested_model(model_id, reasoning)),
        proto_field_varint(12, 0),
        proto_field_string(16, conversation_id),
    ];
    if let Some(state) = state {
        fields.extend(state.pre_fetched_blobs());
    }
    if has_inline_images {
        // agent.v1.AgentRunRequest.client_supports_inline_images (field 19).
        fields.push(proto_field_varint(19, 1));
    }
    proto_message(fields)
}

/// `agent.v1.AgentMode` enum value enabling Cursor's full agentic tool loop.
/// (UNSPECIFIED=0, AGENT=1, ASK=2, PLAN=3, ...). Sourced from the Cursor app
/// bundle's `agent.v1` protobuf schema.
const AGENT_MODE_AGENT: u64 = 1;

/// A Roder tool advertised to the Cursor model via `AgentRunRequest.mcp_tools`.
///
/// Field numbers below are from the Cursor app bundle's `agent.v1` schema
/// (`cursor-agent-worker/dist/main.js`):
/// - `agent.v1.McpTools { mcp_tools 1: repeated McpToolDefinition }`
/// - `agent.v1.McpToolDefinition { name 1, description 2, input_schema 3 }`
///   where `input_schema` is a `google.protobuf.Value` (JSON Schema as a Value).
#[derive(Debug, Clone, PartialEq)]
pub struct CursorMcpTool {
    pub name: String,
    pub description: String,
    /// JSON Schema for the tool input (Roder `ToolSpec.parameters`).
    pub input_schema: serde_json::Value,
}

/// Encode `agent.v1.McpTools { mcp_tools 1: repeated McpToolDefinition }`.
/// Returns an empty message when there are no tools (advertises nothing),
/// matching the historical empty-bytes encoding of `AgentRunRequest` field 4.
pub(crate) fn encode_mcp_tools(tools: &[CursorMcpTool]) -> Vec<u8> {
    proto_message(
        tools
            .iter()
            .map(|tool| proto_field_bytes(1, encode_mcp_tool_definition(tool)))
            .collect(),
    )
}

/// Encode `agent.v1.McpToolDefinition { name 1, description 2, input_schema 3 }`.
fn encode_mcp_tool_definition(tool: &CursorMcpTool) -> Vec<u8> {
    proto_message(vec![
        proto_field_string(1, &tool.name),
        proto_field_string(2, &tool.description),
        // input_schema is a google.protobuf.Value (the JSON Schema object).
        proto_field_bytes(3, encode_protobuf_value(&tool.input_schema)),
        proto_field_string(4, "roder"),
        proto_field_string(5, &tool.name),
    ])
}

/// Encode a `serde_json::Value` as a `google.protobuf.Value` message body.
///
/// `google.protobuf.Value` is a oneof:
///   null_value 1 (enum, 0) · number_value 2 (double) · string_value 3 ·
///   bool_value 4 · struct_value 5 (Struct) · list_value 6 (ListValue).
fn encode_protobuf_value(value: &serde_json::Value) -> Vec<u8> {
    match value {
        serde_json::Value::Null => proto_field_varint(1, 0),
        serde_json::Value::Bool(b) => proto_field_varint(4, u64::from(*b)),
        serde_json::Value::Number(n) => proto_field_double(2, n.as_f64().unwrap_or(0.0)),
        serde_json::Value::String(s) => proto_field_string(3, s),
        serde_json::Value::Object(_) => proto_field_bytes(5, encode_protobuf_struct(value)),
        serde_json::Value::Array(items) => {
            // google.protobuf.ListValue { values 1: repeated Value }.
            let list = proto_message(
                items
                    .iter()
                    .map(|item| proto_field_bytes(1, encode_protobuf_value(item)))
                    .collect(),
            );
            proto_field_bytes(6, list)
        }
    }
}

/// Encode a JSON object as a `google.protobuf.Struct { fields 1: map<string,Value> }`.
/// A proto3 map entry is a sub-message `{ key 1: string, value 2: Value }`.
fn encode_protobuf_struct(value: &serde_json::Value) -> Vec<u8> {
    let serde_json::Value::Object(map) = value else {
        return Vec::new();
    };
    proto_message(
        map.iter()
            .map(|(key, val)| {
                proto_field_bytes(
                    1,
                    proto_message(vec![
                        proto_field_string(1, key),
                        proto_field_bytes(2, encode_protobuf_value(val)),
                    ]),
                )
            })
            .collect(),
    )
}

/// A decoded inline image ready for the Cursor `agent.v1` wire format.
///
/// `data` is the raw (base64-decoded) image bytes and `mime_type` is the
/// source MIME type (e.g. `image/png`). Field numbers for the surrounding
/// messages are sourced from the Cursor app bundle's `agent.v1` protobuf
/// schema (`cursor-agent-worker/dist/main.js`):
/// - `agent.v1.SelectedImage { data 8: bytes, mime_type 7: string }`
/// - `agent.v1.ConversationHistoryImageContent { data 1: string, mime_type 2: string }`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorImage {
    pub mime_type: String,
    pub data: Vec<u8>,
}

/// A prior Roder transcript item used to import context into a fresh Cursor turn.
#[derive(Debug, Clone)]
pub enum CursorHistoryMessage {
    User {
        text: String,
        images: Vec<CursorImage>,
    },
    AssistantText(String),
    AssistantToolCall {
        id: String,
        name: String,
        args_json: String,
    },
    ToolResult {
        id: String,
        name: String,
        content: String,
        is_error: bool,
    },
}

fn encode_conversation_action(prompt: &str, message_id: &str, images: &[CursorImage]) -> Vec<u8> {
    // agent.v1.UserMessage { text 1, message_id 2, selected_context 3, mode 4 }
    let user_message = proto_message(vec![
        proto_field_string(1, prompt),
        proto_field_string(2, message_id),
        // agent.v1.UserMessage.selected_context (field 3) = agent.v1.SelectedContext.
        // Attached images ride here as `selected_images`; with no images this is a
        // zero-length message, matching the prior empty-bytes encoding.
        proto_field_bytes(3, encode_selected_context(images)),
        // agent.v1.UserMessage.mode (field 4) = agent.v1.AgentMode enum.
        // AGENT_MODE_AGENT = 1 enables Cursor's agentic tool loop (file edits,
        // shell, search). The previous value 2 = AGENT_MODE_ASK ran the model
        // read-only, so it refused edits ("Ask mode").
        proto_field_varint(4, AGENT_MODE_AGENT),
    ]);
    // agent.v1.UserMessageAction { user_message 1 }
    let user_message_action = vec![proto_field_bytes(1, user_message)];
    // agent.v1.ConversationAction { user_message_action 1 }
    proto_message(vec![proto_field_bytes(
        1,
        proto_message(user_message_action),
    )])
}

impl CursorImage {
    /// Parse a `data:<mime>;base64,<payload>` URL into raw bytes + MIME type.
    /// Returns `None` for non-base64 data URLs or malformed payloads (e.g. a
    /// remote `https://` image URL Cursor's inline path cannot carry).
    pub fn from_data_url(image_url: &str) -> Option<Self> {
        use base64::Engine as _;
        let rest = image_url.strip_prefix("data:")?;
        let (meta, payload) = rest.split_once(',')?;
        let meta = meta.strip_suffix(";base64")?;
        let mime_type = if meta.is_empty() {
            "application/octet-stream".to_string()
        } else {
            meta.to_string()
        };
        let data = base64::engine::general_purpose::STANDARD
            .decode(payload.trim())
            .ok()?;
        Some(Self { mime_type, data })
    }
}

/// Encode `agent.v1.SelectedContext { selected_images 1: repeated SelectedImage }`.
/// Returns an empty message when there are no images so the field stays present
/// but carries no payload.
pub(crate) fn encode_selected_context(images: &[CursorImage]) -> Vec<u8> {
    if images.is_empty() {
        return Vec::new();
    }
    let fields = images
        .iter()
        .map(|image| proto_field_bytes(1, encode_selected_image(image)))
        .collect();
    proto_message(fields)
}

/// Encode `agent.v1.SelectedImage { data 8: bytes, mime_type 7: string }`.
/// `data` (field 8) is the inline-bytes arm of the `data_or_blob_id` oneof.
fn encode_selected_image(image: &CursorImage) -> Vec<u8> {
    proto_message(vec![
        proto_field_string(7, &image.mime_type),
        proto_field_bytes(8, image.data.clone()),
    ])
}

pub fn encode_connect_frame(payload: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(5 + payload.len());
    frame.push(0);
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    frame.extend_from_slice(payload);
    frame
}

pub fn encode_cli_stream_control_frames() -> Vec<Vec<u8>> {
    [
        "2a020a00",
        "1a021a00",
        "1a0408011a00",
        "1a0408021a00",
        "1a0408031a00",
        "1a0408051a00",
        "1a0408041a00",
        "1a0408061a00",
        "1a0408071a00",
    ]
    .into_iter()
    .map(hex_to_bytes)
    .map(|payload| encode_connect_frame(&payload))
    .collect()
}

pub fn take_connect_frame(buffer: &mut Vec<u8>) -> anyhow::Result<Option<ConnectFrame>> {
    if buffer.len() < 5 {
        return Ok(None);
    }
    let flags = buffer[0];
    let len = u32::from_be_bytes([buffer[1], buffer[2], buffer[3], buffer[4]]) as usize;
    if buffer.len() < 5 + len {
        return Ok(None);
    }
    let payload = buffer[5..5 + len].to_vec();
    buffer.drain(..5 + len);
    if flags & CONNECT_COMPRESSED_FLAG == CONNECT_COMPRESSED_FLAG {
        anyhow::bail!("Cursor returned compressed Connect payload; compression is not enabled");
    }
    if flags & CONNECT_END_STREAM_FLAG == CONNECT_END_STREAM_FLAG {
        return Ok(Some(ConnectFrame::EndStream(parse_end_stream(&payload))));
    }
    Ok(Some(ConnectFrame::Payload(payload)))
}

pub fn is_context_frame(frame: &[u8]) -> bool {
    if frame.len() < 5 || frame[0] != 0 {
        return false;
    }
    let len = u32::from_be_bytes([frame[1], frame[2], frame[3], frame[4]]) as usize;
    if frame.len() < 5 + len {
        return false;
    }
    decode_fields_safe(&frame[5..5 + len])
        .into_iter()
        .any(|field| field.no == 2 && matches!(field.value, ProtoValue::Bytes(_)))
}

fn parse_end_stream(payload: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(payload).trim().to_string();
    (!text.is_empty() && text != "{}").then_some(text)
}

fn hex_to_bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(text, 16).unwrap()
        })
        .collect()
}

#[cfg(test)]
#[path = "proto_exec_tests.rs"]
mod proto_exec_tests;

#[cfg(test)]
#[path = "proto_tests.rs"]
mod tests;
