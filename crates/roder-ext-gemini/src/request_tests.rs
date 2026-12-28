use super::*;
use crate::engine::GeminiEngine;
use roder_api::inference::{
    InferenceEngine, InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{
    AssistantMessage, InputImage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};

fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("gemini".to_string(), "gemini-3.1-pro-preview".to_string()),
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
fn maps_gemini_request() {
    let body = GeminiEngine::map_request(&request()).unwrap();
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
    assert!((body["generationConfig"]["temperature"].as_f64().unwrap() - 0.4).abs() < 1e-6);
    assert!((body["generationConfig"]["topP"].as_f64().unwrap() - 0.95).abs() < 1e-6);
    assert_eq!(
        body["generationConfig"]["responseMimeType"],
        "application/json"
    );
    assert_eq!(body["generationConfig"]["responseSchema"]["type"], "object");
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "MEDIUM"
    );
    assert_eq!(body["tools"][0]["functionDeclarations"][0]["name"], "shell");
    assert_eq!(
        body["toolConfig"]["functionCallingConfig"]["allowedFunctionNames"][0],
        "shell"
    );
}

#[test]
fn maps_user_images_to_gemini_inline_data_parts() {
    let mut request = request();
    request.transcript = vec![TranscriptItem::UserMessage(UserMessage::with_images(
        "what is shown?",
        vec![InputImage {
            image_url: "data:image/png;base64,YWJj".to_string(),
        }],
    ))];

    let body = GeminiEngine::map_request(&request).unwrap();

    assert_eq!(body["contents"][0]["role"], "user");
    assert_eq!(body["contents"][0]["parts"][0]["text"], "what is shown?");
    assert_eq!(
        body["contents"][0]["parts"][1]["inline_data"]["mime_type"],
        "image/png"
    );
    assert_eq!(
        body["contents"][0]["parts"][1]["inline_data"]["data"],
        "YWJj"
    );
    assert!(
        GeminiEngine::new(Some("key".to_string()))
            .capabilities()
            .image_input
    );
}

#[test]
fn profile_request_snapshot_maps_gemini_edit_overlay_and_thinking() {
    let mut request = request();
    request.instructions.developer = Some(
        "developer\n\n## Model Harness Profile\n\nUse the provided context as the current working set."
            .to_string(),
    );
    request.tools = vec![ToolSpec {
        name: "edit".to_string(),
        description: "Edit a file".to_string(),
        parameters: json!({
            "type": "object",
            "required": ["path", "old_string", "new_string"],
            "properties": {
                "path": { "type": "string" },
                "old_string": { "type": "string" },
                "new_string": { "type": "string" }
            },
            "additionalProperties": false
        }),
    }];
    request.tool_choice = ToolChoice::Specific("edit".to_string());
    request.reasoning.level = Some("high".to_string());
    request.runtime.parallel_tool_calls = Some(false);
    request.metadata = json!({
        "modelProfile": {
            "editTool": "edit",
            "schemaPolicy": "standard_required_first",
            "instructionOverlay": "intuitive_context",
            "parallelToolCalls": false
        }
    });

    let body = GeminiEngine::map_request(&request).unwrap();

    assert_eq!(
        body["systemInstruction"]["parts"][1]["text"],
        request.instructions.developer.unwrap()
    );
    assert_eq!(
        body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "HIGH"
    );
    assert_eq!(body["tools"][0]["functionDeclarations"][0]["name"], "edit");
    assert_eq!(
        body["toolConfig"]["functionCallingConfig"]["allowedFunctionNames"][0],
        "edit"
    );
    assert!(body.get("parallel_tool_calls").is_none());
}

#[test]
fn normalizes_tool_schema_order_for_gemini_tools() {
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

    let body = GeminiEngine::map_request(&request).unwrap();
    let schema =
        serde_json::to_string(&body["tools"][0]["functionDeclarations"][0]["parameters"]).unwrap();

    assert!(
        schema.starts_with(r#"{"type":"object","required":["command"],"properties":"#),
        "{schema}"
    );
}

#[test]
fn replays_gemini_function_call_content_with_thought_signature() {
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

    let body = GeminiEngine::map_request(&request).unwrap();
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
fn every_thinking_level_is_sent_and_thoughts_are_requested() {
    let mut request = request();
    for (level, wire) in [
        ("minimal", "MINIMAL"),
        ("low", "LOW"),
        ("medium", "MEDIUM"),
        ("high", "HIGH"),
        ("xhigh", "XHIGH"),
    ] {
        request.reasoning.level = Some(level.to_string());
        let body = GeminiEngine::map_request(&request).unwrap();
        assert_eq!(
            body["generationConfig"]["thinkingConfig"],
            json!({ "thinkingLevel": wire, "includeThoughts": true })
        );
    }
    // The model's own default applies.
    for level in [Some("none"), Some("max"), None] {
        assert_eq!(
            gemini_thinking_config(level),
            json!({ "includeThoughts": true })
        );
    }
    request.reasoning.enabled = false;
    let body = GeminiEngine::map_request(&request).unwrap();
    assert!(body["generationConfig"].get("thinkingConfig").is_none());
}
