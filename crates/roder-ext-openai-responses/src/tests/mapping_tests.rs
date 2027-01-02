use roder_api::catalog::{
    PROVIDER_FIREWORKS, PROVIDER_OPENROUTER, PROVIDER_SUPERGROK, PROVIDER_XAI, REASONING_MAX,
    REASONING_ULTRA,
};
use roder_api::inference::{HostedWebSearchConfig, ToolSearchConfig};
use roder_api::transcript::{InputImage, TranscriptItem, UserMessage};
use serde_json::json;

use crate::dialect::{
    FireworksDialect, OpenAiDialect, OpenRouterDialect, ResponsesDialect, XaiDialect,
};
use crate::engine::OpenAiResponsesEngine;
use crate::provider_errors::{fireworks_error_message, openrouter_error_message};
use crate::request_mapping::{RequestMappingOptions, map_request_with_options};
use crate::tool_definitions::openai_model_supports_tool_search;

#[test]
fn maps_openai_provider_native_tool_search_body() {
    let mut request = super::request();
    request.model.model = "gpt-5.4".to_string();
    request.runtime.tool_search = ToolSearchConfig::provider_native();

    let body = OpenAiResponsesEngine::map_request(&request);

    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["name"], "echo");
    assert_eq!(body["tools"][0]["defer_loading"], true);
    assert_eq!(body["tools"][1]["type"], "tool_search");
    assert_eq!(body["tools"][1]["execution"], "client");
    assert_eq!(body["tools"][1]["parameters"]["required"], json!(["query"]));
    assert_eq!(body["tool_choice"], "auto");
}

#[test]
fn gpt_6_supports_provider_native_tool_search() {
    for model in [
        "gpt-6.3-astra",
        "gpt-6-sol",
        "gpt-6-luna",
        "gpt-6.1-terra",
        "gpt-6.1-sol",
    ] {
        assert!(openai_model_supports_tool_search(model));
    }
    assert!(!openai_model_supports_tool_search("gpt-60-sol"));
}

#[test]
fn keeps_explicit_openai_tools_for_unsupported_tool_search_model() {
    let mut request = super::request();
    request.model.model = "gpt-5.3".to_string();
    request.runtime.tool_search = ToolSearchConfig::provider_native();

    let body = OpenAiResponsesEngine::map_request(&request);

    assert_eq!(body["tools"].as_array().unwrap().len(), 1);
    assert!(body["tools"][0].get("defer_loading").is_none());
}

#[test]
fn maps_fireworks_request_without_openai_only_state_fields() {
    let mut request = super::request();
    request.model.provider = PROVIDER_FIREWORKS.to_string();
    request.model.model = "accounts/fireworks/models/qwen3-235b-a22b".to_string();

    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &FireworksDialect,
            thread_id: Some("thread-a"),
        },
    );

    assert_eq!(body["model"], "accounts/fireworks/models/qwen3-235b-a22b");
    assert_eq!(body["store"], false);
    assert_eq!(body["stream"], true);
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tool_choice"], "auto");
    assert!(body.get("instructions").is_none());
    assert_eq!(body["input"][0]["role"], "system");
    assert_eq!(body["input"][0]["content"][0]["text"], "be helpful");
    assert!(body.get("include").is_none());
    assert!(body.get("reasoning").is_none());
    assert!(body.get("prompt_cache_key").is_none());
    assert!(body.get("context_management").is_none());
    assert!(body.get("previous_response_id").is_none());
}

#[test]
fn reasoning_off_is_said_to_models_that_accept_none() {
    let mut request = super::request();
    request.reasoning = roder_api::inference::ReasoningConfig::default();

    for (provider, model, expected) in [
        ("codex", "gpt-6-luna", json!({ "effort": "none" })),
        ("openai", "gpt-6-luna", json!({ "effort": "none" })),
        // No "none" in the catalog, or not in the catalog: leave it out.
        ("codex", "gpt-6.3-astra", json!(null)),
        ("my-proxy", "gpt-6-luna", json!(null)),
    ] {
        request.model.provider = provider.to_string();
        request.model.model = model.to_string();
        let body = OpenAiResponsesEngine::map_request(&request);
        assert_eq!(body["reasoning"], expected, "{provider}/{model}");
    }
}

#[test]
fn maps_responses_request_options_and_input_items() {
    let body = OpenAiResponsesEngine::map_request(&super::request());
    assert_eq!(body["model"], "gpt-5.5");
    assert_eq!(body["store"], false);
    assert_eq!(body["stream"], true);
    assert_eq!(body["instructions"], "be helpful");
    assert_eq!(body["max_output_tokens"], 200);
    assert!((body["temperature"].as_f64().unwrap() - 0.2).abs() < 1e-6);
    assert_eq!(body["reasoning"]["effort"], "medium");
    assert_eq!(body["reasoning"]["summary"], "auto");
    assert_eq!(body["include"][0], "reasoning.encrypted_content");
    assert_eq!(body["prompt_cache_key"], "cache-key");
    assert_eq!(
        body["context_management"][0],
        json!({ "type": "compaction", "compact_threshold": 200_000 })
    );
    assert_eq!(body["text"]["format"]["type"], "json_object");
    assert_eq!(body["tools"][0]["name"], "echo");
    assert_eq!(body["tool_choice"], "auto");
    assert_eq!(body["parallel_tool_calls"], true);
    assert_eq!(body["input"][0]["role"], "user");
    assert_eq!(body["input"][1]["role"], "assistant");
    assert_eq!(body["input"][1]["phase"], "final_answer");
}

#[test]
fn maps_developer_and_ultra_policy_into_openai_instructions() {
    let mut request = super::request();
    request.instructions.developer = Some(
        "Proactive multi-agent delegation is active.\n\nAgent-control workflow:\n- spawn_agent"
            .to_string(),
    );
    request.instructions.developer_context = Some("Per-turn identity for /root/lead".to_string());

    let body = OpenAiResponsesEngine::map_request(&request);
    let instructions = body["instructions"].as_str().expect("instructions");
    assert!(instructions.contains("be helpful"));
    assert!(instructions.contains("Developer instructions:"));
    assert!(instructions.contains("Proactive multi-agent delegation is active"));
    assert!(instructions.contains("spawn_agent"));
    assert!(!instructions.contains("Per-turn identity"));
    assert_eq!(body["input"][0]["role"], "system");
    assert_eq!(
        body["input"][0]["content"][0]["text"],
        "Developer context (this turn):\nPer-turn identity for /root/lead"
    );
    assert_eq!(body["input"][1]["role"], "user");
}

#[test]
fn xai_and_supergrok_mapping_includes_developer_ultra_policy() {
    let mut request = super::request();
    request.model.provider = PROVIDER_SUPERGROK.to_string();
    request.model.model = "grok-4.6".to_string();
    request.instructions.developer = Some(
        "Proactive multi-agent delegation is active. Prefer spawn_agent for parallel work."
            .to_string(),
    );
    request.instructions.developer_context = Some("child path /root/probe".to_string());

    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &XaiDialect,
            thread_id: Some("thread-ultra"),
        },
    );

    let instructions = body["instructions"].as_str().expect("xai instructions");
    assert!(instructions.contains("be helpful"));
    assert!(instructions.contains("Developer instructions:"));
    assert!(instructions.contains("Proactive multi-agent delegation is active"));
    assert!(instructions.contains("spawn_agent"));
    assert!(!instructions.contains("child path /root/probe"));
    assert_eq!(
        body["input"][0]["content"][0]["text"],
        "Developer context (this turn):\nchild path /root/probe"
    );
}

#[test]
fn maps_parallel_tool_calls_and_ultra_reasoning() {
    let mut request = super::request();
    request.runtime.parallel_tool_calls = Some(false);
    request.reasoning.level = Some(REASONING_ULTRA.to_string());

    let body = OpenAiResponsesEngine::map_request(&request);

    assert_eq!(body["parallel_tool_calls"], false);
    assert_eq!(body["reasoning"]["effort"], REASONING_MAX);
    assert_eq!(request.reasoning.level.as_deref(), Some(REASONING_ULTRA));
}

#[test]
fn maps_apply_patch_freeform_and_function_fallback() {
    let mut request = super::request();
    request.tools = vec![roder_api::tools::ToolSpec {
        name: "apply_patch".to_string(),
        description: "Apply a patch".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "patch": { "type": "string" } },
            "required": ["patch"],
            "additionalProperties": false
        }),
    }];
    let body = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(body["tools"][0]["type"], "custom");
    assert_eq!(body["tools"][0]["name"], "apply_patch");
    assert!(body["tools"][0].get("parameters").is_none());

    request.model.model = "gpt-4.1".to_string();
    let body = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(body["tools"][0]["type"], "function");
    assert_eq!(body["tools"][0]["parameters"]["required"][0], "patch");
}

#[test]
fn xai_mapping_handles_images_by_model_capability() {
    let mut request = super::request();
    request.model.provider = PROVIDER_SUPERGROK.to_string();
    request.transcript = vec![TranscriptItem::UserMessage(UserMessage::with_images(
        "what is shown?",
        vec![InputImage {
            image_url: "data:image/png;base64,YWJj".to_string(),
        }],
    ))];

    request.model.model = "grok-composer-2.5-fast".to_string();
    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &XaiDialect,
            thread_id: None,
        },
    );
    assert_eq!(body["input"][0]["content"].as_array().unwrap().len(), 1);

    request.model.model = "grok-4.3".to_string();
    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &XaiDialect,
            thread_id: None,
        },
    );
    assert_eq!(body["input"][0]["content"][1]["type"], "input_image");
    assert_eq!(
        body["input"][0]["content"][1]["image_url"],
        "data:image/png;base64,YWJj"
    );
}

#[test]
fn normalizes_tool_schema_and_unsafe_tool_names() {
    let mut request = super::request();
    request.tools = vec![
        roder_api::tools::ToolSpec {
            name: "memory.save".to_string(),
            description: "save memory entry".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "entry": { "type": "string" } },
                "additionalProperties": false,
                "required": ["entry"]
            }),
        },
        roder_api::tools::ToolSpec {
            name: "memory.query".to_string(),
            description: "query memory".to_string(),
            parameters: json!({ "type": "object" }),
        },
    ];
    request.tool_choice = roder_api::tools::ToolChoice::Specific("memory.save".to_string());

    let body = OpenAiResponsesEngine::map_request(&request);
    let schema = serde_json::to_string(&body["tools"][0]["parameters"]).unwrap();
    assert!(
        schema.starts_with(r#"{"type":"object","required":["entry"],"properties":"#),
        "{schema}"
    );
    assert_eq!(body["tools"][0]["name"], "memory_save");
    assert_eq!(body["tools"][1]["name"], "memory_query");
    assert_eq!(body["tool_choice"]["name"], "memory_save");
}

#[test]
fn maps_hosted_web_search_with_and_without_function_tools() {
    let mut request = super::request();
    request.runtime.hosted_web_search = HostedWebSearchConfig::cached();
    let body = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(body["tools"][0]["type"], "web_search");
    assert_eq!(body["tools"][0]["external_web_access"], false);
    assert_eq!(body["tools"][1]["name"], "echo");

    request.tools.clear();
    request.tool_choice = roder_api::tools::ToolChoice::None;
    request.runtime.hosted_web_search = HostedWebSearchConfig::live();
    let body = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(body["tools"].as_array().unwrap().len(), 1);
    assert_eq!(body["tools"][0]["external_web_access"], true);
    assert_eq!(body["tool_choice"], "auto");
}

#[test]
fn xai_mapping_uses_thread_cache_key_and_omits_encrypted_reasoning() {
    let mut request = super::request();
    request.model.provider = PROVIDER_XAI.to_string();
    request.model.model = "grok-4.3".to_string();
    request.runtime.prompt_cache_key = Some("openai-cache".to_string());
    request.runtime.hosted_web_search = HostedWebSearchConfig::cached();

    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &XaiDialect,
            thread_id: Some("thread-123"),
        },
    );

    assert_eq!(body["prompt_cache_key"], "thread-123");
    assert_eq!(body["reasoning"], json!({ "effort": "medium" }));
    assert!(body.get("include").is_none());
    let ws = body["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["type"] == "web_search")
        .unwrap();
    assert!(ws.get("external_web_access").is_none());

    request.model.model = "grok-4.20-0309-non-reasoning".to_string();
    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &XaiDialect,
            thread_id: Some("thread-123"),
        },
    );
    assert!(body.get("reasoning").is_none());
}

#[test]
fn xai_mapping_sends_effort_for_every_catalog_model_that_supports_it() {
    for (provider, model, supported) in [
        (PROVIDER_XAI, "grok-4.7", true),
        (PROVIDER_XAI, "grok-4.6", true),
        (PROVIDER_XAI, "grok-4.3", true),
        (PROVIDER_XAI, "grok-4.20-multi-agent-0309", true),
        (PROVIDER_XAI, "grok-4.20-0309-reasoning", true),
        (PROVIDER_XAI, "grok-4.20-0309-non-reasoning", false),
        (PROVIDER_SUPERGROK, "grok-4.7", true),
        (PROVIDER_SUPERGROK, "grok-4.6", true),
        (PROVIDER_SUPERGROK, "grok-composer-2.5-fast", false),
        (PROVIDER_SUPERGROK, "grok-4.3", true),
        (PROVIDER_SUPERGROK, "grok-4.20-multi-agent-0309", true),
        (PROVIDER_SUPERGROK, "grok-4.20-0309-reasoning", true),
        (PROVIDER_SUPERGROK, "grok-4.20-0309-non-reasoning", false),
    ] {
        for effort in ["low", "medium", "high", "xhigh"] {
            let mut request = super::request();
            request.model.provider = provider.to_string();
            request.model.model = model.to_string();
            request.reasoning.level = Some(effort.to_string());
            let (body, _) = map_request_with_options(
                &request,
                RequestMappingOptions {
                    dialect: &XaiDialect,
                    thread_id: None,
                },
            );
            if supported {
                assert_eq!(body["reasoning"]["effort"], effort, "{provider}/{model}");
            } else {
                assert!(body.get("reasoning").is_none(), "{provider}/{model}");
            }
        }
    }
}

#[test]
fn openrouter_mapping_pins_sessions_and_folds_instructions() {
    let mut request = super::request();
    request.model.provider = PROVIDER_OPENROUTER.to_string();
    request.model.model = "x-ai/grok-4.6".to_string();
    request.runtime.prompt_cache_key = None;
    request.instructions.developer =
        Some("Proactive multi-agent delegation is active.".to_string());

    let options = RequestMappingOptions {
        dialect: &OpenRouterDialect,
        thread_id: Some("run-1"),
    };
    let (body, _) = map_request_with_options(&request, options);
    assert_eq!(body["model"], "x-ai/grok-4.6");
    assert_eq!(body["reasoning"], json!({ "effort": "medium" }));
    assert_eq!(body["prompt_cache_key"], "run-1");
    assert_eq!(body["session_id"], "run-1");
    assert!(body.get("instructions").is_none());
    assert_eq!(body["input"][0]["role"], "system");
    assert!(body.get("include").is_none());

    request.runtime.prompt_cache_key = Some("k".repeat(300));
    let body = map_request_with_options(&request, options).0;
    assert_eq!(body["session_id"].as_str().unwrap().len(), 256);

    let openai = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &OpenAiDialect,
            thread_id: Some("run-1"),
        },
    )
    .0;
    assert!(openai.get("session_id").is_none());
}

#[test]
fn sends_service_tier_only_to_openai_and_openrouter_when_requested() {
    let mut request = super::request();
    let body = map_request_with_options(&request, RequestMappingOptions::default()).0;
    assert!(body.get("service_tier").is_none());

    request.runtime.service_tier = Some("priority".to_string());
    assert_eq!(
        map_request_with_options(&request, RequestMappingOptions::default()).0["service_tier"],
        json!("priority")
    );
    assert_eq!(
        map_request_with_options(
            &request,
            RequestMappingOptions {
                dialect: &OpenRouterDialect,
                thread_id: None,
            },
        )
        .0["service_tier"],
        json!("priority")
    );

    let blocked: [&dyn ResponsesDialect; 2] = [&XaiDialect, &FireworksDialect];
    for dialect in blocked {
        let body = map_request_with_options(
            &request,
            RequestMappingOptions {
                dialect,
                thread_id: None,
            },
        )
        .0;
        assert!(
            body.get("service_tier").is_none(),
            "{dialect:?} must not receive service_tier"
        );
    }
}

#[test]
fn provider_error_messages_explain_common_boundaries() {
    assert!(
        openrouter_error_message("OpenAI Responses error 401 Unauthorized: invalid key")
            .contains("OPENROUTER_API_KEY")
    );
    assert!(
        openrouter_error_message("OpenAI Responses error 402: insufficient credits")
            .contains("credits or quota")
    );
    assert!(
        openrouter_error_message("OpenAI Responses error 400: unsupported parameter")
            .contains("rejected a request parameter")
    );
    assert!(
        openrouter_error_message("OpenAI Responses error 400: context length limit exceeded")
            .contains("context length exceeded")
    );

    assert!(
        fireworks_error_message("OpenAI Responses error 401 Unauthorized: invalid key")
            .contains("FIREWORKS_API_KEY")
    );
    assert!(
        fireworks_error_message("OpenAI Responses error 402: payment required")
            .contains("billing or quota")
    );
    assert!(
        fireworks_error_message("OpenAI Responses error 404: model is not deployed")
            .contains("model unavailable")
    );
    assert!(
        fireworks_error_message("OpenAI Responses error 429: capacity exceeded")
            .contains("rate limit or capacity")
    );
}

#[test]
fn function_tools_default_to_non_strict_and_tool_choice_any_maps_to_required() {
    let mut request = super::request();
    request.tool_choice = roder_api::tools::ToolChoice::Any;
    request.tools.push(roder_api::tools::ToolSpec {
        name: "apply_patch".to_string(),
        description: "patch".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "patch": { "type": "string" } },
            "required": ["patch"],
            "additionalProperties": false
        }),
    });
    request.runtime.hosted_web_search = HostedWebSearchConfig::cached();

    let body = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(body["tool_choice"], "required");
    let tools = body["tools"].as_array().unwrap();
    for tool in tools {
        if tool["type"] == "function" {
            assert_eq!(tool["strict"], false);
        } else {
            assert!(tool.get("strict").is_none());
        }
    }
}

#[test]
fn openai_dialect_always_includes_encrypted_reasoning_and_forwards_cache_retention() {
    let mut request = super::request();
    request.reasoning.enabled = false;
    request.runtime.prompt_cache_key = None;
    request.runtime.prompt_cache_retention = Some("24h".to_string());

    let (body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &OpenAiDialect,
            thread_id: Some("thread-fallback"),
        },
    );
    assert_eq!(body["include"], json!(["reasoning.encrypted_content"]));
    assert_eq!(body["prompt_cache_key"], "thread-fallback");
    assert_eq!(body["prompt_cache_retention"], "24h");

    request.model.provider = roder_api::catalog::PROVIDER_CODEX.to_string();
    let (codex_body, _) = map_request_with_options(
        &request,
        RequestMappingOptions {
            dialect: &OpenAiDialect,
            thread_id: Some("thread-codex"),
        },
    );
    assert!(codex_body.get("prompt_cache_retention").is_none());
}

#[test]
fn normalize_stream_turn_body_moves_instructions_for_codex_and_gpt6_2_plus() {
    use crate::engine::{is_gpt6_2_or_newer, normalize_stream_turn_body};

    assert!(is_gpt6_2_or_newer("gpt-6.2-sol"));
    assert!(is_gpt6_2_or_newer("openai/gpt-6.3"));
    assert!(is_gpt6_2_or_newer("gpt-7-preview"));
    assert!(!is_gpt6_2_or_newer("gpt-6-luna"));
    assert!(!is_gpt6_2_or_newer("gpt-6.1-sol"));

    let mut req = super::request();
    req.runtime.prompt_cache_retention = Some("24h".to_string());
    let mut codex_body = OpenAiResponsesEngine::map_request(&req);
    normalize_stream_turn_body(true, &req, &mut codex_body);
    assert!(codex_body.get("instructions").is_none());
    assert_eq!(codex_body["input"][0]["role"], "developer");
    assert_eq!(codex_body["input"][0]["content"][0]["text"], "be helpful");
    assert_eq!(codex_body["text"]["verbosity"], "low");
    assert!(codex_body.get("max_output_tokens").is_none());
    assert!(codex_body.get("temperature").is_none());
    assert!(codex_body.get("top_p").is_none());
    assert!(codex_body.get("prompt_cache_retention").is_none());

    req.model.model = "gpt-6.2-sol".to_string();
    let mut gpt62_body = OpenAiResponsesEngine::map_request(&req);
    normalize_stream_turn_body(false, &req, &mut gpt62_body);
    assert!(gpt62_body.get("instructions").is_none());
    assert_eq!(gpt62_body["input"][0]["role"], "developer");
    assert_eq!(gpt62_body["max_output_tokens"], 200);
}
