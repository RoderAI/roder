use roder_api::inference::AgentInferenceRequest;
use roder_api::tool_schema::{ToolNameMapper, ToolSchemaPolicy, sanitize_tool_name};
use roder_api::tools::ToolChoice;
use roder_api::transcript::{TranscriptItem, tool_result_image};
use serde_json::{Value, json};

const BEDROCK_MAX_TOOL_NAME_LEN: usize = 64;

/// Maps an [`AgentInferenceRequest`] into an Amazon Bedrock `ConverseStream`
/// JSON request body together with the bidirectional [`ToolNameMapper`] used to
/// reverse sanitized tool names when parsing response frames.
pub fn build_converse_request(request: &AgentInferenceRequest) -> (Value, ToolNameMapper) {
    let mut mapper = ToolNameMapper::new();
    for tool in &request.tools {
        mapper.sanitize_with_and_register(&tool.name, sanitize_bedrock_tool_name);
    }
    for item in &request.transcript {
        if let TranscriptItem::ToolCall(call) = item {
            mapper.sanitize_with_and_register(&call.name, sanitize_bedrock_tool_name);
        }
    }

    let is_anthropic = bedrock_is_anthropic_model(&request.model.model);
    let mut wire_messages = build_messages(request, &mapper);
    // Include conversation history in the cached prefix. System and tool
    // checkpoints alone only discount the fixed request overhead.
    if is_anthropic
        && let Some(content) = wire_messages
            .last_mut()
            .and_then(|message| message["content"].as_array_mut())
    {
        content.push(json!({ "cachePoint": { "type": "default" } }));
    }
    let has_tool_blocks = wire_messages.iter().any(|msg| {
        msg.get("content")
            .and_then(Value::as_array)
            .is_some_and(|blocks| {
                blocks
                    .iter()
                    .any(|b| b.get("toolUse").is_some() || b.get("toolResult").is_some())
            })
    });

    let mut body = json!({ "messages": wire_messages });

    let system_blocks = build_system_blocks(request, is_anthropic);
    if !system_blocks.is_empty() {
        body["system"] = Value::Array(system_blocks);
    }

    if !request.tools.is_empty() || has_tool_blocks {
        let mut tool_items = Vec::new();
        for tool in &request.tools {
            let normalized = tool.normalized_for_model(ToolSchemaPolicy::warning());
            let wire_name = mapper.api_name(&normalized.name);
            tool_items.push(json!({
                "toolSpec": {
                    "name": wire_name,
                    "description": normalized.description,
                    "inputSchema": { "json": normalized.parameters }
                }
            }));
        }
        if !tool_items.is_empty() {
            if is_anthropic {
                tool_items.push(json!({ "cachePoint": { "type": "default" } }));
            }
            let mut tool_config = json!({ "tools": tool_items });
            if !request.tools.is_empty()
                && let Some(choice) = map_tool_choice(&request.tool_choice, &mapper)
            {
                tool_config["toolChoice"] = choice;
            }
            body["toolConfig"] = tool_config;
        }
    }

    let thinking_budget = claude_thinking_budget(request);
    let mut inf = serde_json::Map::new();
    let max_tokens = match (request.output.max_tokens, thinking_budget) {
        (Some(mt), Some(budget)) if mt <= budget => Some(budget.saturating_add(4096)),
        (Some(mt), _) => Some(mt),
        (None, Some(budget)) => Some(budget.saturating_add(4096)),
        (None, None) => None,
    };
    if let Some(mt) = max_tokens {
        inf.insert("maxTokens".into(), json!(mt));
    }
    if thinking_budget.is_none() {
        if let Some(temp) = request.output.temperature {
            inf.insert("temperature".into(), json!(temp));
        }
        if let Some(top_p) = request.output.top_p {
            inf.insert("topP".into(), json!(top_p));
        }
    }
    if !inf.is_empty() {
        body["inferenceConfig"] = Value::Object(inf);
    }

    if let Some(budget) = thinking_budget {
        body["additionalModelRequestFields"] = json!({
            "thinking": {
                "type": "enabled",
                "budget_tokens": budget
            }
        });
    }

    (body, mapper)
}

/// Maps Bedrock Converse `stopReason` values to Roder canonical stop reasons.
pub fn map_converse_stop_reason(raw: Option<&str>) -> Option<String> {
    raw.map(|reason| match reason {
        "end_turn" => "stop".to_string(),
        "content_filtered" | "guardrail_intervened" => "content_filter".to_string(),
        other => other.to_string(),
    })
}

fn sanitize_bedrock_tool_name(name: &str) -> String {
    let mut sanitized = sanitize_tool_name(name);
    if sanitized.len() > BEDROCK_MAX_TOOL_NAME_LEN - 4 {
        sanitized.truncate(BEDROCK_MAX_TOOL_NAME_LEN - 4);
    }
    sanitized
}

pub(crate) fn bedrock_is_anthropic_model(model: &str) -> bool {
    model.to_ascii_lowercase().contains("anthropic.")
}

fn claude_thinking_budget(request: &AgentInferenceRequest) -> Option<u32> {
    if !request.reasoning.enabled || !bedrock_is_anthropic_model(&request.model.model) {
        return None;
    }
    let lower = request.model.model.to_ascii_lowercase();
    if lower.contains("haiku-3") {
        return None;
    }
    let level = request.reasoning.level.as_deref().unwrap_or("medium");
    match level.trim().to_ascii_lowercase().as_str() {
        "none" | "off" => None,
        "minimal" | "low" => Some(2048),
        "medium" => Some(4096),
        "high" => Some(8192),
        "xhigh" | "max" | "ultra" => Some(16384),
        _ => Some(4096),
    }
}

fn build_system_blocks(request: &AgentInferenceRequest, is_anthropic: bool) -> Vec<Value> {
    let mut blocks = Vec::new();
    for part in [
        request.instructions.system.as_deref(),
        request.instructions.developer.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if !part.trim().is_empty() {
            blocks.push(json!({ "text": part }));
        }
    }
    if is_anthropic && !blocks.is_empty() {
        blocks.push(json!({ "cachePoint": { "type": "default" } }));
    }
    if let Some(dev_ctx) = request.instructions.developer_context.as_deref()
        && !dev_ctx.trim().is_empty()
    {
        blocks.push(json!({ "text": dev_ctx }));
    }
    blocks
}

fn build_messages(request: &AgentInferenceRequest, mapper: &ToolNameMapper) -> Vec<Value> {
    let items = &request.transcript;
    let slice = match items
        .iter()
        .rposition(|item| matches!(item, TranscriptItem::ContextCompaction(_)))
    {
        Some(idx) => &items[idx..],
        None => items.as_slice(),
    };

    let mut messages: Vec<(&'static str, Vec<Value>)> = Vec::new();
    for item in slice {
        let (role, mut blocks) = match item {
            TranscriptItem::UserMessage(user) => {
                let mut content = Vec::new();
                if !user.text.is_empty() {
                    content.push(json!({ "text": user.text }));
                }
                for img in &user.images {
                    if let Some((fmt, b64)) = parse_image_data_url(&img.image_url) {
                        content.push(json!({
                            "image": { "format": fmt, "source": { "bytes": b64 } }
                        }));
                    }
                }
                ("user", content)
            }
            TranscriptItem::AssistantMessage(assistant) => {
                let mut content = Vec::new();
                if !assistant.text.is_empty() {
                    content.push(json!({ "text": assistant.text }));
                }
                ("assistant", content)
            }
            TranscriptItem::ContextCompaction(compaction) => (
                "user",
                vec![json!({
                    "text": format!("Context summary:\n{}", compaction.summary)
                })],
            ),
            TranscriptItem::ToolCall(call) => {
                let wire_name = mapper.api_name(&call.name);
                let input = parse_json_object(&call.arguments);
                (
                    "assistant",
                    vec![json!({
                        "toolUse": {
                            "toolUseId": call.id,
                            "name": wire_name,
                            "input": input
                        }
                    })],
                )
            }
            TranscriptItem::ToolResult(result) => {
                let mut result_content = Vec::new();
                if !result.result.is_empty() {
                    result_content.push(json!({ "text": result.result }));
                } else if tool_result_image(result.display_payload.as_ref()).is_none() {
                    result_content.push(json!({ "text": "(empty)" }));
                }
                if let Some((mime, data)) = tool_result_image(result.display_payload.as_ref()) {
                    let fmt = image_format_from_mime(mime);
                    result_content.push(json!({
                        "image": { "format": fmt, "source": { "bytes": data } }
                    }));
                }
                (
                    "user",
                    vec![json!({
                        "toolResult": {
                            "toolUseId": result.id,
                            "content": result_content,
                            "status": if result.is_error { "error" } else { "success" }
                        }
                    })],
                )
            }
            _ => continue,
        };

        if blocks.is_empty() {
            continue;
        }
        if let Some((last_role, last_blocks)) = messages.last_mut()
            && *last_role == role
        {
            last_blocks.append(&mut blocks);
        } else {
            messages.push((role, blocks));
        }
    }

    messages
        .into_iter()
        .map(|(role, content)| json!({ "role": role, "content": content }))
        .collect()
}

fn map_tool_choice(choice: &ToolChoice, mapper: &ToolNameMapper) -> Option<Value> {
    match choice {
        ToolChoice::Auto => Some(json!({ "auto": {} })),
        ToolChoice::Any => Some(json!({ "any": {} })),
        ToolChoice::Specific(name) => Some(json!({
            "tool": { "name": mapper.api_name(name) }
        })),
        ToolChoice::None => None,
    }
}

fn parse_json_object(raw: &str) -> Value {
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(|value| value.is_object())
        .unwrap_or_else(|| json!({}))
}

fn parse_image_data_url(url: &str) -> Option<(&'static str, &str)> {
    let (mime, data) = url.strip_prefix("data:")?.split_once(";base64,")?;
    (!data.is_empty()).then_some((image_format_from_mime(mime), data))
}

fn image_format_from_mime(mime: &str) -> &'static str {
    match mime.trim().to_ascii_lowercase().as_str() {
        "image/jpeg" | "image/jpg" => "jpeg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::inference::{
        InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
    };
    use roder_api::tools::ToolSpec;
    use roder_api::transcript::{AssistantMessage, ToolCallRecord, ToolResultRecord, UserMessage};

    fn sample_request(model: &str) -> AgentInferenceRequest {
        AgentInferenceRequest {
            model: ModelSelection::roder("bedrock", model),
            instructions: InstructionBundle {
                system: Some("You are careful.".into()),
                developer: Some("Inspect code.".into()),
                developer_context: Some("Current dir: /repo".into()),
            },
            transcript: vec![
                TranscriptItem::UserMessage(UserMessage::text("Check files")),
                TranscriptItem::ToolCall(ToolCallRecord {
                    id: "call_1".into(),
                    name: "discovery.read".into(),
                    arguments: r#"{"path":"a.rs"}"#.into(),
                }),
                TranscriptItem::ToolCall(ToolCallRecord {
                    id: "call_2".into(),
                    name: "discovery.read".into(),
                    arguments: r#"{"path":"b.rs"}"#.into(),
                }),
                TranscriptItem::ToolResult(ToolResultRecord {
                    id: "call_1".into(),
                    name: Some("discovery.read".into()),
                    result: "a".into(),
                    display_payload: None,
                    is_error: false,
                }),
                TranscriptItem::ToolResult(ToolResultRecord {
                    id: "call_2".into(),
                    name: Some("discovery.read".into()),
                    result: "b".into(),
                    display_payload: None,
                    is_error: false,
                }),
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "Working".into(),
                    phase: None,
                }),
            ],
            tools: vec![ToolSpec {
                name: "discovery.read".into(),
                description: "Read file".into(),
                parameters: json!({"type":"object","properties":{"path":{"type":"string"}}}),
            }],
            tool_choice: ToolChoice::Auto,
            reasoning: ReasoningConfig::default(),
            output: OutputConfig {
                max_tokens: Some(1024),
                temperature: Some(0.2),
                top_p: None,
                response_format: None,
            },
            runtime: RuntimeHints::default(),
            metadata: json!({}),
        }
    }

    #[test]
    fn merges_consecutive_same_role_blocks_and_maps_dotted_tool_names() {
        let req = sample_request("global.anthropic.claude-sonnet-4-5-20250929-v1:0");
        let (body, mapper) = build_converse_request(&req);

        assert_eq!(mapper.api_name("discovery.read"), "discovery_read");
        assert_eq!(mapper.canonical_name("discovery_read"), "discovery.read");

        let msgs = body["messages"].as_array().unwrap();
        // user(UserMessage), assistant(2 toolCalls), user(2 toolResults), assistant(text)
        assert_eq!(msgs.len(), 4);
        assert_eq!(msgs[0]["role"], "user");
        assert_eq!(msgs[1]["role"], "assistant");
        assert_eq!(msgs[1]["content"].as_array().unwrap().len(), 2);
        assert_eq!(msgs[1]["content"][0]["toolUse"]["name"], "discovery_read");
        assert_eq!(msgs[2]["role"], "user");
        assert_eq!(msgs[2]["content"].as_array().unwrap().len(), 2);
        assert_eq!(msgs[2]["content"][0]["toolResult"]["toolUseId"], "call_1");
        assert_eq!(msgs[3]["role"], "assistant");
        assert_eq!(
            msgs[3]["content"].as_array().unwrap().last().unwrap()["cachePoint"]["type"],
            "default"
        );

        let sys = body["system"].as_array().unwrap();
        assert_eq!(sys[0]["text"], "You are careful.");
        assert_eq!(sys[1]["text"], "Inspect code.");
        assert_eq!(sys[2]["cachePoint"]["type"], "default");
        assert_eq!(sys[3]["text"], "Current dir: /repo");
    }

    #[test]
    fn omits_cache_points_and_thinking_for_nova_models() {
        let mut req = sample_request("amazon.nova-lite-v1:0");
        req.reasoning = ReasoningConfig {
            enabled: true,
            level: Some("medium".into()),
        };
        let (body, _) = build_converse_request(&req);
        let sys = body["system"].as_array().unwrap();
        assert!(!sys.iter().any(|b| b.get("cachePoint").is_some()));
        assert!(body.get("additionalModelRequestFields").is_none());
        assert!((body["inferenceConfig"]["temperature"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn sets_claude_thinking_and_omits_sampling_params() {
        let mut req = sample_request("global.anthropic.claude-sonnet-4-5-20250929-v1:0");
        req.reasoning = ReasoningConfig {
            enabled: true,
            level: Some("high".into()),
        };
        let (body, _) = build_converse_request(&req);
        assert_eq!(
            body["additionalModelRequestFields"]["thinking"],
            json!({ "type": "enabled", "budget_tokens": 8192 })
        );
        assert!(body["inferenceConfig"]["maxTokens"].as_u64().unwrap() > 8192);
        assert!(body["inferenceConfig"].get("temperature").is_none());
    }
}
