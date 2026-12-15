use roder_api::inference::{InferenceEvent, ModelSelection};
use roder_api::transcript::{ToolResultRecord, TranscriptItem};
use serde_json::json;

use crate::engine::OpenAiResponsesEngine;
use crate::response_events::{ResponsesStreamState, SseEvent, events_from_sse_event};
use crate::response_websocket::{LastResponse, incremental_request};

#[test]
fn persistent_codex_uses_client_budget_not_hosted_clock() {
    let mut request = super::request();
    request.model = ModelSelection::roder("codex", "gpt-6.3-astra");
    request.reasoning.level = Some("persistent".into());
    request.runtime.service_tier = Some("priority".into());
    let mut body = OpenAiResponsesEngine::map_request(&request);
    OpenAiResponsesEngine::new(None)
        .with_service_tier(Some("ultrafast".into()))
        .apply_service_tier(&mut body);
    assert_eq!(body["reasoning"]["effort"], "disabled");
    assert!(body["reasoning"].get("experimental").is_none());
    assert!(body.get("service_tier").is_none());
    assert_eq!(body["tools"].as_array().unwrap().len(), 1);
}

#[test]
fn persistent_round_trip_preserves_hosted_items_in_order() {
    let mut request = super::request();
    request.model = ModelSelection::roder("openai", "gpt-6.3-astra");
    request.reasoning.level = Some("persistent".into());
    request.runtime.service_tier = Some("priority".into());
    request.tools.clear();
    request.tool_choice = roder_api::tools::ToolChoice::None;
    let first = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(
        first["reasoning"],
        json!({"experimental":{"persistent":{"deadline":"24h"}}})
    );
    assert_eq!(first["tools"], json!([{"type":"clock"}]));
    assert_eq!(first["tool_choice"], "auto");
    assert_eq!(first["include"], json!(["reasoning.encrypted_content"]));
    assert!(first.get("service_tier").is_none());
    let items = vec![
        json!({"type":"reasoning_deadline","id":"rd","deadline":"2026-12-08T14:00:00Z","reason":"activated"}),
        json!({"type":"current_time_reminder","id":"tm","current_time":"2026-12-07T14:00:00Z"}),
        json!({"type":"reasoning","id":"rs","encrypted_content":"opaque","summary":[]}),
        json!({"type":"clock_call","id":"cc","call_id":"c"}),
        json!({"type":"clock_call_output","id":"co","call_id":"c","output":"2026-12-07T14:20:00Z"}),
    ];
    let mut state = ResponsesStreamState::default();
    for item in &items {
        let events = events_from_sse_event(
            &SseEvent {
                event: None,
                data: json!({"type":"response.output_item.done","item":item}),
            },
            &mut state,
        );
        assert_eq!(
            events,
            vec![InferenceEvent::OutputItemCompleted(item.clone())]
        );
        request
            .transcript
            .push(TranscriptItem::ProviderMetadata(json!({"output":[item]})));
    }
    request
        .transcript
        .push(TranscriptItem::ProviderMetadata(json!({"output":items})));
    let next = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(next["reasoning"], first["reasoning"]);
    assert_eq!(next["tools"], first["tools"]);
    let mut expected = first["input"].as_array().unwrap().clone();
    expected.extend(items);
    assert_eq!(next["input"], json!(expected));
    request.reasoning.level = Some("medium".into());
    let ordinary = OpenAiResponsesEngine::map_request(&request);
    assert!(
        !ordinary["input"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| matches!(
                item["type"].as_str(),
                Some(
                    "clock_call"
                        | "clock_call_output"
                        | "reasoning_deadline"
                        | "current_time_reminder"
                )
            ))
    );
}

#[test]
fn persistent_tool_result_continues_on_socket_and_replays_after_reconnect() {
    let mut request = super::request();
    request.model = ModelSelection::roder("openai", "gpt-6.3-astra");
    request.reasoning.level = Some("persistent".into());
    let first = OpenAiResponsesEngine::map_request(&request);
    assert_eq!(first["tools"].as_array().unwrap().len(), 2);
    let output = vec![
        json!({"type":"reasoning_deadline","id":"rd","deadline":"2026-12-08T14:00:00Z","reason":"activated"}),
        json!({"type":"message","id":"msg","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Checking."}]}),
        json!({"type":"function_call","id":"fc","call_id":"call","name":"echo","arguments":"{}"}),
    ];
    request
        .transcript
        .push(TranscriptItem::ProviderMetadata(json!({"output":output})));
    request
        .transcript
        .push(TranscriptItem::ToolResult(ToolResultRecord {
            id: "call".into(),
            name: Some("echo".into()),
            result: "done".into(),
            display_payload: None,
            is_error: false,
        }));
    let next = OpenAiResponsesEngine::map_request(&request);
    let last = LastResponse {
        request: first,
        output,
        id: "response_1".into(),
    };
    let delta = incremental_request(&next, Some(&last));
    assert_eq!(delta["previous_response_id"], "response_1");
    assert_eq!(
        delta["input"],
        json!([{"type":"function_call_output","call_id":"call","output":"done"}])
    );
    let full = incremental_request(&next, None);
    assert!(full.get("previous_response_id").is_none());
    assert_eq!(full["input"], next["input"]);
    assert_eq!(full["reasoning"], last.request["reasoning"]);
    assert_eq!(full["tools"], last.request["tools"]);
}

#[test]
fn persistent_is_opt_in_and_model_scoped() {
    let mut request = super::request();
    for (provider, model, effort) in [
        ("openai", "gpt-6.2-sol", "persistent"),
        ("openrouter", "gpt-6.3-astra", "persistent"),
        ("openai", "gpt-6.3-astra", "medium"),
    ] {
        request.model = ModelSelection::roder(provider, model);
        request.reasoning.level = Some(effort.into());
        let body = OpenAiResponsesEngine::map_request(&request);
        assert!(body["reasoning"].get("experimental").is_none());
        assert_ne!(body["reasoning"]["effort"], "persistent");
        assert!(
            body["tools"]
                .as_array()
                .unwrap()
                .iter()
                .all(|tool| tool["type"] != "clock")
        );
    }
}

#[test]
fn persistent_deadline_is_terminal_not_a_tool_continuation() {
    for kind in ["response.incomplete", "response.done"] {
        let mut state = ResponsesStreamState::default();
        let events = events_from_sse_event(
            &SseEvent {
                event: None,
                data: json!({"type":kind,"response":{"status":"incomplete",
                "incomplete_details":{"reason":"reasoning_deadline_exceeded"}}}),
            },
            &mut state,
        );
        assert!(state.terminal && !state.successful);
        assert!(
            matches!(events.as_slice(), [InferenceEvent::Failed(f)] if f.message.contains("reasoning_deadline_exceeded"))
        );
    }
}
