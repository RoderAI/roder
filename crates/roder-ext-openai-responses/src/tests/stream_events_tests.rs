use roder_api::inference::{
    CompactionProgress, CompletionMetadata, HostedToolCallCompleted, HostedToolCallStarted,
    InferenceEvent, InferenceFailure, MessageDelta, ReasoningDelta, TokenUsage, ToolCallCompleted,
    ToolCallDelta, ToolCallStarted,
};
use roder_api::sse::SseDecoder;
use roder_api::tool_schema::ToolNameMapper;
use serde_json::json;

use crate::response_events::{
    ResponsesStreamState, SseEvent, events_from_sse_event, sse_event_from_frame,
};
use crate::response_extract::{extract_tool_calls, extract_usage};

#[test]
fn extracts_usage_service_tier_and_custom_and_function_tool_calls() {
    let value = json!({
        "service_tier": "default",
        "usage": {
            "input_tokens": 10,
            "output_tokens": 4,
            "input_tokens_details": { "cached_tokens": 9 }
        }
    });
    assert_eq!(
        extract_usage(&value),
        Some(
            TokenUsage::new(10, 4, 14)
                .with_cached_prompt_tokens(9)
                .with_service_tier(Some("default".to_string()))
        )
    );

    let mut map = ToolNameMapper::new();
    map.register("memory.save", "memory_save");
    let response = json!({
        "output": [
            {
                "type": "function_call",
                "call_id": "call_1",
                "name": "memory_save",
                "arguments": "{\"entry\":\"x\"}"
            },
            {
                "type": "custom_tool_call",
                "id": "ctc_1",
                "call_id": "call_patch",
                "name": "apply_patch",
                "input": "*** Begin Patch\n*** End Patch\n"
            }
        ]
    });
    let calls = extract_tool_calls(&response, &map);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].name, "memory.save");
    assert_eq!(calls[1].id, "call_patch");
    assert_eq!(calls[1].name, "apply_patch");
    assert_eq!(
        calls[1].arguments,
        json!({ "patch": "*** Begin Patch\n*** End Patch\n" }).to_string()
    );
}

#[test]
fn remaps_api_tool_names_to_canonical_names_in_output_item_done() {
    let mut state = ResponsesStreamState::default();
    state.tool_name_map.register("memory.save", "memory_save");

    let done = SseEvent {
        event: Some("response.output_item.done".to_string()),
        data: json!({
            "type": "response.output_item.done",
            "item": {
                "id": "fc_1",
                "type": "function_call",
                "call_id": "call_1",
                "name": "memory_save",
                "arguments": "{\"entry\":\"x\"}"
            }
        }),
    };
    let events = events_from_sse_event(&done, &mut state);
    assert_eq!(
        events,
        vec![
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "call_1".to_string(),
                name: "memory.save".to_string(),
                arguments: "{\"entry\":\"x\"}".to_string(),
            }),
            InferenceEvent::OutputItemCompleted(done.data["item"].clone())
        ]
    );
}

#[test]
fn parses_responses_sse_data_frames_and_errors() {
    let mut decoder = SseDecoder::new();
    let mut frames = decoder.push(
        b"event: response.output_text.delta\r\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"hi\"}\r\n\r\ndata: [DONE]\n\n",
    );
    let event = sse_event_from_frame(frames.remove(0)).unwrap().unwrap();
    assert_eq!(event.event.as_deref(), Some("response.output_text.delta"));
    assert_eq!(event.data["delta"], "hi");
    assert_eq!(sse_event_from_frame(frames.remove(0)).unwrap(), None);

    let bad = decoder
        .push(b"event: response.output_item.done\ndata: {\"ok\":true} trailing\n\n")
        .pop()
        .unwrap();
    let err = sse_event_from_frame(bad).unwrap_err().to_string();
    assert!(err.contains("failed to parse Responses SSE data as JSON"));
    assert!(err.contains("{\"ok\":true} trailing"));
}

#[test]
fn emits_streaming_text_and_completed_metadata() {
    let mut state = ResponsesStreamState::default();
    let delta = SseEvent {
        event: Some("response.output_text.delta".to_string()),
        data: json!({ "type": "response.output_text.delta", "delta": "hello" }),
    };
    assert_eq!(
        events_from_sse_event(&delta, &mut state),
        vec![InferenceEvent::MessageDelta(MessageDelta {
            text: "hello".to_string(),
            phase: None,
        })]
    );

    let completed = SseEvent {
        event: Some("response.completed".to_string()),
        data: json!({
            "type": "response.completed",
            "response": {
                "id": "resp_1",
                "status": "completed",
                "output_text": "hello",
                "usage": {
                    "input_tokens": 3,
                    "output_tokens": 4,
                    "total_tokens": 7
                }
            }
        }),
    };
    let events = events_from_sse_event(&completed, &mut state);
    assert!(state.terminal);
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InferenceEvent::MessageDelta(_)))
    );
    assert!(events.iter().any(|event| {
        matches!(
            event,
            InferenceEvent::Usage(usage)
                if *usage == TokenUsage::new(3, 4, 7).with_cached_prompt_tokens(0)
        )
    }));
    assert!(events.iter().any(|event| {
        matches!(
            event,
            InferenceEvent::Completed(CompletionMetadata {
                provider_response_id: Some(id),
                ..
            }) if id == "resp_1"
        )
    }));
}

#[test]
fn emits_completed_text_when_no_delta_was_streamed() {
    let mut state = ResponsesStreamState::default();
    let event = SseEvent {
        event: None,
        data: json!({
            "type": "response.completed",
            "response": {
                "id": "resp_1",
                "output_text": "fallback"
            }
        }),
    };
    let events = events_from_sse_event(&event, &mut state);
    assert!(matches!(
        events.first(),
        Some(InferenceEvent::MessageDelta(MessageDelta { text, phase }))
            if text == "fallback" && phase.as_deref() == Some("final_answer")
    ));
}

#[test]
fn emits_phase_text_deltas_and_done_commentary_and_deduplicates_final() {
    let mut state = ResponsesStreamState::default();
    let added = SseEvent {
        event: Some("response.output_item.added".to_string()),
        data: json!({
            "type": "response.output_item.added",
            "item": { "id": "msg_1", "type": "message", "role": "assistant", "phase": "commentary" }
        }),
    };
    assert!(events_from_sse_event(&added, &mut state).is_empty());

    let commentary_delta = SseEvent {
        event: Some("response.output_text.delta".to_string()),
        data: json!({
            "type": "response.output_text.delta",
            "item_id": "msg_1",
            "delta": "I will inspect first."
        }),
    };
    assert_eq!(
        events_from_sse_event(&commentary_delta, &mut state),
        vec![InferenceEvent::MessageDelta(MessageDelta {
            text: "I will inspect first.".to_string(),
            phase: Some("commentary".to_string()),
        })]
    );

    let done_commentary = SseEvent {
        event: Some("response.output_item.done".to_string()),
        data: json!({
            "type": "response.output_item.done",
            "item": {
                "id": "msg_unstreamed",
                "type": "message",
                "role": "assistant",
                "phase": "commentary",
                "content": "I'll inspect the logs and summarize."
            }
        }),
    };
    assert_eq!(
        events_from_sse_event(&done_commentary, &mut state),
        vec![
            InferenceEvent::MessageDelta(MessageDelta {
                text: "I'll inspect the logs and summarize.".to_string(),
                phase: Some("commentary".to_string()),
            }),
            InferenceEvent::OutputItemCompleted(done_commentary.data["item"].clone())
        ]
    );

    let mut idless_state = ResponsesStreamState::default();
    let delta = SseEvent {
        event: Some("response.output_text.delta".to_string()),
        data: json!({ "type": "response.output_text.delta", "delta": "Hello." }),
    };
    assert_eq!(events_from_sse_event(&delta, &mut idless_state).len(), 1);
    let done_final = SseEvent {
        event: Some("response.output_item.done".to_string()),
        data: json!({
            "type": "response.output_item.done",
            "item": {
                "id": "msg_final",
                "type": "message",
                "role": "assistant",
                "phase": "final_answer",
                "content": [{ "type": "output_text", "text": "Hello." }]
            }
        }),
    };
    assert_eq!(
        events_from_sse_event(&done_final, &mut idless_state),
        vec![InferenceEvent::OutputItemCompleted(
            done_final.data["item"].clone()
        )]
    );
}

#[test]
fn emits_all_unstreamed_phase_messages_from_completed_response() {
    let mut state = ResponsesStreamState::default();
    let completed = SseEvent {
        event: Some("response.completed".to_string()),
        data: json!({
            "type": "response.completed",
            "response": {
                "id": "resp_1",
                "status": "completed",
                "output": [
                    {
                        "id": "msg_1",
                        "type": "message",
                        "role": "assistant",
                        "phase": "commentary",
                        "content": [{ "type": "output_text", "text": "Inspect first." }]
                    },
                    {
                        "id": "msg_2",
                        "type": "message",
                        "role": "assistant",
                        "phase": "final_answer",
                        "content": [{ "type": "output_text", "text": "Done." }]
                    }
                ],
                "usage": { "input_tokens": 1, "output_tokens": 2, "total_tokens": 3 }
            }
        }),
    };

    let events = events_from_sse_event(&completed, &mut state);
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::MessageDelta(MessageDelta { text, phase })
            if text == "Inspect first." && phase.as_deref() == Some("commentary")
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::MessageDelta(MessageDelta { text, phase })
            if text == "Done." && phase.as_deref() == Some("final_answer")
    )));
}

#[test]
fn emits_reasoning_deltas_and_avoids_done_duplicates() {
    let mut state = ResponsesStreamState::default();
    let delta = SseEvent {
        event: Some("response.reasoning_text.delta".to_string()),
        data: json!({
            "type": "response.reasoning_text.delta",
            "item_id": "rs_1",
            "content_index": 0,
            "delta": "The user is asking "
        }),
    };
    assert_eq!(
        events_from_sse_event(&delta, &mut state),
        vec![InferenceEvent::ReasoningDelta(ReasoningDelta {
            text: "The user is asking ".to_string(),
        })]
    );

    let done = SseEvent {
        event: Some("response.reasoning_text.done".to_string()),
        data: json!({
            "type": "response.reasoning_text.done",
            "item_id": "rs_1",
            "content_index": 0,
            "text": "The user is asking for visible thinking."
        }),
    };
    assert!(events_from_sse_event(&done, &mut state).is_empty());

    let unstreamed_done = SseEvent {
        event: Some("response.reasoning_summary_text.done".to_string()),
        data: json!({
            "type": "response.reasoning_summary_text.done",
            "item_id": "rs_2",
            "content_index": 0,
            "text": "I should inspect the repo."
        }),
    };
    assert_eq!(
        events_from_sse_event(&unstreamed_done, &mut state),
        vec![InferenceEvent::ReasoningDelta(ReasoningDelta {
            text: "I should inspect the repo.".to_string(),
        })]
    );
}

#[test]
fn function_arguments_done_waits_for_completed_output_item() {
    let mut state = ResponsesStreamState::default();
    let added = SseEvent {
        event: Some("response.output_item.added".to_string()),
        data: json!({
            "type": "response.output_item.added",
            "item": { "id": "fc_1", "type": "function_call", "call_id": "call_1", "name": "echo" }
        }),
    };
    assert_eq!(
        events_from_sse_event(&added, &mut state),
        vec![InferenceEvent::ToolCallStarted(ToolCallStarted {
            id: "call_1".to_string(),
            name: "echo".to_string(),
        })]
    );

    let delta = SseEvent {
        event: Some("response.function_call_arguments.delta".to_string()),
        data: json!({
            "type": "response.function_call_arguments.delta",
            "item_id": "fc_1",
            "delta": "{\"text\":"
        }),
    };
    assert_eq!(
        events_from_sse_event(&delta, &mut state),
        vec![InferenceEvent::ToolCallDelta(ToolCallDelta {
            id: "call_1".to_string(),
            arguments_delta: "{\"text\":".to_string(),
        })]
    );

    let done = SseEvent {
        event: Some("response.function_call_arguments.done".to_string()),
        data: json!({
            "type": "response.function_call_arguments.done",
            "item_id": "fc_1",
            "name": "echo",
            "arguments": "{\"text\":\"hello\"}"
        }),
    };
    assert!(events_from_sse_event(&done, &mut state).is_empty());

    let completed = SseEvent {
        event: None,
        data: json!({
            "type": "response.output_item.done",
            "item": { "id": "fc_1", "type": "function_call", "call_id": "call_1", "name": "echo" }
        }),
    };
    let events = events_from_sse_event(&completed, &mut state);
    assert!(matches!(
        &events[0],
        InferenceEvent::ToolCallCompleted(call)
            if call.id == "call_1" && call.arguments == "{\"text\":\"hello\"}"
    ));
}

#[test]
fn emits_hosted_web_search_compaction_and_stream_failures() {
    let mut state = ResponsesStreamState::default();
    let added = SseEvent {
        event: Some("response.output_item.added".to_string()),
        data: json!({
            "type": "response.output_item.added",
            "item": { "id": "ws_1", "type": "web_search_call", "status": "in_progress" }
        }),
    };
    assert_eq!(
        events_from_sse_event(&added, &mut state),
        vec![InferenceEvent::HostedToolCallStarted(
            HostedToolCallStarted {
                id: "ws_1".to_string(),
                name: "web_search".to_string(),
            }
        )]
    );

    let done = SseEvent {
        event: Some("response.output_item.done".to_string()),
        data: json!({
            "type": "response.output_item.done",
            "item": {
                "id": "ws_1",
                "type": "web_search_call",
                "status": "completed",
                "action": { "type": "search", "query": "roder" }
            }
        }),
    };
    assert_eq!(
        events_from_sse_event(&done, &mut state),
        vec![
            InferenceEvent::HostedToolCallCompleted(HostedToolCallCompleted {
                id: "ws_1".to_string(),
                name: "web_search".to_string(),
                arguments: r#"{"action":"search","query":"roder"}"#.to_string(),
            }),
            InferenceEvent::OutputItemCompleted(done.data["item"].clone())
        ]
    );

    let expected_cmp =
        json!({ "id": "cmp_1", "type": "compaction", "encrypted_content": "opaque" });
    let cmp_done = SseEvent {
        event: Some("response.output_item.done".to_string()),
        data: json!({ "type": "response.output_item.done", "item": expected_cmp }),
    };
    assert_eq!(
        events_from_sse_event(&cmp_done, &mut state),
        vec![InferenceEvent::Compaction(CompactionProgress {
            status: "completed".to_string(),
            item_id: Some("cmp_1".to_string()),
            tokens_before: None,
            tokens_after: None,
            duration_ms: None,
            item: Some(expected_cmp),
        })]
    );

    let fail = SseEvent {
        event: None,
        data: json!({ "type": "response.failed", "response": { "error": { "message": "bad stream" } } }),
    };
    let events = events_from_sse_event(&fail, &mut state);
    assert!(state.terminal);
    assert_eq!(
        events,
        vec![InferenceEvent::Failed(InferenceFailure {
            message: "bad stream".to_string(),
        })]
    );
}

#[test]
fn handles_response_done_and_graceful_incomplete_with_reasoning_tokens() {
    let mut state = ResponsesStreamState::default();
    let done = SseEvent {
        event: Some("response.done".to_string()),
        data: json!({
            "type": "response.done",
            "response": {
                "id": "resp_done",
                "status": "completed",
                "output_text": "done alias",
                "usage": {
                    "input_tokens": 20,
                    "output_tokens": 12,
                    "total_tokens": 32,
                    "output_tokens_details": { "reasoning_tokens": 7 }
                }
            }
        }),
    };
    let events = events_from_sse_event(&done, &mut state);
    assert!(state.terminal);
    assert!(state.successful);
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::Usage(usage) if usage.reasoning_tokens == 7
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::Completed(CompletionMetadata {
            provider_response_id: Some(id),
            ..
        }) if id == "resp_done"
    )));

    let mut incomplete_state = ResponsesStreamState::default();
    let incomplete_max_tokens = SseEvent {
        event: Some("response.incomplete".to_string()),
        data: json!({
            "type": "response.incomplete",
            "response": {
                "id": "resp_inc",
                "status": "incomplete",
                "incomplete_details": { "reason": "max_output_tokens" },
                "output": [{
                    "id": "msg_1",
                    "type": "message",
                    "role": "assistant",
                    "phase": "final_answer",
                    "content": [{ "type": "output_text", "text": "partial" }]
                }],
                "usage": {
                    "input_tokens": 10,
                    "output_tokens": 50,
                    "total_tokens": 60,
                    "output_tokens_details": { "reasoning_tokens": 9 }
                }
            }
        }),
    };
    let events = events_from_sse_event(&incomplete_max_tokens, &mut incomplete_state);
    assert!(incomplete_state.terminal);
    assert!(incomplete_state.successful);
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::MessageDelta(MessageDelta { text, .. }) if text == "partial"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some(reason),
            provider_response_id: Some(id),
        }) if reason == "max_tokens" && id == "resp_inc"
    )));

    let mut filtered_state = ResponsesStreamState::default();
    let incomplete_filtered = SseEvent {
        event: Some("response.incomplete".to_string()),
        data: json!({
            "type": "response.incomplete",
            "response": {
                "id": "resp_flt",
                "status": "incomplete",
                "incomplete_details": { "reason": "content_filter" },
                "error": { "message": "content blocked" }
            }
        }),
    };
    let events = events_from_sse_event(&incomplete_filtered, &mut filtered_state);
    assert!(filtered_state.terminal);
    assert!(!filtered_state.successful);
    assert_eq!(
        events,
        vec![InferenceEvent::Failed(InferenceFailure {
            message: "content blocked".to_string(),
        })]
    );

    // An unfinished function_call inside response.incomplete (status="incomplete" or truncated JSON)
    // must not be dispatched as a completed ToolCallCompleted event, while an already-completed one is kept.
    let mut partial_call_state = ResponsesStreamState::default();
    let incomplete_with_partial_tool = SseEvent {
        event: Some("response.incomplete".to_string()),
        data: json!({
            "type": "response.incomplete",
            "response": {
                "id": "resp_inc_tool",
                "status": "incomplete",
                "incomplete_details": { "reason": "max_output_tokens" },
                "output": [
                    {
                        "id": "fc_ok",
                        "call_id": "call_ok",
                        "type": "function_call",
                        "status": "completed",
                        "name": "echo",
                        "arguments": "{\"text\":\"done\"}"
                    },
                    {
                        "id": "fc_cut",
                        "call_id": "call_cut",
                        "type": "function_call",
                        "status": "incomplete",
                        "name": "echo",
                        "arguments": "{\"text\":\"trun"
                    },
                    {
                        "id": "fc_trunc_no_status",
                        "call_id": "call_trunc_no_status",
                        "type": "function_call",
                        "name": "echo",
                        "arguments": "{\"text\":\"unclosed"
                    }
                ]
            }
        }),
    };
    let events = events_from_sse_event(&incomplete_with_partial_tool, &mut partial_call_state);
    let completed_calls: Vec<_> = events
        .iter()
        .filter_map(|ev| match ev {
            InferenceEvent::ToolCallCompleted(call) => Some(call.id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(completed_calls, vec!["call_ok"]);
}
