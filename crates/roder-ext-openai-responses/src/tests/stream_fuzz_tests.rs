//! Deterministic randomized property/fuzz tests for the Responses SSE stream
//! event accumulator (`ResponsesStreamState`).

use std::collections::HashSet;

use roder_api::inference::InferenceEvent;
use roder_api::sse::SseDecoder;
use serde_json::{Value, json};

use crate::response_events::{
    ResponsesStreamState, SseEvent, events_from_sse_event, sse_event_from_frame,
};

struct Rng(u64);

impl Rng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn pick<'a, T>(&mut self, slice: &'a [T]) -> &'a T {
        &slice[self.range(slice.len())]
    }
}

#[test]
fn randomized_responses_sse_streams_maintain_invariants_without_panicking() {
    const SAMPLES: &[&str] = &[
        "hello ",
        "café ",
        "日本語",
        "🦀🚀",
        "{\"a\":1}",
        "",
        "line1\nline2",
    ];
    const PHASES: &[&str] = &["commentary", "final_answer", ""];

    let mut rng = Rng(0x5EED_CAFE_1234_5678);
    for case in 0..256 {
        let mut state = ResponsesStreamState::default();
        let mut seen_tool_completed = HashSet::new();
        let mut seen_hosted_started = HashSet::new();
        let mut seen_hosted_completed = HashSet::new();
        let mut seen_output_items = HashSet::new();
        let mut expected_deltas = String::new();
        let mut protocol_failed = false;

        let step_count = 5 + rng.range(35);
        for step in 0..step_count {
            let kind = rng.range(13);
            let event = match kind {
                0 => SseEvent {
                    event: Some("response.created".into()),
                    data: json!({"type": "response.created", "response": {"id": format!("resp_{case}")}}),
                },
                1 => {
                    let phase = *rng.pick(PHASES);
                    let id = format!("msg_{}", rng.range(4));
                    SseEvent {
                        event: Some("response.output_item.added".into()),
                        data: json!({
                            "type": "response.output_item.added",
                            "item": {"id": id, "type": "message", "role": "assistant", "phase": phase}
                        }),
                    }
                }
                2 => {
                    let text = *rng.pick(SAMPLES);
                    let id = format!("msg_{}", rng.range(4));
                    if !state.terminal {
                        expected_deltas.push_str(text);
                    }
                    SseEvent {
                        event: Some("response.output_text.delta".into()),
                        data: json!({"type": "response.output_text.delta", "item_id": id, "delta": text}),
                    }
                }
                3 => {
                    let text = *rng.pick(SAMPLES);
                    SseEvent {
                        event: Some("response.reasoning_text.delta".into()),
                        data: json!({
                            "type": "response.reasoning_text.delta",
                            "item_id": format!("rs_{}", rng.range(3)),
                            "content_index": rng.range(2),
                            "delta": text
                        }),
                    }
                }
                4 => {
                    let text = *rng.pick(SAMPLES);
                    SseEvent {
                        event: Some("response.reasoning_text.done".into()),
                        data: json!({
                            "type": "response.reasoning_text.done",
                            "item_id": format!("rs_{}", rng.range(3)),
                            "content_index": rng.range(2),
                            "text": text
                        }),
                    }
                }
                5 => {
                    let idx = rng.range(3);
                    SseEvent {
                        event: Some("response.output_item.added".into()),
                        data: json!({
                            "type": "response.output_item.added",
                            "item": {
                                "id": format!("fc_{idx}"),
                                "type": "function_call",
                                "call_id": format!("call_{idx}"),
                                "name": "echo"
                            }
                        }),
                    }
                }
                6 => {
                    let idx = rng.range(3);
                    let delta = *rng.pick(SAMPLES);
                    SseEvent {
                        event: Some("response.function_call_arguments.delta".into()),
                        data: json!({
                            "type": "response.function_call_arguments.delta",
                            "item_id": format!("fc_{idx}"),
                            "delta": delta
                        }),
                    }
                }
                7 => {
                    let idx = rng.range(3);
                    SseEvent {
                        event: Some("response.output_item.done".into()),
                        data: json!({
                            "type": "response.output_item.done",
                            "item": {
                                "id": format!("fc_{idx}"),
                                "type": "function_call",
                                "call_id": format!("call_{idx}"),
                                "name": "echo",
                                "arguments": "{\"k\":\"same\"}"
                            }
                        }),
                    }
                }
                8 => {
                    let idx = rng.range(3);
                    SseEvent {
                        event: Some("response.output_item.added".into()),
                        data: json!({
                            "type": "response.output_item.added",
                            "item": {"id": format!("ws_{idx}"), "type": "web_search_call", "status": "in_progress"}
                        }),
                    }
                }
                9 => {
                    let idx = rng.range(3);
                    SseEvent {
                        event: Some("response.output_item.done".into()),
                        data: json!({
                            "type": "response.output_item.done",
                            "item": {
                                "id": format!("ws_{idx}"),
                                "type": "web_search_call",
                                "status": "completed",
                                "action": {"type": "search", "query": "rust"}
                            }
                        }),
                    }
                }
                10 => SseEvent {
                    event: Some("response.output_item.done".into()),
                    data: json!({
                        "type": "response.output_item.done",
                        "item": {"id": format!("cmp_{step}"), "type": "compaction", "encrypted_content": "opaque"}
                    }),
                },
                11 => SseEvent {
                    event: Some("unknown.vendor.event".into()),
                    data: json!({"type": "unknown.vendor.event", "payload": Value::Null}),
                },
                _ => SseEvent {
                    event: None,
                    data: json!({"type": "response.output_item.added", "item": {}}),
                },
            };

            if state.terminal {
                break;
            }
            for emitted in events_from_sse_event(&event, &mut state) {
                match emitted {
                    InferenceEvent::ToolCallCompleted(call) => {
                        assert!(
                            seen_tool_completed.insert(call.id.clone()),
                            "case {case}: duplicate ToolCallCompleted for {}",
                            call.id
                        );
                    }
                    InferenceEvent::HostedToolCallStarted(call) => {
                        assert!(
                            seen_hosted_started.insert(call.id.clone()),
                            "case {case}: duplicate HostedToolCallStarted for {}",
                            call.id
                        );
                    }
                    InferenceEvent::HostedToolCallCompleted(call) => {
                        assert!(
                            seen_hosted_completed.insert(call.id.clone()),
                            "case {case}: duplicate HostedToolCallCompleted for {}",
                            call.id
                        );
                    }
                    InferenceEvent::OutputItemCompleted(item) => {
                        if let Some(id) = item.get("id").and_then(Value::as_str) {
                            assert!(
                                seen_output_items.insert(id.to_string()),
                                "case {case}: duplicate OutputItemCompleted for {id}"
                            );
                        }
                    }
                    InferenceEvent::Failed(_) => {
                        protocol_failed = true;
                    }
                    _ => {}
                }
            }
        }

        // Terminal completion always transitions to terminal & successful without panicking.
        let terminal = SseEvent {
            event: Some("response.completed".into()),
            data: json!({
                "type": "response.completed",
                "response": {
                    "id": format!("resp_{case}"),
                    "status": "completed",
                    "output": [
                        {
                            "id": "fc_0",
                            "type": "function_call",
                            "call_id": "call_0",
                            "name": "echo",
                            "arguments": "{\"k\":\"same\"}"
                        },
                        {
                            "id": "ws_0",
                            "type": "web_search_call",
                            "status": "completed",
                            "action": {"type": "search", "query": "rust"}
                        }
                    ]
                }
            }),
        };
        let final_events = events_from_sse_event(&terminal, &mut state);
        assert!(state.terminal);
        assert!(state.successful);
        assert!(!protocol_failed);
        assert!(
            final_events
                .iter()
                .any(|e| matches!(e, InferenceEvent::Completed(_)))
        );
        for emitted in final_events {
            if let InferenceEvent::ToolCallCompleted(call) = emitted {
                assert!(
                    seen_tool_completed.insert(call.id.clone()),
                    "case {case}: response.completed duplicated ToolCallCompleted {}",
                    call.id
                );
            }
        }
        let _ = expected_deltas;
    }
}

#[test]
fn randomized_chunk_boundaries_preserve_multibyte_utf8_sse_frames() {
    let raw = concat!(
        "event: response.output_text.delta\r\n",
        "data: {\"type\":\"response.output_text.delta\",\"delta\":\"café 🦀 日本語\"}\r\n\r\n",
        "data: {\"type\":\"response.completed\",\"response\":{\"id\":\"r1\",\"status\":\"completed\",\"output\":[]}}\n\n",
    )
    .as_bytes();

    let mut rng = Rng(0xABCD_EF01_9876_5432);
    for _ in 0..64 {
        let mut decoder = SseDecoder::new();
        let mut pos = 0usize;
        let mut state = ResponsesStreamState::default();
        let mut text = String::new();

        while pos < raw.len() {
            let chunk_len = 1 + rng.range(7);
            let end = (pos + chunk_len).min(raw.len());
            for frame in decoder.push(&raw[pos..end]) {
                let parsed = sse_event_from_frame(frame).unwrap().unwrap();
                for event in events_from_sse_event(&parsed, &mut state) {
                    if let InferenceEvent::MessageDelta(delta) = event {
                        text.push_str(&delta.text);
                    }
                }
            }
            pos = end;
        }

        assert!(state.terminal);
        assert_eq!(text, "café 🦀 日本語");
        assert!(decoder.finish().is_none());
    }
}
