use std::collections::HashMap;

use roder_api::inference::AgentInferenceRequest;
use roder_api::tool_schema::ToolNameMapper;
use roder_api::transcript::{ToolResultRecord, TranscriptItem, UserMessage, tool_result_image};
use serde_json::{Value, json};

/// Synthetic content used when a tool call has no recorded result. The
/// chat-completions API rejects an assistant `tool_calls` message unless every
/// id is answered by a following `role: tool` message; emitting a placeholder
/// keeps the request structurally valid even if a real result was lost.
pub const MISSING_TOOL_RESULT_PLACEHOLDER: &str = "(no tool result was recorded for this call)";

/// Keep text-only requests as strings for endpoints without multimodal support.
pub(crate) fn user_content(message: &UserMessage) -> Value {
    if message.images.is_empty() {
        return json!(message.text);
    }
    let mut parts = Vec::new();
    if !message.text.is_empty() {
        parts.push(json!({ "type": "text", "text": message.text }));
    }
    parts.extend(
        message
            .images
            .iter()
            .map(|image| json!({ "type": "image_url", "image_url": { "url": image.image_url } })),
    );
    Value::Array(parts)
}

/// Chat Completions tool messages cannot contain image parts. Replay validated
/// inline images as a user message after the entire batch of tool responses.
pub(crate) fn tool_image_message(result: &ToolResultRecord) -> Option<Value> {
    let (mime, data) = tool_result_image(result.display_payload.as_ref())?;
    Some(json!({
        "role": "user",
        "content": [
            { "type": "text", "text": format!("Image from tool call {}:", result.id) },
            { "type": "image_url", "image_url": { "url": format!("data:{mime};base64,{data}") } }
        ]
    }))
}

/// Build the chat-completions `messages` array from the canonical transcript.
///
/// Enforces the strict Chat Completions invariant:
/// - Consecutive `ToolCall` items (parallel calls) coalesce into ONE assistant
///   message carrying all `tool_calls`.
/// - Immediately after that assistant message, every one of its tool results is
///   emitted (looked up by id anywhere in the transcript, or a placeholder when
///   missing), followed by any validated tool-result images.
/// - Orphan `ToolResult`s (no matching `ToolCall`) are dropped.
pub fn chat_messages(
    request: &AgentInferenceRequest,
    tool_name_map: &ToolNameMapper,
) -> Vec<Value> {
    let mut messages = Vec::new();
    if let Some(system) = &request.instructions.system {
        messages.push(json!({ "role": "system", "content": system }));
    }
    if let Some(developer) = &request.instructions.developer {
        messages.push(json!({ "role": "system", "content": developer }));
    }
    if let Some(context) = &request.instructions.developer_context {
        messages.push(json!({ "role": "system", "content": context }));
    }

    let mut results_by_id: HashMap<&str, &ToolResultRecord> = HashMap::new();
    for item in &request.transcript {
        if let TranscriptItem::ToolResult(result) = item {
            results_by_id.insert(result.id.as_str(), result);
        }
    }

    let mut pending_tool_calls: Vec<(String, Value)> = Vec::new();
    let mut pending_reasoning: Option<String> = None;
    for item in &request.transcript {
        if let TranscriptItem::ToolCall(call) = item {
            pending_tool_calls.push((
                call.id.clone(),
                json!({
                    "id": call.id,
                    "type": "function",
                    "function": {
                        "name": tool_name_map.api_name(&call.name),
                        "arguments": call.arguments,
                    },
                }),
            ));
            continue;
        }
        flush_pending_tool_calls(
            &mut messages,
            &mut pending_tool_calls,
            &results_by_id,
            &mut pending_reasoning,
        );
        match item {
            TranscriptItem::UserMessage(message) => {
                pending_reasoning = None;
                messages.push(json!({ "role": "user", "content": user_content(message) }));
            }
            TranscriptItem::AssistantMessage(message) => {
                if message.text.is_empty() && pending_reasoning.is_none() {
                    continue;
                }
                let mut assistant = json!({
                    "role": "assistant",
                    "content": if message.text.is_empty() {
                        Value::Null
                    } else {
                        Value::String(message.text.clone())
                    },
                });
                if let Some(reasoning) = pending_reasoning.take()
                    && !reasoning.is_empty()
                {
                    assistant["reasoning_content"] = json!(reasoning);
                }
                messages.push(assistant);
            }
            TranscriptItem::ToolResult(_) => {}
            TranscriptItem::ContextCompaction(compaction) => {
                pending_reasoning = None;
                messages.push(json!({ "role": "system", "content": compaction.summary }));
            }
            TranscriptItem::ReasoningSummary(summary) => {
                if summary.text.is_empty() {
                    continue;
                }
                match pending_reasoning.as_mut() {
                    Some(existing) => {
                        if !existing.is_empty() {
                            existing.push_str("\n\n");
                        }
                        existing.push_str(&summary.text);
                    }
                    None => pending_reasoning = Some(summary.text.clone()),
                }
            }
            TranscriptItem::ToolCall(_)
            | TranscriptItem::FileChange(_)
            | TranscriptItem::Error(_)
            | TranscriptItem::ProviderMetadata(_) => {}
        }
    }
    flush_pending_tool_calls(
        &mut messages,
        &mut pending_tool_calls,
        &results_by_id,
        &mut pending_reasoning,
    );
    messages
}

fn flush_pending_tool_calls(
    messages: &mut Vec<Value>,
    pending: &mut Vec<(String, Value)>,
    results_by_id: &HashMap<&str, &ToolResultRecord>,
    pending_reasoning: &mut Option<String>,
) {
    if pending.is_empty() {
        return;
    }
    let tool_calls: Vec<Value> = pending.iter().map(|(_, call)| call.clone()).collect();

    let mut content = Value::Null;
    let mut reasoning_from_assistant = None;
    if let Some(last) = messages.last()
        && last.get("role").and_then(Value::as_str) == Some("assistant")
        && last.get("tool_calls").is_none()
    {
        content = last.get("content").cloned().unwrap_or(Value::Null);
        reasoning_from_assistant = last
            .get("reasoning_content")
            .and_then(Value::as_str)
            .map(str::to_string);
        messages.pop();
    }

    let mut assistant = json!({
        "role": "assistant",
        "content": content,
        "tool_calls": tool_calls,
    });
    let reasoning = pending_reasoning
        .take()
        .or(reasoning_from_assistant)
        .filter(|text| !text.is_empty());
    if let Some(reasoning) = reasoning {
        assistant["reasoning_content"] = json!(reasoning);
    }
    messages.push(assistant);

    let mut image_messages = Vec::new();
    for (id, _) in pending.drain(..) {
        let result = results_by_id.get(id.as_str()).copied();
        if let Some(image) = result.and_then(tool_image_message) {
            image_messages.push(image);
        }
        let content = result
            .map(|r| r.result.as_str())
            .unwrap_or(MISSING_TOOL_RESULT_PLACEHOLDER);
        messages.push(json!({
            "role": "tool",
            "tool_call_id": id,
            "content": content,
        }));
    }
    messages.extend(image_messages);
}

#[cfg(test)]
mod tests {
    use roder_api::inference::{InstructionBundle, ModelSelection};
    use roder_api::tools::ToolChoice;
    use roder_api::transcript::{
        AssistantMessage, InputImage, ReasoningSummary, ToolCallRecord, VIEW_IMAGE_DISPLAY_KEY,
    };

    use super::*;

    fn req(transcript: Vec<TranscriptItem>) -> AgentInferenceRequest {
        AgentInferenceRequest {
            model: ModelSelection::roder("openai-chat-completions", "gpt-4o"),
            instructions: InstructionBundle::default(),
            transcript,
            tools: Vec::new(),
            tool_choice: ToolChoice::Auto,
            reasoning: Default::default(),
            output: Default::default(),
            runtime: Default::default(),
            metadata: json!({}),
        }
    }

    fn call(id: &str, name: &str) -> TranscriptItem {
        TranscriptItem::ToolCall(ToolCallRecord {
            id: id.into(),
            name: name.into(),
            arguments: "{}".into(),
        })
    }

    fn result(id: &str, text: &str, image_url: Option<&str>) -> TranscriptItem {
        TranscriptItem::ToolResult(ToolResultRecord {
            id: id.into(),
            name: None,
            result: text.into(),
            display_payload: image_url
                .map(|url| json!({ VIEW_IMAGE_DISPLAY_KEY: { "image_url": url } })),
            is_error: false,
        })
    }

    #[test]
    fn instructions_emit_system_developer_and_turn_context_in_order() {
        let mut request = req(vec![TranscriptItem::UserMessage(UserMessage::text(
            "hello",
        ))]);
        request.instructions = InstructionBundle {
            system: Some("sys".into()),
            developer: Some("dev".into()),
            developer_context: Some("ctx".into()),
        };
        let messages = chat_messages(&request, &ToolNameMapper::default());
        assert_eq!(messages[0], json!({"role": "system", "content": "sys"}));
        assert_eq!(messages[1], json!({"role": "system", "content": "dev"}));
        assert_eq!(messages[2], json!({"role": "system", "content": "ctx"}));
        assert_eq!(messages[3], json!({"role": "user", "content": "hello"}));
    }

    #[test]
    fn parallel_tool_calls_coalesce_attach_reasoning_and_synthesize_missing_results() {
        let request = req(vec![
            TranscriptItem::UserMessage(UserMessage::text("go")),
            TranscriptItem::ReasoningSummary(ReasoningSummary {
                text: "plan".into(),
            }),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "On it.".into(),
                phase: None,
            }),
            call("c0", "write_file"),
            call("c1", "write_file"),
            result("c1", "wrote b", None),
            result("orphan", "ignored", None),
        ]);
        let messages = chat_messages(&request, &ToolNameMapper::default());
        let roles: Vec<&str> = messages
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["user", "assistant", "tool", "tool"]);
        assert_eq!(messages[1]["content"], "On it.");
        assert_eq!(messages[1]["reasoning_content"], "plan");
        assert_eq!(messages[1]["tool_calls"].as_array().unwrap().len(), 2);
        assert_eq!(messages[2]["tool_call_id"], "c0");
        assert_eq!(messages[2]["content"], MISSING_TOOL_RESULT_PLACEHOLDER);
        assert_eq!(messages[3]["tool_call_id"], "c1");
        assert_eq!(messages[3]["content"], "wrote b");
    }

    #[test]
    fn user_and_tool_images_serialize_and_reject_invalid_urls() {
        let user_msg = TranscriptItem::UserMessage(UserMessage::with_images(
            "Compare",
            vec![
                InputImage {
                    image_url: "https://example.com/a.png".into(),
                },
                InputImage {
                    image_url: "data:image/jpeg;base64,YWJj".into(),
                },
            ],
        ));
        let image_only = TranscriptItem::UserMessage(UserMessage::with_images(
            "",
            vec![InputImage {
                image_url: "https://example.com/b.png".into(),
            }],
        ));
        let mapped = chat_messages(
            &req(vec![
                user_msg,
                image_only,
                call("a", "view_image"),
                call("b", "view_image"),
                result("b", "res b", Some("data:image/jpeg;base64,YWJj")),
                result("a", "res a", Some("data:image/png;base64,YWJj")),
            ]),
            &ToolNameMapper::default(),
        );
        assert_eq!(mapped[0]["content"].as_array().unwrap().len(), 3);
        assert_eq!(mapped[1]["content"].as_array().unwrap().len(), 1);
        let tail_roles: Vec<_> = mapped[2..]
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(tail_roles, ["assistant", "tool", "tool", "user", "user"]);
        assert_eq!(mapped[5]["content"][0]["text"], "Image from tool call a:");
        assert_eq!(
            mapped[6]["content"][1]["image_url"]["url"],
            "data:image/jpeg;base64,YWJj"
        );

        for bad_url in [
            "https://example.com/image.png",
            "data:image/svg+xml;base64,YWJj",
            "data:image/png;base64,invalid!",
            "data:image/png;base64,",
        ] {
            let mapped = chat_messages(
                &req(vec![
                    call("a", "view_image"),
                    result("a", "r", Some(bad_url)),
                ]),
                &ToolNameMapper::default(),
            );
            assert_eq!(mapped.len(), 2, "unexpected image for {bad_url}");
        }
    }
}
