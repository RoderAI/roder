//! Decoders for Cursor `agent.v1` server messages and native tool calls.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::wire::{
    ProtoField, ProtoValue, bytes_field, decode_fields_safe, scalar_string, scalar_u64, submessage,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedAgentMessage {
    pub text: String,
    pub thinking: String,
    pub usage_fields: BTreeMap<u32, u64>,
    pub tool_calls: Vec<CursorToolCall>,
    pub turn_ended: bool,
    pub strings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

// Cursor `agent.v1.ClientSideToolV2` `tool` oneof field numbers. Sourced from
// the Cursor app bundle's compiled protobuf schema
// (`agent-cli-worker` / `agent.v1`), not guessed. Each tool message is
// `{ 1: args, 2: result }`; the inner `*Args` field numbers are encoded in the
// mapping functions below.
pub(super) const TOOL_SHELL: u32 = 1;
pub(super) const TOOL_GLOB: u32 = 4;
pub(super) const TOOL_GREP: u32 = 5;
pub(super) const TOOL_READ: u32 = 8;
pub(super) const TOOL_EDIT: u32 = 12;

pub fn decode_agent_server_message(payload: &[u8]) -> DecodedAgentMessage {
    let mut result = DecodedAgentMessage {
        text: String::new(),
        thinking: String::new(),
        usage_fields: BTreeMap::new(),
        tool_calls: Vec::new(),
        turn_ended: false,
        strings: collect_utf8_strings(payload, 0),
    };
    for field in decode_fields_safe(payload) {
        let ProtoValue::Bytes(bytes) = field.value else {
            continue;
        };
        if field.no == 1 {
            merge_interaction_update(&mut result, &bytes);
        } else if field.no == 2 {
            merge_legacy_update(&mut result, &bytes);
        }
    }
    result
}

fn merge_interaction_update(result: &mut DecodedAgentMessage, bytes: &[u8]) {
    for field in decode_fields_safe(bytes) {
        let ProtoValue::Bytes(value) = field.value else {
            continue;
        };
        if field.no == 1 {
            result.text.push_str(&decode_text_field(&value));
        } else if field.no == 2 {
            if let Some(call) = decode_cursor_tool_call(&value) {
                result.tool_calls.push(call);
            }
        } else if field.no == 4 {
            result.thinking.push_str(&decode_text_field(&value));
        } else if field.no == 14 {
            result.usage_fields.extend(decode_usage(&value));
            result.turn_ended = true;
        }
    }
}

fn decode_cursor_tool_call(bytes: &[u8]) -> Option<CursorToolCall> {
    let fields = decode_fields_safe(bytes);
    // Cursor tool-call ids are Anthropic-style `toolu_...` on the live
    // AgentService path (older traces used `tool_...`). Accept both.
    let id = fields
        .iter()
        .find_map(|field| bytes_field_as_string(field, 1))
        .filter(|value| value.starts_with("tool"))?;
    let payload = fields
        .iter()
        .find_map(|field| bytes_field(field, 2))
        .cloned()
        .unwrap_or_default();

    if let Some((name, arguments)) = map_cursor_native_tool(&payload) {
        return Some(CursorToolCall {
            id,
            name: name.to_string(),
            arguments: arguments.to_string(),
        });
    }

    let strings = collect_utf8_strings(&payload, 0)
        .into_iter()
        .take(8)
        .collect::<Vec<_>>();
    Some(CursorToolCall {
        id,
        name: "cursor_unsupported_tool".to_string(),
        arguments: json!({
            "reason": "unsupported_cursor_native_tool",
            "strings": strings,
        })
        .to_string(),
    })
}

/// Map a decoded Cursor `ClientSideToolV2` payload to a canonical Roder tool
/// call (name + arguments JSON). Returns `None` when the Cursor-native tool has
/// no Roder equivalent yet, so the caller can surface `cursor_unsupported_tool`.
fn map_cursor_native_tool(payload: &[u8]) -> Option<(&'static str, Value)> {
    // read -> read_file { path, offset?, limit? }
    if let Some(args) = tool_args(payload, TOOL_READ) {
        let path = scalar_string(&args, 1).or_else(|| path_candidate_from_strings(payload))?;
        let mut obj = serde_json::Map::new();
        obj.insert("path".to_string(), json!(path));
        if let Some(offset) = scalar_u64(&args, 2) {
            obj.insert("offset".to_string(), json!(offset));
        }
        if let Some(limit) = scalar_u64(&args, 3) {
            obj.insert("limit".to_string(), json!(limit));
        }
        return Some(("read_file", Value::Object(obj)));
    }

    // edit -> write_file { path, content }. Cursor's edit streams the full new
    // file content in `stream_content` (EditArgs field 6), which matches
    // Roder's full-file write semantics rather than the old/new replace `edit`.
    if let Some(args) = tool_args(payload, TOOL_EDIT) {
        let path = scalar_string(&args, 1)?;
        let content = scalar_string(&args, 6).unwrap_or_default();
        return Some(("write_file", json!({ "path": path, "content": content })));
    }

    // shell -> shell { command, workdir? }
    if let Some(args) = tool_args(payload, TOOL_SHELL) {
        let command = scalar_string(&args, 1)?;
        let mut obj = serde_json::Map::new();
        obj.insert("command".to_string(), json!(command));
        if let Some(workdir) = scalar_string(&args, 2).filter(|value| !value.is_empty()) {
            obj.insert("workdir".to_string(), json!(workdir));
        }
        return Some(("shell", Value::Object(obj)));
    }

    // grep -> grep { query, path? }
    if let Some(args) = tool_args(payload, TOOL_GREP) {
        let query = scalar_string(&args, 1)?;
        let mut obj = serde_json::Map::new();
        obj.insert("query".to_string(), json!(query));
        if let Some(path) = scalar_string(&args, 2).filter(|value| !value.is_empty()) {
            obj.insert("path".to_string(), json!(path));
        }
        return Some(("grep", Value::Object(obj)));
    }

    // glob -> glob { pattern } (Cursor GlobToolArgs.glob_pattern is field 2)
    if let Some(args) = tool_args(payload, TOOL_GLOB) {
        let pattern = scalar_string(&args, 2)?;
        return Some(("glob", json!({ "pattern": pattern })));
    }

    // Legacy resilience: heuristic read-path detection if the structured args
    // were not present in the expected shape.
    if let Some(path) =
        nested_string(payload, &[TOOL_READ, 1, 1]).or_else(|| path_candidate_from_strings(payload))
    {
        return Some(("read_file", json!({ "path": path })));
    }

    None
}

/// Extract a tool's `args` sub-message: `payload.<tool_no>.1` where
/// `<tool_no>` is the `*ToolCall` message and field `1` is its `*Args`.
fn tool_args(payload: &[u8], tool_no: u32) -> Option<Vec<u8>> {
    submessage(&submessage(payload, tool_no)?, 1)
}

fn bytes_field_as_string(field: &ProtoField, no: u32) -> Option<String> {
    bytes_field(field, no).and_then(|value| {
        let text = String::from_utf8_lossy(value).to_string();
        looks_like_text(&text).then_some(text)
    })
}

fn nested_string(bytes: &[u8], path: &[u32]) -> Option<String> {
    let (first, rest) = path.split_first()?;
    for field in decode_fields_safe(bytes) {
        let Some(value) = bytes_field(&field, *first) else {
            continue;
        };
        if rest.is_empty() {
            let text = String::from_utf8_lossy(value).to_string();
            if looks_like_text(&text) {
                return Some(text);
            }
        } else if let Some(text) = nested_string(value, rest) {
            return Some(text);
        }
    }
    None
}

fn path_candidate_from_strings(bytes: &[u8]) -> Option<String> {
    collect_utf8_strings(bytes, 0)
        .into_iter()
        .flat_map(|value| {
            value
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .find(|value| {
            (value.starts_with('/') || value.starts_with("./") || value.starts_with("../"))
                && !value.starts_with("tool_")
        })
}

fn merge_legacy_update(result: &mut DecodedAgentMessage, bytes: &[u8]) {
    for field in decode_fields_safe(bytes) {
        if let ProtoValue::Bytes(value) = field.value {
            if field.no == 1 {
                result.text.push_str(&String::from_utf8_lossy(&value));
            } else if field.no == 25 {
                result.thinking.push_str(&decode_text_field(&value));
            }
        }
    }
}

fn decode_text_field(bytes: &[u8]) -> String {
    decode_fields_safe(bytes)
        .into_iter()
        .filter_map(|field| match field.value {
            ProtoValue::Bytes(value) if field.no == 1 => {
                Some(String::from_utf8_lossy(&value).to_string())
            }
            _ => None,
        })
        .collect()
}

fn decode_usage(bytes: &[u8]) -> BTreeMap<u32, u64> {
    decode_fields_safe(bytes)
        .into_iter()
        .filter_map(|field| match field.value {
            ProtoValue::Varint(value) => Some((field.no, value)),
            _ => None,
        })
        .collect()
}

pub(super) fn collect_utf8_strings(bytes: &[u8], depth: u8) -> Vec<String> {
    if depth > 5 {
        return Vec::new();
    }
    let mut values = Vec::new();
    for field in decode_fields_safe(bytes) {
        let ProtoValue::Bytes(value) = field.value else {
            continue;
        };
        if value.is_empty() {
            continue;
        }
        let text = String::from_utf8_lossy(&value).to_string();
        if looks_like_text(&text) {
            values.push(text);
        }
        values.extend(collect_utf8_strings(&value, depth + 1));
    }
    values
}

fn looks_like_text(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }
    let printable = trimmed
        .chars()
        .filter(|c| c.is_ascii_graphic() || c.is_ascii_whitespace())
        .count();
    printable * 10 >= trimmed.chars().count() * 9
}
