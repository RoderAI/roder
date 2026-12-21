use super::*;
use crate::provider::AnthropicEngine;
use roder_api::inference::{
    InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
    ToolSearchConfig, ToolSearchProviderVariant,
};
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{
    AssistantMessage, ContextCompactionRecord, ToolCallRecord, ToolResultRecord, TranscriptItem,
    UserMessage,
};

fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder("anthropic".to_string(), "claude-sonnet-4-6".to_string()),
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
                id: "toolu_1".to_string(),
                name: "shell".to_string(),
                arguments: r#"{"cmd":"pwd"}"#.to_string(),
            }),
            TranscriptItem::ToolResult(ToolResultRecord {
                id: "toolu_1".to_string(),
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
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig {
            enabled: true,
            level: Some("medium".to_string()),
        },
        output: OutputConfig {
            max_tokens: Some(100),
            temperature: Some(0.3),
            top_p: Some(0.8),
            response_format: None,
        },
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    }
}

#[test]
fn maps_explicit_service_tier_without_changing_the_provider_default() {
    let mut request = request();
    assert!(
        AnthropicEngine::map_request(&request)
            .get("service_tier")
            .is_none()
    );
    for tier in ["standard_only", "auto", "unsupported-tier"] {
        request.runtime.service_tier = Some(tier.into());
        assert_eq!(AnthropicEngine::map_request(&request)["service_tier"], tier);
    }
}

#[test]
fn maps_anthropic_request() {
    let body = AnthropicEngine::map_request(&request());
    assert_eq!(body["model"], "claude-sonnet-4-6");
    assert_eq!(body["max_tokens"], 100);
    assert_eq!(body["stream"], true);
    assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }));
    assert!((body["temperature"].as_f64().unwrap() - 0.3).abs() < 1e-6);
    assert!((body["top_p"].as_f64().unwrap() - 0.8).abs() < 1e-6);
    assert_eq!(body["system"][0]["text"], "system");
    assert_eq!(body["system"][1]["text"], "developer");
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["messages"][1]["role"], "assistant");
    assert_eq!(body["messages"][2]["content"][0]["type"], "tool_use");
    assert_eq!(body["messages"][2]["content"][0]["input"]["cmd"], "pwd");
    assert_eq!(body["messages"][3]["content"][0]["type"], "tool_result");
    assert_eq!(body["tools"][0]["name"], "shell");
    assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(body["tool_choice"]["type"], "auto");
    assert_eq!(body["output_config"]["effort"], "medium");
}

#[test]
fn places_cache_breakpoint_on_last_stable_system_block() {
    let body = AnthropicEngine::map_request(&request());

    // No per-turn context: developer is the last stable block and carries
    // the breakpoint covering tools + system + developer.
    assert_eq!(body["system"].as_array().unwrap().len(), 2);
    assert!(body["system"][0].get("cache_control").is_none());
    assert_eq!(
        body["system"][1]["cache_control"],
        json!({ "type": "ephemeral" })
    );
    assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }));
}

#[test]
fn renders_developer_context_after_cached_stable_prefix() {
    // claude-sonnet-4-6 rejects mid-conversation system messages, so the
    // per-turn context renders as a trailing system block.
    let mut request = request();
    request.instructions.developer_context = Some("per-turn context".to_string());

    let body = AnthropicEngine::map_request(&request);

    let system = body["system"].as_array().unwrap();
    assert_eq!(system.len(), 3);
    assert_eq!(system[0]["text"], "system");
    assert_eq!(system[1]["text"], "developer");
    assert_eq!(system[2]["text"], "per-turn context");
    // The volatile per-turn block must not carry a marker; the breakpoint
    // stays on the stable developer block so its prefix survives per-turn
    // changes.
    assert_eq!(system[1]["cache_control"], json!({ "type": "ephemeral" }));
    assert!(system[2].get("cache_control").is_none());
    assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }));
    assert!(body["messages"].as_array().unwrap().len() == 4);
    assert!(anthropic_betas(&request).is_empty());
}

#[test]
fn renders_developer_context_as_system_role_tail_on_supporting_models() {
    let mut request = request();
    request.model.model = "claude-opus-4-8".to_string();
    request.instructions.developer_context = Some("per-turn context".to_string());

    let body = AnthropicEngine::map_request(&request);

    // The stable system prefix is unchanged: no trailing system block.
    let system = body["system"].as_array().unwrap();
    assert_eq!(system.len(), 2);
    assert_eq!(system[1]["cache_control"], json!({ "type": "ephemeral" }));

    // The per-turn context rides a trailing system-role message instead.
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 5);
    let tail = &messages[4];
    assert_eq!(tail["role"], "system");
    assert_eq!(tail["content"][0]["type"], "text");
    assert_eq!(tail["content"][0]["text"], "per-turn context");
    assert!(tail["content"][0].get("cache_control").is_none());

    // Explicit breakpoint on the last stable message block keeps the
    // conversation tier cached while the volatile tail changes; the
    // body-level auto marker is dropped (it stops reading the
    // conversation tier with a trailing system-role message).
    assert_eq!(
        messages[3]["content"][0]["cache_control"],
        json!({ "type": "ephemeral" })
    );
    assert!(body.get("cache_control").is_none());

    assert_eq!(
        anthropic_betas(&request),
        vec![MID_CONVERSATION_SYSTEM_BETA.to_string()]
    );
}

#[test]
fn falls_back_to_system_block_when_transcript_does_not_end_with_user() {
    let mut request = request();
    request.model.model = "claude-opus-4-8".to_string();
    request.instructions.developer_context = Some("per-turn context".to_string());
    request
        .transcript
        .push(TranscriptItem::AssistantMessage(AssistantMessage {
            text: "done".to_string(),
            phase: None,
        }));

    let body = AnthropicEngine::map_request(&request);

    // A system-role message must follow a user message, so the mapping
    // keeps the trailing-system-block rendering for this request.
    let system = body["system"].as_array().unwrap();
    assert_eq!(system.len(), 3);
    assert_eq!(system[2]["text"], "per-turn context");
    assert_eq!(body["cache_control"], json!({ "type": "ephemeral" }));
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.last().unwrap()["role"], "assistant");
}

#[test]
fn caches_system_block_when_developer_slot_is_empty() {
    let mut request = request();
    request.instructions.developer = None;
    request.instructions.developer_context = Some("per-turn context".to_string());

    let body = AnthropicEngine::map_request(&request);

    let system = body["system"].as_array().unwrap();
    assert_eq!(system.len(), 2);
    assert_eq!(system[0]["cache_control"], json!({ "type": "ephemeral" }));
    assert!(system[1].get("cache_control").is_none());
}

#[test]
fn maps_fable_5_request_without_sampling_params() {
    let mut request = request();
    request.model.model = "claude-fable-5".to_string();

    let body = AnthropicEngine::map_request(&request);

    assert_eq!(body["model"], "claude-fable-5");
    // Fable 5 rejects sampling params with a 400 — they must be omitted.
    assert!(body.get("temperature").is_none());
    assert!(body.get("top_p").is_none());
    assert_eq!(body["output_config"]["effort"], "medium");
}

#[test]
fn fable_5_supports_provider_native_tool_search() {
    assert!(anthropic_model_supports_tool_search("claude-fable-5"));
}

#[test]
fn opus_55_and_sonnet_5_use_supported_request_modes() {
    assert!(!anthropic_model_supports_forced_tool_choice(
        "claude-opus-5-5"
    ));
    assert!(!anthropic_model_accepts_sampling_params("claude-opus-5-5"));
    assert!(!anthropic_model_accepts_sampling_params("claude-sonnet-5"));
    assert!(anthropic_model_supports_tool_search("claude-opus-5-5"));
    assert!(anthropic_model_supports_tool_search("claude-sonnet-5"));
    let mut request = request();
    request.model.model = "claude-opus-5-5".into();
    request.tool_choice = ToolChoice::Specific("shell".into());
    let body = AnthropicEngine::map_request(&request);
    assert_eq!(body["tool_choice"]["type"], "auto");
    assert!(body.get("temperature").is_none());
}

#[test]
fn claude_5_5_and_5_6_requests_avoid_rejected_parameters() {
    for model in [
        "claude-opus-5-6",
        "claude-sonnet-5-6",
        "claude-opus-5-5",
        "claude-sonnet-5-5",
    ] {
        assert!(anthropic_model_supports_tool_search(model), "{model}");
        for choice in [ToolChoice::Any, ToolChoice::Specific("shell".into())] {
            let mut request = request();
            request.model.model = model.into();
            request.tool_choice = choice;
            request.output.temperature = Some(0.2);
            request.output.top_p = Some(0.9);
            request.reasoning.enabled = true;
            request.reasoning.level = Some("xhigh".into());

            let body = AnthropicEngine::map_request(&request);

            assert_eq!(body["tool_choice"]["type"], "auto", "{model}");
            assert!(body.get("temperature").is_none(), "{model}");
            assert!(body.get("top_p").is_none(), "{model}");
            assert_eq!(body["output_config"]["effort"], "xhigh", "{model}");
        }
    }
}

#[test]
fn omits_effort_for_haiku_models() {
    let mut request = request();
    request.model.model = "claude-haiku-4-5-20251001".to_string();
    request.reasoning.enabled = true;
    request.reasoning.level = Some("high".to_string());

    let body = AnthropicEngine::map_request(&request);

    // Haiku rejects output_config.effort with a 400 — it must be omitted.
    assert!(body.get("output_config").is_none());
}

#[test]
fn maps_anthropic_provider_native_tool_search_body() {
    let mut request = request();
    request.runtime.tool_search = ToolSearchConfig::provider_native();
    request.runtime.tool_search.provider_variant = ToolSearchProviderVariant::Bm25;

    let body = AnthropicEngine::map_request(&request);

    assert_eq!(body["tools"][0]["type"], "tool_search_tool_bm25_20251119");
    assert_eq!(body["tools"][0]["name"], "tool_search");
    assert!(body["tools"][0].get("defer_loading").is_none());
    assert_eq!(body["tools"][1]["name"], "shell");
    assert_eq!(body["tools"][1]["defer_loading"], true);
    assert_eq!(body["tool_choice"]["type"], "auto");
}

#[test]
fn keeps_explicit_anthropic_tools_when_tool_search_is_default() {
    let body = AnthropicEngine::map_request(&request());

    assert_eq!(body["tools"].as_array().unwrap().len(), 1);
    assert_eq!(body["tools"][0]["name"], "shell");
    assert!(body["tools"][0].get("defer_loading").is_none());
}

#[test]
fn profile_request_snapshot_maps_anthropic_edit_overlay_and_reasoning() {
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
    request.reasoning.level = Some("low".to_string());
    request.runtime.parallel_tool_calls = Some(false);
    request.metadata = json!({
        "modelProfile": {
            "editTool": "edit",
            "schemaPolicy": "standard_required_first",
            "instructionOverlay": "intuitive_context",
            "parallelToolCalls": false
        }
    });

    let body = AnthropicEngine::map_request(&request);

    assert_eq!(
        body["system"][1]["text"],
        request.instructions.developer.unwrap()
    );
    assert_eq!(body["tools"][0]["name"], "edit");
    assert_eq!(
        body["tools"][0]["input_schema"]["required"],
        json!(["path", "old_string", "new_string"])
    );
    assert_eq!(body["output_config"]["effort"], "low");
    assert!(body.get("parallel_tool_calls").is_none());
}

#[test]
fn normalizes_tool_schema_order_for_anthropic_tools() {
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

    let body = AnthropicEngine::map_request(&request);
    let schema = serde_json::to_string(&body["tools"][0]["input_schema"]).unwrap();

    assert!(
        schema.starts_with(r#"{"type":"object","required":["command"],"properties":"#),
        "{schema}"
    );
}

#[test]
fn sanitizes_dotted_tool_names_for_anthropic() {
    let tools = vec![ToolSpec {
        name: "webwright.run_script".to_string(),
        description: "Run a webwright script".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "script": { "type": "string" } },
            "required": ["script"]
        }),
    }];
    let mut request = request();
    request.tools = tools;
    request.tool_choice = ToolChoice::Specific("webwright.run_script".to_string());

    let body = AnthropicEngine::map_request(&request);
    assert_eq!(body["tools"][0]["name"], "webwright__run_script");
    assert_eq!(body["tool_choice"]["name"], "webwright__run_script");
}

#[test]
fn fable_5_1_downgrades_forced_tool_choice_to_auto() {
    let tools = vec![ToolSpec {
        name: "webwright.run_script".to_string(),
        description: "Run a webwright script".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "script": { "type": "string" } },
            "required": ["script"]
        }),
    }];
    let mut request = request();
    request.model.model = "claude-fable-5-1".to_string();
    request.tools = tools;
    request.tool_choice = ToolChoice::Specific("webwright.run_script".to_string());

    let body = AnthropicEngine::map_request(&request);
    assert_eq!(body["tool_choice"]["type"], "auto");
    assert!(body["tool_choice"].get("name").is_none());

    request.tool_choice = ToolChoice::Any;
    let body = AnthropicEngine::map_request(&request);
    assert_eq!(body["tool_choice"]["type"], "auto");

    // Fable 5.2 also downgrades forced tool choice, forwards xhigh effort, omits sampling params, and supports tool search.
    request.model.model = "claude-fable-5-2".to_string();
    request.reasoning = ReasoningConfig {
        enabled: true,
        level: Some("xhigh".to_string()),
    };
    let body = AnthropicEngine::map_request(&request);
    assert_eq!(body["tool_choice"]["type"], "auto");
    assert_eq!(body["output_config"]["effort"], "xhigh");
    assert!(body.get("temperature").is_none());
    assert!(anthropic_model_supports_tool_search("claude-fable-5-2"));

    // Fable 5 keeps the forced form.
    request.model.model = "claude-fable-5".to_string();
    let body = AnthropicEngine::map_request(&request);
    assert_eq!(body["tool_choice"]["type"], "any");
}

#[test]
fn emits_native_server_side_compaction_when_runtime_requests_it() {
    let mut request = request();
    request.runtime.auto_compact_token_limit = Some(900_000);

    let body = AnthropicEngine::map_request(&request);

    let edit = &body["context_management"]["edits"][0];
    assert_eq!(edit["type"], COMPACTION_EDIT_TYPE);
    assert_eq!(edit["trigger"]["type"], "input_tokens");
    assert_eq!(edit["trigger"]["value"], 900_000);
    assert_eq!(anthropic_betas(&request), vec![COMPACTION_BETA.to_string()]);
}

#[test]
fn clamps_compaction_trigger_to_anthropic_minimum() {
    let mut request = request();
    request.runtime.auto_compact_token_limit = Some(10_000);

    let body = AnthropicEngine::map_request(&request);

    assert_eq!(
        body["context_management"]["edits"][0]["trigger"]["value"],
        MIN_COMPACTION_TRIGGER
    );
}

#[test]
fn omits_compaction_when_runtime_has_no_limit() {
    let mut request = request();
    request.runtime.auto_compact_token_limit = None;

    let body = AnthropicEngine::map_request(&request);

    assert!(body.get("context_management").is_none());
    assert!(anthropic_betas(&request).is_empty());
}

#[test]
fn maps_local_context_compaction_and_drops_pre_boundary_history() {
    let mut request = request();
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("old history that must be dropped")),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "old answer".to_string(),
            phase: None,
        }),
        TranscriptItem::ContextCompaction(ContextCompactionRecord {
            summary: "durable state snapshot".to_string(),
            retained_transcript: vec![],
        }),
        TranscriptItem::UserMessage(UserMessage::text("continue after compact")),
    ];

    let body = AnthropicEngine::map_request(&request);
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert_eq!(messages[0]["role"], "user");
    assert!(
        messages[0]["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.contains("durable state snapshot")),
        "{messages:?}"
    );
    assert_eq!(messages[1]["role"], "user");
    assert_eq!(messages[1]["content"][0]["text"], "continue after compact");
    assert!(
        !messages.iter().any(|message| {
            message["content"].as_array().is_some_and(|content| {
                content.iter().any(|part| {
                    part.get("text")
                        .and_then(Value::as_str)
                        .is_some_and(|text| text.contains("old history"))
                })
            })
        }),
        "pre-compaction history must not be replayed: {messages:?}"
    );
}
