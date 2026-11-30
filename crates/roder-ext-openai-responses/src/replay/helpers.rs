//! Indexing and normalization helpers for Responses transcript replay.

use std::collections::{HashMap, HashSet};

use roder_api::transcript::{AssistantMessage, ToolResultRecord, TranscriptItem};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::dialect::ResponsesDialect;
use crate::response_extract::FINAL_ANSWER_PHASE;

pub(crate) fn bounded_response_item_id(id: &str) -> String {
    if id.len() <= 64 {
        return id.to_string();
    }
    let prefix = id
        .split_once('_')
        .map(|(prefix, _)| prefix)
        .filter(|prefix| {
            !prefix.is_empty()
                && prefix.len() <= 8
                && prefix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
        .unwrap_or("item");
    // Hash the whole ID rather than truncating: foreign IDs can share a long
    // prefix. Determinism also preserves WebSocket history-prefix matching.
    let digest = Sha256::digest(id.as_bytes())
        .iter()
        .take(24)
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("{prefix}_{digest}")
}

/// Extract the image `data:` URL a `view_image` tool result stashed in its
/// display payload, so it can be replayed to the model as `input_image`.
pub(crate) fn tool_output_image_block(result: &ToolResultRecord) -> Option<Value> {
    let image = result
        .display_payload
        .as_ref()?
        .get(roder_api::transcript::VIEW_IMAGE_DISPLAY_KEY)?;
    let url = image.get("image_url")?.as_str()?;
    let mut block = json!({ "type": "input_image", "image_url": url });
    if let Some(detail @ ("auto" | "low" | "high" | "original")) =
        image.get("detail").and_then(Value::as_str)
    {
        block["detail"] = json!(detail);
    }
    Some(block)
}

/// Call ids emitted on the freeform/custom tool channel, recovered from the raw
/// provider output. Their results replay as `custom_tool_call_output`.
pub(crate) fn custom_tool_call_ids(transcript: &[TranscriptItem]) -> HashSet<String> {
    let mut ids = HashSet::new();
    for item in transcript {
        if let TranscriptItem::ProviderMetadata(metadata) = item
            && let Some(output) = metadata.get("output").and_then(Value::as_array)
        {
            for out in output {
                if out.get("type").and_then(Value::as_str) == Some("custom_tool_call")
                    && let Some(call_id) = out.get("call_id").and_then(Value::as_str)
                {
                    ids.insert(call_id.to_string());
                }
            }
        }
    }
    ids
}

pub(crate) fn known_tool_call_ids(transcript: &[TranscriptItem]) -> HashSet<String> {
    let mut ids = HashSet::new();
    for item in transcript {
        match item {
            TranscriptItem::ToolCall(call) => {
                ids.insert(call.id.clone());
            }
            TranscriptItem::ProviderMetadata(metadata) => {
                if let Some(output) = metadata.get("output").and_then(Value::as_array) {
                    ids.extend(output.iter().filter_map(|item| {
                        (item.get("type").and_then(Value::as_str) == Some("function_call"))
                            .then(|| {
                                item.get("call_id")
                                    .and_then(Value::as_str)
                                    .map(str::to_string)
                            })
                            .flatten()
                    }));
                }
            }
            _ => {}
        }
    }
    ids
}

pub(crate) fn completed_tool_call_ids(transcript: &[TranscriptItem]) -> HashSet<String> {
    transcript
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::ToolResult(result) => Some(result.id.clone()),
            _ => None,
        })
        .collect()
}

pub(crate) fn fallback_function_call_item_id(call_id: &str) -> String {
    if call_id.starts_with("fc_") {
        call_id.to_string()
    } else if let Some(suffix) = call_id.strip_prefix("call_") {
        format!("fc_{suffix}")
    } else {
        format!("fc_{call_id}")
    }
}

pub(crate) fn raw_output(transcript: &[TranscriptItem]) -> impl Iterator<Item = &Value> {
    transcript
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::ProviderMetadata(metadata) => {
                metadata.get("output").and_then(Value::as_array)
            }
            _ => None,
        })
        .flatten()
}

pub(super) fn paired_search_ids(transcript: &[TranscriptItem]) -> HashSet<String> {
    let ids = |kind| {
        raw_output(transcript)
            .filter(move |item| item["type"] == kind)
            .filter_map(|item| item.get("call_id").and_then(Value::as_str))
            .map(String::from)
            .collect::<HashSet<_>>()
    };
    let calls = ids("tool_search_call");
    let outputs = ids("tool_search_output");
    calls.intersection(&outputs).cloned().collect()
}

pub(super) fn raw_reasoning_summaries(transcript: &[TranscriptItem]) -> HashMap<String, usize> {
    let mut seen = HashSet::new();
    let mut summaries = HashMap::new();
    for item in raw_output(transcript).filter(|item| item["type"] == "reasoning") {
        let key = item
            .get("id")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| item.to_string());
        if !seen.insert(key) {
            continue;
        }
        let text: String = item
            .get("summary")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|block| block.get("text").and_then(Value::as_str))
            .collect();
        if !text.is_empty() {
            *summaries.entry(text).or_default() += 1;
        }
    }
    summaries
}

pub(super) fn consume_raw_reasoning(summaries: &mut HashMap<String, usize>, text: &str) -> bool {
    if let Some(count) = summaries.get_mut(text)
        && *count > 0
    {
        *count -= 1;
        return true;
    }
    false
}

pub(crate) fn replay_provider_output_item(item: &Value, dialect: &dyn ResponsesDialect) -> Value {
    let mut item = item.clone();
    if dialect.strips_encrypted_content_on_replay()
        && let Some(object) = item.as_object_mut()
    {
        object.remove("encrypted_content");
    }
    item
}

pub(super) fn raw_message_summaries(
    transcript: &[TranscriptItem],
) -> HashMap<(String, String), usize> {
    let mut seen = HashSet::new();
    let mut messages = HashMap::new();
    for item in raw_output(transcript)
        .filter(|item| item["type"] == "message" && item["role"] == "assistant")
    {
        let key = item
            .get("id")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| item.to_string());
        if !seen.insert(key) {
            continue;
        }
        let text: String = item
            .get("content")
            .and_then(Value::as_str)
            .map(String::from)
            .unwrap_or_else(|| {
                item.get("content")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|block| block.get("text").and_then(Value::as_str))
                    .collect()
            });
        let phase = item
            .get("phase")
            .and_then(Value::as_str)
            .unwrap_or(FINAL_ANSWER_PHASE)
            .to_string();
        *messages.entry((phase, text)).or_default() += 1;
    }
    messages
}

pub(super) fn consume_raw_message(
    messages: &mut HashMap<(String, String), usize>,
    message: &AssistantMessage,
) -> bool {
    let key = (
        message
            .phase
            .as_deref()
            .unwrap_or(FINAL_ANSWER_PHASE)
            .to_string(),
        message.text.clone(),
    );
    if let Some(count) = messages.get_mut(&key)
        && *count > 0
    {
        *count -= 1;
        true
    } else {
        false
    }
}
