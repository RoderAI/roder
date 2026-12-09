use roder_api::catalog::{PROVIDER_CODEX, PROVIDER_FIREWORKS, PROVIDER_OPENAI, PROVIDER_SUPERGROK};
use roder_api::transcript::{
    AssistantMessage, InputImage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};
use serde_json::{Value, json};

use crate::dialect::{FireworksDialect, XaiDialect};
use crate::engine::OpenAiResponsesEngine;
use crate::replay::bounded_response_item_id;
use crate::request_mapping::{RequestMappingOptions, map_request_with_options};

#[test]
fn preserves_assistant_message_phase_and_user_images() {
    let mut request = super::request();
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::with_images(
            "what is shown?",
            vec![InputImage {
                image_url: "data:image/png;base64,YWJj".to_string(),
            }],
        )),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "I will inspect first.".to_string(),
            phase: Some("commentary".to_string()),
        }),
    ];

    let input = super::input_items(&request);
    assert_eq!(input[0]["content"][0]["text"], "what is shown?");
    assert_eq!(input[0]["content"][1]["type"], "input_image");
    assert_eq!(input[1]["role"], "assistant");
    assert_eq!(input[1]["phase"], "commentary");
}

#[test]
fn replays_custom_tool_call_output_for_freeform_results() {
    let mut request = super::request();
    request.transcript = vec![
        TranscriptItem::ProviderMetadata(json!({
            "output": [
                {
                    "type": "custom_tool_call",
                    "id": "ctc_1",
                    "call_id": "call_patch",
                    "name": "apply_patch",
                    "input": "*** Begin Patch\n*** End Patch\n"
                }
            ]
        })),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_patch".to_string(),
            name: "apply_patch".to_string(),
            arguments: json!({ "patch": "*** Begin Patch\n*** End Patch\n" }).to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_patch".to_string(),
            name: Some("apply_patch".to_string()),
            result: "Success.".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];

    let items = super::input_items(&request);
    let call = items
        .iter()
        .find(|item| item["type"] == "custom_tool_call")
        .expect("custom_tool_call replayed");
    assert_eq!(call["call_id"], "call_patch");
    assert_eq!(call["input"], "*** Begin Patch\n*** End Patch\n");
    let output = items
        .iter()
        .find(|item| item["type"] == "custom_tool_call_output")
        .expect("custom_tool_call_output replayed");
    assert_eq!(output["call_id"], "call_patch");
    assert_eq!(output["output"], "Success.");
}

#[test]
fn replays_unsafe_tool_names_and_skips_unmatched_calls_and_results() {
    let mut request = super::request();
    request.tools = vec![roder_api::tools::ToolSpec {
        name: "tool.discovery.list".to_string(),
        description: "list discovery tools".to_string(),
        parameters: json!({ "type": "object" }),
    }];
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("List discovery tools")),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_orphan".to_string(),
            name: "echo".to_string(),
            arguments: "{}".to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_orphan_result".to_string(),
            name: Some("echo".to_string()),
            result: "stale".to_string(),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_1".to_string(),
            name: "tool.discovery.list".to_string(),
            arguments: "{}".to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_1".to_string(),
            name: Some("tool.discovery.list".to_string()),
            result: "[]".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];

    let body = OpenAiResponsesEngine::map_request(&request);
    let input = body["input"].as_array().unwrap();
    assert_eq!(input.len(), 3);
    assert_eq!(input[1]["type"], "function_call");
    assert_eq!(input[1]["id"], "fc_1");
    assert_eq!(input[1]["name"], "tool_discovery_list");
    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "call_1");
}

#[test]
fn skips_unmatched_provider_function_calls_and_replays_matched_ones_safely() {
    let mut request = super::request();
    request.tools = vec![roder_api::tools::ToolSpec {
        name: "tool.discovery.list".to_string(),
        description: "list discovery tools".to_string(),
        parameters: json!({ "type": "object" }),
    }];
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("List discovery tools")),
        TranscriptItem::ProviderMetadata(json!({
            "output": [
                {
                    "id": "rs_1",
                    "type": "reasoning",
                    "encrypted_content": "encrypted-thinking",
                    "summary": []
                },
                {
                    "id": "fc_orphan",
                    "type": "function_call",
                    "status": "completed",
                    "call_id": "call_orphan",
                    "name": "echo",
                    "arguments": "{}"
                },
                {
                    "id": "fc_1",
                    "type": "function_call",
                    "status": "completed",
                    "call_id": "call_1",
                    "name": "tool.discovery.list",
                    "arguments": "{}"
                }
            ]
        })),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_1".to_string(),
            name: "tool.discovery.list".to_string(),
            arguments: "{}".to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_1".to_string(),
            name: Some("tool.discovery.list".to_string()),
            result: "[]".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];

    let body = OpenAiResponsesEngine::map_request(&request);
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[1]["type"], "reasoning");
    assert_eq!(input[1]["encrypted_content"], "encrypted-thinking");
    assert_eq!(input[2]["type"], "function_call");
    assert_eq!(input[2]["id"], "fc_1");
    assert_eq!(input[2]["name"], "tool_discovery_list");
    assert_eq!(
        input
            .iter()
            .filter(|item| item["type"] == "function_call")
            .count(),
        1
    );
    assert_eq!(input[3]["type"], "function_call_output");
}

#[test]
fn switching_from_supergrok_strips_reasoning_status_for_openai_and_codex() {
    let reasoning = json!({
        "id": "rs_grok",
        "type": "reasoning",
        "status": "completed",
        "summary": [{"type": "summary_text", "text": "Earlier reasoning"}],
        "encrypted_content": "opaque-state"
    });
    let mut expected = reasoning.clone();
    expected.as_object_mut().unwrap().remove("status");

    for provider in [PROVIDER_OPENAI, PROVIDER_CODEX] {
        for metadata in [
            json!({"output": [reasoning.clone()]}),
            json!({"compacted_input": [reasoning.clone()]}),
        ] {
            let mut request = super::request();
            request.model.provider = provider.to_string();
            // Codex would lead the input with the instruction message.
            request.instructions.system = None;
            request.transcript = vec![TranscriptItem::ProviderMetadata(metadata)];
            let original = request.transcript.clone();

            let body = OpenAiResponsesEngine::map_request(&request);

            assert_eq!(body["input"], json!([expected.clone()]), "{provider}");
            assert_eq!(request.transcript, original);
        }
    }
}

#[test]
fn switching_from_supergrok_bounds_replayed_item_ids_without_changing_call_ids() {
    let long_id =
        "tco_44cc3ea0-65b1-9fa5-93c0-d69befc56cf1_call-58bda616-7853-41ad-bfbf-c46da90bbe7e-166";
    let reasoning = json!({
        "id": long_id,
        "type": "reasoning",
        "status": "completed",
        "summary": [],
        "encrypted_content": "opaque-state"
    });
    let call_id = "call_58bda616-7853-41ad-bfbf-c46da90bbe7e-166";
    let call = json!({
        "id": format!("fc_{}", "a".repeat(80)),
        "type": "function_call",
        "call_id": call_id,
        "name": "echo",
        "arguments": "{}",
        "status": "completed"
    });
    let output = json!({
        "type": "function_call_output", "call_id": call_id, "output": "ok"
    });
    for provider in [PROVIDER_OPENAI, PROVIDER_CODEX] {
        for compacted in [false, true] {
            let mut request = super::request();
            request.model.provider = provider.to_string();
            // Codex would lead the input with the instruction message.
            request.instructions.system = None;
            request.transcript = if compacted {
                vec![TranscriptItem::ProviderMetadata(json!({
                    "compacted_input": [reasoning.clone(), call.clone(), output.clone()]
                }))]
            } else {
                vec![
                    TranscriptItem::ProviderMetadata(json!({
                        "output": [reasoning.clone(), call.clone()]
                    })),
                    TranscriptItem::ToolResult(ToolResultRecord {
                        id: call_id.to_string(),
                        name: Some("echo".to_string()),
                        result: "ok".to_string(),
                        display_payload: None,
                        is_error: false,
                    }),
                ]
            };
            let original = request.transcript.clone();
            let body = OpenAiResponsesEngine::map_request(&request);
            let input = body["input"].as_array().unwrap();
            assert_eq!(input.len(), 3);
            assert!(input[0]["id"].as_str().unwrap().len() <= 64);
            assert!(input[1]["id"].as_str().unwrap().len() <= 64);
            assert!(input[1]["id"].as_str().unwrap().starts_with("fc_"));
            assert_ne!(input[0]["id"], input[1]["id"]);
            assert_eq!(input[0]["encrypted_content"], "opaque-state");
            assert_eq!(input[1]["call_id"], call_id);
            assert_eq!(input[2]["call_id"], call_id);
            assert_eq!(body, OpenAiResponsesEngine::map_request(&request));
            assert_eq!(request.transcript, original);
        }
    }
}

#[test]
fn bounded_replay_ids_preserve_short_ids_and_distinguish_long_shared_prefixes() {
    for len in [0, 63, 64] {
        let id = "a".repeat(len);
        assert_eq!(bounded_response_item_id(&id), id);
    }
    let prefix = format!("fc_{}", "a".repeat(80));
    let first = bounded_response_item_id(&format!("{prefix}1"));
    let second = bounded_response_item_id(&format!("{prefix}2"));
    assert!(first.len() <= 64);
    assert!(first.starts_with("fc_"));
    assert_ne!(first, second);
    assert_eq!(first, bounded_response_item_id(&first));
    let unicode = bounded_response_item_id(&"\u{e9}".repeat(65));
    assert!(unicode.is_ascii());
    assert!(unicode.len() <= 64);
}

#[test]
fn supergrok_preserves_reasoning_status_and_fireworks_strips_encrypted_content() {
    let reasoning = json!({
        "id": format!("tco_{}", "a".repeat(80)),
        "type": "reasoning",
        "status": "completed",
        "summary": [],
        "encrypted_content": "opaque-state"
    });
    let mut request = super::request();
    request.model.provider = PROVIDER_SUPERGROK.to_string();
    request.model.model = "grok-4.7".to_string();
    request.transcript = vec![TranscriptItem::ProviderMetadata(
        json!({"output": [reasoning.clone()]}),
    )];

    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &XaiDialect,
            thread_id: Some("thread-123"),
        },
    );
    assert_eq!(body["input"], json!([reasoning]));

    request.model.provider = PROVIDER_FIREWORKS.to_string();
    request.model.model = "accounts/fireworks/models/qwen3-235b-a22b".to_string();
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("Think briefly")),
        TranscriptItem::ProviderMetadata(json!({
            "output": [{
                "id": "rs_1",
                "type": "reasoning",
                "encrypted_content": "encrypted-thinking",
                "summary": []
            }]
        })),
    ];
    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &FireworksDialect,
            thread_id: Some("thread-123"),
        },
    );
    assert_eq!(body["input"][2]["type"], "reasoning");
    assert!(body["input"][2].get("encrypted_content").is_none());
}

#[test]
fn drops_pre_compaction_history_when_provider_compaction_exists() {
    let mut request = super::request();
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("old history that must be dropped")),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "old answer".to_string(),
            phase: None,
        }),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call_old".to_string(),
            name: "read_file".to_string(),
            arguments: "{\"path\":\"old.rs\"}".to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_old".to_string(),
            name: Some("read_file".to_string()),
            result: "huge tool dump ".repeat(1_000),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::ProviderMetadata(json!({
            "output": [{
                "id": "cmp_1",
                "type": "compaction",
                "encrypted_content": "opaque-state"
            }]
        })),
        TranscriptItem::UserMessage(UserMessage::text("Continue after compact")),
    ];

    let input = super::input_items(&request);
    assert_eq!(
        input.len(),
        2,
        "expected only compaction + new user: {input:?}"
    );
    assert_eq!(input[0]["type"], "compaction");
    assert_eq!(input[0]["encrypted_content"], "opaque-state");
    assert_eq!(input[1]["role"], "user");
    assert!(
        !input.iter().any(|item| {
            item.get("content")
                .and_then(Value::as_array)
                .is_some_and(|content| {
                    content.iter().any(|part| {
                        part.get("text")
                            .and_then(Value::as_str)
                            .is_some_and(|text| text.contains("old history"))
                    })
                })
        }),
        "pre-compaction user history must not be replayed: {input:?}"
    );
}
