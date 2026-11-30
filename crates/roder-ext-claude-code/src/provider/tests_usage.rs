use std::collections::HashMap;
use std::sync::Arc;

use claude_code_sdk_rust::{MessageResponse, StreamEvent};
use roder_api::inference::{InferenceEvent, TokenUsage};
use serde_json::{Value, json};

use super::stream::{LastRequestUsage, usage_from_response};
use super::tests::{
    FakeRunner, assistant_complete, collect_events, rendered_text, request, turn_complete,
};
use super::{ClaudeCodeConfig, ClaudeCodeEngine};

fn response_with_usage(usage: Option<HashMap<String, Value>>) -> MessageResponse {
    MessageResponse {
        content: String::new(),
        blocks: Vec::new(),
        model: "sonnet".to_string(),
        stop_reason: Some("end_turn".to_string()),
        session_id: "session".to_string(),
        usage,
    }
}

#[tokio::test]
async fn turn_usage_reports_the_last_request_as_context() {
    fn usage(input: u64, created: u64, read: u64, output: u64) -> Option<HashMap<String, Value>> {
        Some(HashMap::from([
            ("input_tokens".to_string(), json!(input)),
            ("cache_creation_input_tokens".to_string(), json!(created)),
            ("cache_read_input_tokens".to_string(), json!(read)),
            ("output_tokens".to_string(), json!(output)),
            (
                "cache_creation".to_string(),
                json!({"ephemeral_5m_input_tokens": 0, "ephemeral_1h_input_tokens": created}),
            ),
        ]))
    }
    fn message(usage: Option<HashMap<String, Value>>) -> MessageResponse {
        MessageResponse {
            content: String::new(),
            blocks: Vec::new(),
            model: String::new(),
            stop_reason: None,
            session_id: "session".to_string(),
            usage,
        }
    }
    // Shapes captured from `claude -p --output-format stream-json`: two
    // requests (a tool call, then the answer), then the turn result whose
    // usage sums both.
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                StreamEvent::Complete(message(usage(2, 32_042, 11_811, 16))),
                StreamEvent::Complete(message(usage(2, 166, 43_853, 2))),
                StreamEvent::Complete(message(usage(2, 166, 43_853, 138))),
                StreamEvent::TurnComplete(message(usage(4, 32_208, 55_664, 154))),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    let usages = events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::Usage(usage) => Some(usage.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    let turn = usages.last().unwrap();
    assert_eq!(turn.prompt_tokens, 87_876);
    assert_eq!(turn.completion_tokens, 154);
    assert_eq!(turn.context_tokens, Some(44_021 + 138));
    assert_eq!(turn.context_window_tokens(), 44_159);
    assert!(
        usages[..usages.len() - 1]
            .iter()
            .all(|usage| usage.context_tokens.is_none())
    );
}

#[test]
fn last_request_usage_keeps_the_latest_prompt_and_output() {
    let mut last = LastRequestUsage::default();
    assert_eq!(last.context_tokens(), None);
    // Request 1: assistant message, then a message_delta without prompt counts.
    last.observe(&TokenUsage::new(43_855, 16, 43_871));
    last.observe(&TokenUsage::new(0, 30, 30));
    assert_eq!(last.context_tokens(), Some(43_885));
    // Request 2 replaces request 1 rather than adding to it.
    last.observe(&TokenUsage::new(44_021, 2, 44_023));
    last.observe(&TokenUsage::new(44_021, 138, 44_159));
    assert_eq!(last.context_tokens(), Some(44_159));
}

#[test]
fn usage_parser_reports_cached_prompt_tokens_as_subset() {
    let usage = HashMap::from([
        ("input_tokens".to_string(), json!(123)),
        ("cache_creation_input_tokens".to_string(), json!(7)),
        ("cache_read_input_tokens".to_string(), json!(11)),
        ("output_tokens".to_string(), json!(13)),
    ]);
    let usage = usage_from_response(&response_with_usage(Some(usage))).unwrap();
    assert_eq!(usage.prompt_tokens, 141);
    assert_eq!(usage.cached_prompt_tokens, 11);
    assert_eq!(usage.cache_creation_prompt_tokens, 7);
    assert_eq!(usage.completion_tokens, 13);
    assert_eq!(usage.total_tokens, 154);
}

#[test]
fn usage_parser_includes_cache_only_input_tokens_in_prompt_total() {
    let usage = HashMap::from([
        ("cache_creation_input_tokens".to_string(), json!(7)),
        ("cache_read_input_tokens".to_string(), json!(11)),
        ("output_tokens".to_string(), json!(13)),
    ]);
    let usage = usage_from_response(&response_with_usage(Some(usage))).unwrap();
    assert_eq!(usage.prompt_tokens, 18);
    assert_eq!(usage.cached_prompt_tokens, 11);
    assert_eq!(usage.cache_creation_prompt_tokens, 7);
    assert_eq!(usage.completion_tokens, 13);
    assert_eq!(usage.total_tokens, 31);
}

#[test]
fn usage_parser_accepts_output_only_delta_usage() {
    let response = response_with_usage(Some(HashMap::from([(
        "output_tokens".to_string(),
        json!(42),
    )])));
    let usage = usage_from_response(&response).unwrap();
    assert_eq!(usage.prompt_tokens, 0);
    assert_eq!(usage.completion_tokens, 42);
    assert_eq!(usage.total_tokens, 42);
}

#[test]
fn usage_parser_accepts_nested_camel_case_model_usage() {
    let response = response_with_usage(Some(HashMap::from([(
        "modelUsage".to_string(),
        json!({
            "inputTokens": "100",
            "cacheReadInputTokens": 25.0,
            "outputTokens": 7,
        }),
    )])));
    let usage = usage_from_response(&response).unwrap();
    assert_eq!(usage.prompt_tokens, 125);
    assert_eq!(usage.cached_prompt_tokens, 25);
    assert_eq!(usage.completion_tokens, 7);
    assert_eq!(usage.total_tokens, 132);
}

#[tokio::test]
async fn provider_keeps_partial_text_and_uses_later_usage_completion() {
    let mut usage = HashMap::new();
    usage.insert("input_tokens".to_string(), json!(4));
    usage.insert("cache_read_input_tokens".to_string(), json!(6));
    usage.insert("output_tokens".to_string(), json!(8));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                StreamEvent::ContentChunk("one ".to_string()),
                StreamEvent::ContentChunk("two".to_string()),
                StreamEvent::Complete(MessageResponse {
                    content: String::new(),
                    blocks: Vec::new(),
                    model: String::new(),
                    stop_reason: Some("end_turn".to_string()),
                    session_id: "session-usage".to_string(),
                    usage: Some(usage),
                }),
                StreamEvent::ContentChunk("one two".to_string()),
                assistant_complete("one two", "sonnet", Some("end_turn"), "session-final"),
                turn_complete("session-final"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert_eq!(rendered_text(&events), "one two");
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::Usage(usage) if usage.prompt_tokens == 10 && usage.completion_tokens == 8
    )));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEvent::Completed(_)))
    );
}
