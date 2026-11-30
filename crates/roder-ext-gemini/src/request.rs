use std::collections::{HashMap, HashSet};

use roder_api::inference::AgentInferenceRequest;
use roder_api::tools::ToolChoice;
use roder_api::transcript::{ToolCallRecord, TranscriptItem};
use serde_json::{Value, json};

use crate::media::{gemini_tool_result, gemini_user_message_parts};
use crate::schema::gemini_schema;

pub fn build_gemini_request(request: &AgentInferenceRequest) -> anyhow::Result<Value> {
    let mut body = json!({
        "contents": gemini_contents(request)?,
    });
    let mut system_parts = Vec::new();
    if let Some(text) = request.instructions.system.as_deref() {
        system_parts.push(json!({ "text": text }));
    }
    if let Some(text) = request.instructions.developer.as_deref() {
        system_parts.push(json!({ "text": text }));
    }
    if !system_parts.is_empty() {
        body["systemInstruction"] = json!({ "parts": system_parts });
    }
    let generation_config = gemini_generation_config(request);
    if !generation_config
        .as_object()
        .is_some_and(|object| object.is_empty())
    {
        body["generationConfig"] = generation_config;
    }
    if !request.tools.is_empty() {
        body["tools"] = json!([{
            "functionDeclarations": request
                .tools
                .iter()
                .map(|tool| {
                    let tool = tool.normalized_for_model(roder_api::ToolSchemaPolicy::warning());
                    json!({
                        "name": tool.name,
                        "description": tool.description,
                        "parameters": gemini_schema(tool.parameters),
                    })
                })
                .collect::<Vec<_>>()
        }]);
        body["toolConfig"] = gemini_tool_config(&request.tool_choice);
    }
    Ok(body)
}

fn gemini_contents(request: &AgentInferenceRequest) -> anyhow::Result<Vec<Value>> {
    let mut contents = Vec::new();
    let mut replay = GeminiProviderReplay::default();
    for item in &request.transcript {
        match item {
            TranscriptItem::UserMessage(message) => {
                contents.push(json!({
                    "role": "user",
                    "parts": gemini_user_message_parts(message)?
                }));
            }
            TranscriptItem::AssistantMessage(message) => {
                contents.push(json!({
                    "role": "model",
                    "parts": [{ "text": message.text }]
                }));
            }
            TranscriptItem::ToolCall(call) => {
                if replay.should_skip_tool_call(call) {
                    continue;
                }
                contents.push(json!({
                    "role": "model",
                    "parts": [{
                        "functionCall": {
                            "id": call.id,
                            "name": call.name,
                            "args": parse_json_object(&call.arguments)
                        }
                    }]
                }));
            }
            TranscriptItem::ToolResult(result) => {
                contents.push(gemini_tool_result(result)?);
            }
            TranscriptItem::ProviderMetadata(metadata) => {
                append_provider_function_call_content(metadata, &mut contents, &mut replay);
            }
            _ => {}
        }
    }
    Ok(contents)
}

#[derive(Default)]
struct GeminiProviderReplay {
    call_ids: HashSet<String>,
    call_keys: HashMap<(String, String), usize>,
}

impl GeminiProviderReplay {
    fn record_part(&mut self, part: &Value) {
        let Some(call) = part.get("functionCall") else {
            return;
        };
        if let Some(id) = call.get("id").and_then(Value::as_str)
            && !id.is_empty()
        {
            self.call_ids.insert(id.to_string());
        }
        if let Some(name) = call.get("name").and_then(Value::as_str) {
            let args = call.get("args").cloned().unwrap_or_else(|| json!({}));
            *self
                .call_keys
                .entry((name.to_string(), args.to_string()))
                .or_default() += 1;
        }
    }

    fn should_skip_tool_call(&mut self, call: &ToolCallRecord) -> bool {
        if !call.id.is_empty() && self.call_ids.remove(&call.id) {
            return true;
        }
        let key = (call.name.clone(), canonical_tool_arguments(&call.arguments));
        let Some(count) = self.call_keys.get_mut(&key) else {
            return false;
        };
        *count = count.saturating_sub(1);
        if *count == 0 {
            self.call_keys.remove(&key);
        }
        true
    }
}

fn append_provider_function_call_content(
    metadata: &Value,
    contents: &mut Vec<Value>,
    replay: &mut GeminiProviderReplay,
) {
    let Some(content) = metadata.pointer("/candidates/0/content") else {
        return;
    };
    let Some(parts) = content.get("parts").and_then(Value::as_array) else {
        return;
    };
    if !parts.iter().any(|part| part.get("functionCall").is_some()) {
        return;
    }
    for part in parts {
        replay.record_part(part);
    }
    let mut content = content.clone();
    if content.get("role").is_none() {
        content["role"] = json!("model");
    }
    contents.push(content);
}

fn canonical_tool_arguments(raw: &str) -> String {
    serde_json::from_str::<Value>(raw)
        .ok()
        .unwrap_or_else(|| json!({}))
        .to_string()
}

fn gemini_tool_config(choice: &ToolChoice) -> Value {
    let mode = match choice {
        ToolChoice::Auto => "AUTO",
        ToolChoice::Any => "ANY",
        ToolChoice::None => "NONE",
        ToolChoice::Specific(_) => "ANY",
    };
    let mut function_calling_config = json!({ "mode": mode });
    if let ToolChoice::Specific(name) = choice {
        function_calling_config["allowedFunctionNames"] = json!([name]);
    }
    json!({ "functionCallingConfig": function_calling_config })
}

fn gemini_generation_config(request: &AgentInferenceRequest) -> Value {
    let mut config = json!({});
    if let Some(max_tokens) = request.output.max_tokens {
        config["maxOutputTokens"] = json!(max_tokens);
    }
    if let Some(temperature) = request.output.temperature {
        config["temperature"] = json!(temperature);
    }
    if let Some(top_p) = request.output.top_p {
        config["topP"] = json!(top_p);
    }
    if let Some(response_format) = request.output.response_format.as_ref() {
        if let Some(mime_type) = response_format.get("mime_type").and_then(|v| v.as_str()) {
            config["responseMimeType"] = json!(mime_type);
        } else if response_format.get("type").and_then(|v| v.as_str()) == Some("json_object") {
            config["responseMimeType"] = json!("application/json");
        }
        if let Some(schema) = response_format.get("schema") {
            config["responseSchema"] = schema.clone();
        }
    }
    if request.reasoning.enabled
        && let Some(thinking_config) = gemini_thinking_config(request.reasoning.level.as_deref())
    {
        config["thinkingConfig"] = thinking_config;
    }
    config
}

fn gemini_thinking_config(level: Option<&str>) -> Option<Value> {
    match level {
        Some("minimal") => Some(json!({ "thinkingLevel": "MINIMAL" })),
        Some("low") => Some(json!({ "thinkingLevel": "LOW" })),
        Some("medium") => Some(json!({ "thinkingLevel": "MEDIUM" })),
        Some("high") => Some(json!({ "thinkingLevel": "HIGH" })),
        None => None,
        Some(_) => None,
    }
}

fn parse_json_object(raw: &str) -> Value {
    serde_json::from_str::<Value>(raw)
        .ok()
        .filter(|value| value.is_object())
        .unwrap_or_else(|| json!({}))
}

#[cfg(test)]
#[path = "request_tests.rs"]
mod tests;
