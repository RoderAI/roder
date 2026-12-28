use super::*;
use roder_api::inference::{
    InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{
    AssistantMessage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};

fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("vertex".to_string(), "gemini-3.5-flash".to_string()),
        instructions: InstructionBundle {
            system: Some("system".to_string()),
            developer: Some("developer".to_string()),
            developer_context: None,
        },
        transcript: vec![
            TranscriptItem::UserMessage(UserMessage::text("Hello")),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "Hi".to_string(),
                phase: None,
            }),
            TranscriptItem::ToolCall(ToolCallRecord {
                id: "call_1".to_string(),
                name: "shell".to_string(),
                arguments: r#"{"cmd":"pwd"}"#.to_string(),
            }),
            TranscriptItem::ToolResult(ToolResultRecord {
                id: "call_1".to_string(),
                name: Some("shell".to_string()),
                result: "ok".to_string(),
                display_payload: None,
                is_error: false,
            }),
        ],
        tools: vec![ToolSpec {
            name: "shell".to_string(),
            description: "Run a shell command".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "cmd": { "type": "string" } },
                "required": ["cmd"]
            }),
        }],
        tool_choice: ToolChoice::Specific("shell".to_string()),
        reasoning: ReasoningConfig {
            enabled: true,
            level: Some("medium".to_string()),
        },
        output: OutputConfig {
            max_tokens: Some(128),
            temperature: Some(0.4),
            top_p: Some(0.95),
            response_format: Some(json!({
                "type": "json_object",
                "schema": { "type": "object" }
            })),
        },
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    }
}

#[test]
fn maps_request_to_gemini_wire_shape() {
    let body = map_request(&request()).unwrap();

    assert_eq!(body["systemInstruction"]["parts"][0]["text"], "system");
    assert_eq!(body["systemInstruction"]["parts"][1]["text"], "developer");
    assert_eq!(body["contents"][0]["role"], "user");
    assert_eq!(body["contents"][1]["role"], "model");
    assert_eq!(
        body["contents"][2]["parts"][0]["functionCall"]["name"],
        "shell"
    );
    assert_eq!(
        body["contents"][3]["parts"][0]["functionResponse"]["response"]["result"],
        "ok"
    );
    assert_eq!(body["generationConfig"]["maxOutputTokens"], 128);
    assert_eq!(
        body["generationConfig"]["responseMimeType"],
        "application/json"
    );
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "MEDIUM"
    );
    assert_eq!(body["tools"][0]["functionDeclarations"][0]["name"], "shell");
    assert_eq!(
        body["toolConfig"]["functionCallingConfig"]["allowedFunctionNames"][0],
        "shell"
    );
    // The model is addressed in the URL path on Vertex, never in the body.
    assert!(body.get("model").is_none());
}

#[test]
fn replays_function_call_content_with_thought_signature_exactly_once() {
    let mut request = request();
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("List files")),
        TranscriptItem::ProviderMetadata(json!({
            "candidates": [{
                "content": {
                    "role": "model",
                    "parts": [{
                        "functionCall": {
                            "name": "shell",
                            "args": { "cmd": "ls" }
                        },
                        "thoughtSignature": "signed-thought"
                    }]
                }
            }]
        })),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_1".to_string(),
            name: "shell".to_string(),
            arguments: r#"{"cmd":"ls"}"#.to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_1".to_string(),
            name: Some("shell".to_string()),
            result: "Cargo.toml".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];

    let body = map_request(&request).unwrap();
    let contents = body["contents"].as_array().unwrap();
    let function_call_count = contents
        .iter()
        .filter(|content| {
            content
                .pointer("/parts/0/functionCall/name")
                .and_then(Value::as_str)
                == Some("shell")
        })
        .count();

    assert_eq!(function_call_count, 1);
    assert_eq!(
        contents[1]["parts"][0]["thoughtSignature"],
        "signed-thought"
    );
    assert_eq!(contents[2]["parts"][0]["functionResponse"]["name"], "shell");
}

#[test]
fn normalizes_tool_schema_for_vertex_tools() {
    let mut request = request();
    request.tools = vec![ToolSpec {
        name: "shell".to_string(),
        description: "Run shell command".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "command": { "type": "string" } },
            "additionalProperties": false,
            "required": ["command"]
        }),
    }];

    let body = map_request(&request).unwrap();
    let schema =
        serde_json::to_string(&body["tools"][0]["functionDeclarations"][0]["parameters"]).unwrap();

    assert!(
        schema.starts_with(r#"{"type":"object","required":["command"],"properties":"#),
        "{schema}"
    );
}

#[test]
fn maps_thinking_levels_and_leaves_out_unknown_ones() {
    assert_eq!(
        vertex_thinking_config(Some("xhigh")),
        json!({ "includeThoughts": true, "thinkingLevel": "XHIGH" })
    );
    // The model's own default applies.
    for level in [Some("none"), Some("max"), None] {
        assert_eq!(
            vertex_thinking_config(level),
            json!({ "includeThoughts": true })
        );
    }
}

#[test]
fn splits_parts_into_text_thought_and_tool_calls() {
    let text_part = json!({ "text": "hello" });
    let flagged_thought = json!({ "text": "thinking...", "thought": true });
    let string_thought = json!({ "thought": "direct thought" });
    let call_part = json!({
        "functionCall": { "id": "call_2", "name": "shell", "args": { "cmd": "ls" } }
    });

    assert_eq!(part_message_text(&text_part), Some("hello"));
    assert_eq!(part_message_text(&flagged_thought), None);
    assert_eq!(part_thought_text(&flagged_thought), Some("thinking..."));
    assert_eq!(part_thought_text(&string_thought), Some("direct thought"));
    assert_eq!(
        part_tool_call(&call_part),
        Some(ToolCallCompleted {
            id: "call_2".to_string(),
            name: "shell".to_string(),
            arguments: r#"{"cmd":"ls"}"#.to_string(),
        })
    );
}

#[test]
fn extracts_usage_including_cached_tokens() {
    let usage = extract_usage(&json!({
        "promptTokenCount": 10,
        "candidatesTokenCount": 3,
        "totalTokenCount": 13,
        "cachedContentTokenCount": 9
    }));

    assert_eq!(
        usage,
        TokenUsage::new(10, 3, 13).with_cached_prompt_tokens(9)
    );
}

#[test]
fn maps_finish_reasons_to_canonical_stop_reasons() {
    assert_eq!(canonical_stop_reason("STOP", false), "stop");
    assert_eq!(canonical_stop_reason("STOP", true), "tool_use");
    assert_eq!(canonical_stop_reason("MAX_TOKENS", false), "max_tokens");
    for filtered in [
        "SAFETY",
        "RECITATION",
        "BLOCKLIST",
        "PROHIBITED_CONTENT",
        "SPII",
    ] {
        assert_eq!(canonical_stop_reason(filtered, false), "content_filter");
    }
    assert_eq!(
        canonical_stop_reason("MALFORMED_FUNCTION_CALL", false),
        "MALFORMED_FUNCTION_CALL"
    );
}
