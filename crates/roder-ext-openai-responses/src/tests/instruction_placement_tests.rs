use roder_api::catalog::PROVIDER_CODEX;
use serde_json::json;

use crate::dialect::OpenAiDialect;
use crate::request_mapping::{RequestMappingOptions, map_request_with_options};

/// The Codex backend never serves top-level `instructions` from its prompt
/// cache. Codex requests carry the same text as the first input message, so
/// it is part of the cached prefix; the per-turn context stays behind it.
#[test]
fn codex_sends_stable_instructions_as_the_first_developer_message() {
    let mut request = super::request();
    request.model.provider = PROVIDER_CODEX.to_string();
    request.model.model = "gpt-6.2-sol".to_string();
    request.instructions.developer = Some("Prefer spawn_agent.".to_string());
    request.instructions.developer_context = Some("turn one context".to_string());
    let map = |request: &roder_api::inference::AgentInferenceRequest| {
        map_request_with_options(
            request,
            RequestMappingOptions {
                dialect: &OpenAiDialect,
                thread_id: Some("thread-a"),
            },
        )
        .0
    };

    let body = map(&request);
    assert!(body.get("instructions").is_none());
    assert_eq!(
        body["input"][0],
        json!({
            "type": "message",
            "role": "developer",
            "content": [{
                "type": "input_text",
                "text": "be helpful\n\nDeveloper instructions:\nPrefer spawn_agent."
            }]
        })
    );
    assert_eq!(body["input"][1]["role"], "developer");
    assert_eq!(
        body["input"][1]["content"][0]["text"],
        "Developer context (this turn):\nturn one context"
    );
    assert_eq!(body["input"][2]["role"], "user");
    assert_eq!(body["prompt_cache_key"], "cache-key");

    // A new turn's context leaves the instruction message byte-identical.
    request.instructions.developer_context = Some("turn two context".to_string());
    assert_eq!(map(&request)["input"][0], body["input"][0]);

    // Other OpenAI-dialect providers keep the top-level field, with the same text.
    request.model.provider = "openai".to_string();
    let openai = map(&request);
    assert_eq!(
        openai["instructions"],
        body["input"][0]["content"][0]["text"]
    );
    assert!(
        openai["input"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["role"] != "developer")
    );
}
