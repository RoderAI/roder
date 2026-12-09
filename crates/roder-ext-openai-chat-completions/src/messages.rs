use std::collections::HashMap;

use roder_api::inference::AgentInferenceRequest;
use roder_api::tool_schema::ToolNameMapper;
use roder_api::transcript::{ToolResultRecord, TranscriptItem, UserMessage, tool_result_image};
use serde_json::{Map, Value, json};

/// Synthetic content used when a tool call has no recorded result. The
/// chat-completions API rejects an assistant `tool_calls` message unless every
/// id is answered by a following `role: tool` message; emitting a placeholder
/// keeps the request structurally valid even if a real result was lost.
pub const MISSING_TOOL_RESULT_PLACEHOLDER: &str = "(no tool result was recorded for this call)";

const REASONING_WIRE_FIELDS: [&str; 3] = ["reasoning_content", "reasoning", "reasoning_text"];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct PendingReasoningMetadata {
    details: Vec<Value>,
    opaque: Option<String>,
    field: Option<String>,
    text: Option<String>,
}

impl PendingReasoningMetadata {
    fn is_empty(&self) -> bool {
        self.details.is_empty() && self.opaque.is_none() && self.text.is_none()
    }

    fn merge_from(&mut self, other: Self) {
        if !other.details.is_empty() {
            self.details.extend(other.details);
        }
        if other.opaque.is_some() {
            self.opaque = other.opaque;
        }
        if other.field.is_some() {
            self.field = other.field;
        }
        if let Some(text) = other.text
            && !text.is_empty()
        {
            self.text = Some(text);
        }
    }
}

fn is_supported_reasoning_field(field: &str) -> bool {
    REASONING_WIRE_FIELDS.contains(&field)
}

fn extract_provider_reasoning_metadata(value: &Value) -> Option<PendingReasoningMetadata> {
    let mut out = PendingReasoningMetadata::default();
    if let Some(details) = value.get("reasoning_details").and_then(Value::as_array)
        && !details.is_empty()
    {
        out.details = details.clone();
    }
    if let Some(opaque) = value
        .get("reasoning_opaque")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        out.opaque = Some(opaque.to_string());
    }
    if let Some(field) = value
        .get("reasoning_field")
        .and_then(Value::as_str)
        .filter(|f| is_supported_reasoning_field(f))
    {
        out.field = Some(field.to_string());
    }
    if let Some(text) = value
        .get("reasoning")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        out.text = Some(text.to_string());
    }
    if let Some(items) = value.get("output").and_then(Value::as_array) {
        for item in items {
            match item.get("type").and_then(Value::as_str) {
                Some("reasoning_details") => {
                    if let Some(details) = item.get("details").and_then(Value::as_array)
                        && !details.is_empty()
                    {
                        out.details.extend(details.iter().cloned());
                    }
                }
                Some("reasoning_opaque") => {
                    if let Some(opaque) = item
                        .get("opaque")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        out.opaque = Some(opaque.to_string());
                    }
                    if out.field.is_none()
                        && let Some(field) = item
                            .get("field")
                            .and_then(Value::as_str)
                            .filter(|f| is_supported_reasoning_field(f))
                    {
                        out.field = Some(field.to_string());
                    }
                }
                Some("thinking") => {
                    if let Some(text) = item
                        .get("thinking")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        out.text = Some(text.to_string());
                    }
                    if out.field.is_none()
                        && let Some(field) = item
                            .get("field")
                            .and_then(Value::as_str)
                            .filter(|f| is_supported_reasoning_field(f))
                    {
                        out.field = Some(field.to_string());
                    }
                }
                _ => {}
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

fn apply_reasoning_to_assistant(
    assistant: &mut Map<String, Value>,
    reasoning_text: Option<&str>,
    metadata: Option<&PendingReasoningMetadata>,
) {
    if let Some(meta) = metadata
        && !meta.details.is_empty()
    {
        for field in REASONING_WIRE_FIELDS {
            assistant.remove(field);
        }
        assistant.insert(
            "reasoning_details".to_string(),
            Value::Array(meta.details.clone()),
        );
        if let Some(opaque) = meta.opaque.as_deref()
            && !opaque.is_empty()
        {
            assistant.insert(
                "reasoning_opaque".to_string(),
                Value::String(opaque.to_string()),
            );
        }
        return;
    }
    let field = metadata
        .and_then(|m| m.field.as_deref())
        .filter(|f| is_supported_reasoning_field(f))
        .unwrap_or("reasoning_content");
    let text = metadata
        .and_then(|m| m.text.as_deref())
        .filter(|s| !s.is_empty())
        .or_else(|| reasoning_text.filter(|s| !s.is_empty()));
    if let Some(opaque) = metadata.and_then(|m| m.opaque.as_deref())
        && !opaque.is_empty()
    {
        assistant.insert(
            "reasoning_opaque".to_string(),
            Value::String(opaque.to_string()),
        );
    }
    if let Some(text) = text {
        for wire_field in REASONING_WIRE_FIELDS {
            assistant.remove(wire_field);
        }
        assistant.insert(field.to_string(), Value::String(text.to_string()));
    }
}

fn extract_existing_reasoning_from_assistant(
    assistant: &Map<String, Value>,
) -> (Option<String>, Option<PendingReasoningMetadata>) {
    let mut meta = PendingReasoningMetadata::default();
    if let Some(details) = assistant.get("reasoning_details").and_then(Value::as_array)
        && !details.is_empty()
    {
        meta.details = details.clone();
    }
    if let Some(opaque) = assistant
        .get("reasoning_opaque")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        meta.opaque = Some(opaque.to_string());
    }
    let mut plain_text = None;
    for field in REASONING_WIRE_FIELDS {
        if let Some(text) = assistant
            .get(field)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if meta.field.is_none() {
                meta.field = Some(field.to_string());
            }
            plain_text = Some(text.to_string());
            break;
        }
    }
    let meta_opt = (!meta.is_empty()).then_some(meta);
    (plain_text, meta_opt)
}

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
    let mut pending_metadata: Option<PendingReasoningMetadata> = None;
    let mut last_assistant_accepts_metadata = false;
    for item in &request.transcript {
        if let TranscriptItem::ToolCall(call) = item {
            last_assistant_accepts_metadata = false;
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
        if let TranscriptItem::ProviderMetadata(value) = item {
            if let Some(meta) = extract_provider_reasoning_metadata(value) {
                if pending_tool_calls.is_empty()
                    && last_assistant_accepts_metadata
                    && let Some(last_obj) = messages
                        .last_mut()
                        .and_then(Value::as_object_mut)
                        .filter(|m| m.get("role").and_then(Value::as_str) == Some("assistant"))
                {
                    apply_reasoning_to_assistant(last_obj, None, Some(&meta));
                    last_assistant_accepts_metadata = false;
                } else {
                    match pending_metadata.as_mut() {
                        Some(existing) => existing.merge_from(meta),
                        None => pending_metadata = Some(meta),
                    }
                }
            }
            continue;
        }
        flush_pending_tool_calls(
            &mut messages,
            &mut pending_tool_calls,
            &results_by_id,
            &mut pending_reasoning,
            &mut pending_metadata,
        );
        match item {
            TranscriptItem::UserMessage(message) => {
                pending_reasoning = None;
                pending_metadata = None;
                last_assistant_accepts_metadata = false;
                messages.push(json!({ "role": "user", "content": user_content(message) }));
            }
            TranscriptItem::AssistantMessage(message) => {
                if message.text.is_empty()
                    && pending_reasoning.is_none()
                    && pending_metadata.is_none()
                {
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
                let reasoning = pending_reasoning.take();
                let meta = pending_metadata.take();
                if let Some(obj) = assistant.as_object_mut() {
                    apply_reasoning_to_assistant(obj, reasoning.as_deref(), meta.as_ref());
                }
                messages.push(assistant);
                last_assistant_accepts_metadata = true;
            }
            TranscriptItem::ToolResult(_) => {
                last_assistant_accepts_metadata = false;
            }
            TranscriptItem::ContextCompaction(compaction) => {
                pending_reasoning = None;
                pending_metadata = None;
                last_assistant_accepts_metadata = false;
                messages.push(json!({ "role": "system", "content": compaction.summary }));
            }
            TranscriptItem::ReasoningSummary(summary) => {
                last_assistant_accepts_metadata = false;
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
        &mut pending_metadata,
    );
    messages
}

fn flush_pending_tool_calls(
    messages: &mut Vec<Value>,
    pending: &mut Vec<(String, Value)>,
    results_by_id: &HashMap<&str, &ToolResultRecord>,
    pending_reasoning: &mut Option<String>,
    pending_metadata: &mut Option<PendingReasoningMetadata>,
) {
    if pending.is_empty() {
        return;
    }
    let tool_calls: Vec<Value> = pending.iter().map(|(_, call)| call.clone()).collect();

    let mut content = Value::Null;
    let mut reasoning_from_assistant = None;
    let mut metadata_from_assistant: Option<PendingReasoningMetadata> = None;
    if let Some(last) = messages.last()
        && last.get("role").and_then(Value::as_str) == Some("assistant")
        && last.get("tool_calls").is_none()
    {
        content = last.get("content").cloned().unwrap_or(Value::Null);
        if let Some(last_obj) = last.as_object() {
            (reasoning_from_assistant, metadata_from_assistant) =
                extract_existing_reasoning_from_assistant(last_obj);
        }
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
    let mut combined_metadata = metadata_from_assistant;
    if let Some(next_meta) = pending_metadata.take() {
        match combined_metadata.as_mut() {
            Some(existing) => existing.merge_from(next_meta),
            None => combined_metadata = Some(next_meta),
        }
    }
    if let Some(obj) = assistant.as_object_mut() {
        apply_reasoning_to_assistant(obj, reasoning.as_deref(), combined_metadata.as_ref());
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

    #[test]
    fn replays_reasoning_details_across_all_transcript_orderings() {
        let details = json!([{ "type": "reasoning.text", "text": "trace", "index": 0 }]);
        let meta = || {
            TranscriptItem::ProviderMetadata(json!({
                "chunks": [],
                "reasoning_details": details,
                "reasoning_field": "reasoning",
                "reasoning": "trace",
            }))
        };

        // 1. Text-only turn: ReasoningSummary -> AssistantMessage -> ProviderMetadata
        let text_turn = chat_messages(
            &req(vec![
                TranscriptItem::ReasoningSummary(ReasoningSummary {
                    text: "trace".into(),
                }),
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "answer".into(),
                    phase: None,
                }),
                meta(),
                TranscriptItem::UserMessage(UserMessage::text("next")),
            ]),
            &ToolNameMapper::default(),
        );
        assert_eq!(text_turn[0]["reasoning_details"], details);
        assert!(text_turn[0].get("reasoning_content").is_none());
        assert!(text_turn[0].get("reasoning").is_none());

        // 2. Standard tool round: AssistantMessage -> ProviderMetadata -> ToolCall
        let tool_round = chat_messages(
            &req(vec![
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "checking".into(),
                    phase: None,
                }),
                meta(),
                call("c1", "bash"),
                result("c1", "ok", None),
            ]),
            &ToolNameMapper::default(),
        );
        assert_eq!(tool_round[0]["content"], "checking");
        assert_eq!(tool_round[0]["reasoning_details"], details);
        assert!(tool_round[0].get("reasoning_content").is_none());

        // 3. External adapter ordering: ProviderMetadata before ToolCall
        let pre_call = chat_messages(
            &req(vec![meta(), call("c1", "bash"), result("c1", "ok", None)]),
            &ToolNameMapper::default(),
        );
        assert_eq!(pre_call[0]["reasoning_details"], details);

        // 4. Eager tools ordering: ToolCall -> ProviderMetadata -> ToolResult
        let eager_tools = chat_messages(
            &req(vec![call("c1", "bash"), meta(), result("c1", "ok", None)]),
            &ToolNameMapper::default(),
        );
        assert_eq!(eager_tools[0]["reasoning_details"], details);
    }

    #[test]
    fn replays_reasoning_opaque_and_custom_field_and_ignores_chunk_only_metadata() {
        let with_opaque = chat_messages(
            &req(vec![
                TranscriptItem::ProviderMetadata(json!({
                    "reasoning_opaque": "op_tok",
                    "reasoning_field": "reasoning",
                    "reasoning": "plan",
                })),
                call("c1", "bash"),
                result("c1", "ok", None),
            ]),
            &ToolNameMapper::default(),
        );
        assert_eq!(with_opaque[0]["reasoning_opaque"], "op_tok");
        assert_eq!(with_opaque[0]["reasoning"], "plan");
        assert!(with_opaque[0].get("reasoning_content").is_none());

        let ignored = chat_messages(
            &req(vec![
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "plain".into(),
                    phase: None,
                }),
                TranscriptItem::ProviderMetadata(json!({ "chunks": [{ "id": "c1" }] })),
            ]),
            &ToolNameMapper::default(),
        );
        assert_eq!(
            ignored[0],
            json!({ "role": "assistant", "content": "plain" })
        );
    }

    #[test]
    fn preserves_reasoning_opaque_with_details_and_avoids_duplicate_plain_fields() {
        let details = json!([{ "type": "reasoning.text", "text": "trace", "index": 0 }]);
        let with_both = chat_messages(
            &req(vec![
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "ok".into(),
                    phase: None,
                }),
                TranscriptItem::ProviderMetadata(json!({
                    "reasoning_details": details,
                    "reasoning_opaque": "op_keep",
                    "reasoning_field": "reasoning",
                    "reasoning": "trace",
                })),
            ]),
            &ToolNameMapper::default(),
        );
        assert_eq!(with_both[0]["reasoning_details"], details);
        assert_eq!(with_both[0]["reasoning_opaque"], "op_keep");
        assert!(with_both[0].get("reasoning").is_none());
        assert!(with_both[0].get("reasoning_content").is_none());

        let summary_then_custom = chat_messages(
            &req(vec![
                TranscriptItem::ReasoningSummary(ReasoningSummary {
                    text: "plan".into(),
                }),
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "ans".into(),
                    phase: None,
                }),
                TranscriptItem::ProviderMetadata(json!({
                    "reasoning_field": "reasoning",
                    "reasoning": "plan",
                })),
                TranscriptItem::UserMessage(UserMessage::text("next")),
            ]),
            &ToolNameMapper::default(),
        );
        assert_eq!(summary_then_custom[0]["reasoning"], "plan");
        assert!(summary_then_custom[0].get("reasoning_content").is_none());
    }
}
