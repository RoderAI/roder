use super::*;
use roder_api::inference::TokenUsage;

fn frames(state: &mut AnthropicStreamState, frames: &[&str]) -> Vec<InferenceEvent> {
    frames
        .iter()
        .flat_map(|frame| state.push_frame(frame).unwrap())
        .collect()
}

#[test]
fn maps_text_tool_use_and_usage_frames_to_events() {
    let mut state = AnthropicStreamState::new(vec![ToolSpec {
        name: "shell".to_string(),
        description: "Run a shell command".to_string(),
        parameters: json!({ "type": "object", "properties": {} }),
    }]);
    let events = frames(
        &mut state,
        &[
            r#"event: message_start
data: {"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","content":[],"model":"claude-sonnet-4-6","stop_reason":null,"usage":{"input_tokens":2,"cache_creation_input_tokens":1,"cache_read_input_tokens":8,"output_tokens":1}}}"#,
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            r#"data: {"type":"ping"}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hello"}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":" world"}}"#,
            r#"data: {"type":"content_block_stop","index":0}"#,
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_2","name":"shell","input":{}}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"cmd\":"}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"ls\"}"}}"#,
            r#"data: {"type":"content_block_stop","index":1}"#,
            r#"data: {"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},"usage":{"output_tokens":7}}"#,
            r#"data: {"type":"message_stop"}"#,
        ],
    );

    assert_eq!(
        events,
        vec![
            InferenceEvent::MessageDelta(MessageDelta {
                text: "hello".to_string(),
                phase: None,
            }),
            InferenceEvent::MessageDelta(MessageDelta {
                text: " world".to_string(),
                phase: None,
            }),
            InferenceEvent::ToolCallStarted(ToolCallStarted {
                id: "toolu_2".to_string(),
                name: "shell".to_string(),
            }),
            InferenceEvent::ToolCallDelta(ToolCallDelta {
                id: "toolu_2".to_string(),
                arguments_delta: r#"{"cmd":"#.to_string(),
            }),
            InferenceEvent::ToolCallDelta(ToolCallDelta {
                id: "toolu_2".to_string(),
                arguments_delta: r#""ls"}"#.to_string(),
            }),
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "toolu_2".to_string(),
                name: "shell".to_string(),
                arguments: r#"{"cmd":"ls"}"#.to_string(),
            }),
            InferenceEvent::Usage(
                TokenUsage::new(11, 7, 18)
                    .with_cached_prompt_tokens(8)
                    .with_cache_creation_prompt_tokens(1)
            ),
            InferenceEvent::ProviderMetadata(json!({
                "id": "msg_1",
                "type": "message",
                "role": "assistant",
                "model": "claude-sonnet-4-6",
                "stop_reason": "tool_use",
                "stop_sequence": null,
                "content": [
                    { "type": "text", "text": "hello world" },
                    { "type": "tool_use", "id": "toolu_2", "name": "shell", "input": { "cmd": "ls" } }
                ],
                "usage": {
                    "input_tokens": 2,
                    "cache_creation_input_tokens": 1,
                    "cache_read_input_tokens": 8,
                    "output_tokens": 7
                }
            })),
            InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("tool_use".to_string()),
                provider_response_id: Some("msg_1".to_string()),
            }),
        ]
    );
    assert!(state.terminal);
}

#[test]
fn maps_thinking_deltas_to_reasoning_events() {
    let mut state = AnthropicStreamState::new(Vec::new());
    let events = frames(
        &mut state,
        &[
            r#"data: {"type":"message_start","message":{"id":"msg_1","content":[],"usage":{"input_tokens":1,"output_tokens":1}}}"#,
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"let me"}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":" think"}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}"#,
            r#"data: {"type":"content_block_stop","index":0}"#,
        ],
    );

    assert_eq!(
        events,
        vec![
            InferenceEvent::ReasoningDelta(ReasoningDelta {
                text: "let me".to_string(),
            }),
            InferenceEvent::ReasoningDelta(ReasoningDelta {
                text: " think".to_string(),
            }),
        ]
    );
    assert_eq!(
        state.message["content"][0],
        json!({ "type": "thinking", "thinking": "let me think", "signature": "sig" })
    );
}

#[test]
fn tool_use_without_input_deltas_completes_with_empty_arguments() {
    let mut state = AnthropicStreamState::new(Vec::new());
    let events = frames(
        &mut state,
        &[
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"noop"}}"#,
            r#"data: {"type":"content_block_stop","index":0}"#,
        ],
    );

    assert_eq!(
        events,
        vec![
            InferenceEvent::ToolCallStarted(ToolCallStarted {
                id: "toolu_1".to_string(),
                name: "noop".to_string(),
            }),
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "toolu_1".to_string(),
                name: "noop".to_string(),
                arguments: "{}".to_string(),
            }),
        ]
    );
}

#[test]
fn maps_sanitized_wire_tool_names_back_to_canonical_names() {
    let tools = vec![ToolSpec {
        name: "webwright.run_script".to_string(),
        description: "Run a webwright script".to_string(),
        parameters: json!({ "type": "object", "properties": {} }),
    }];
    let mut state = AnthropicStreamState::new(tools);
    let events = frames(
        &mut state,
        &[
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"webwright__run_script"}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"script\":\"x\"}"}}"#,
            r#"data: {"type":"content_block_stop","index":0}"#,
        ],
    );

    assert_eq!(
        events,
        vec![
            InferenceEvent::ToolCallStarted(ToolCallStarted {
                id: "toolu_1".to_string(),
                name: "webwright.run_script".to_string(),
            }),
            InferenceEvent::ToolCallDelta(ToolCallDelta {
                id: "toolu_1".to_string(),
                arguments_delta: r#"{"script":"x"}"#.to_string(),
            }),
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "toolu_1".to_string(),
                name: "webwright.run_script".to_string(),
                arguments: r#"{"script":"x"}"#.to_string(),
            }),
        ]
    );
    // The reconstructed metadata keeps the wire name, matching the raw
    // non-streaming response shape.
    assert_eq!(state.message["content"][0]["name"], "webwright__run_script");
}

#[test]
fn skips_unknown_event_types_and_blocks() {
    let mut state = AnthropicStreamState::new(Vec::new());
    let events = frames(
        &mut state,
        &[
            r#"event: fancy_new_event
data: {"type":"fancy_new_event","payload":1}"#,
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srv_1"}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"citation_delta","citation":{}}}"#,
            r#"data: {"type":"content_block_stop","index":0}"#,
        ],
    );

    assert_eq!(events, Vec::new());
    assert_eq!(
        state.message["content"][0],
        json!({ "type": "server_tool_use", "id": "srv_1" })
    );
}

#[test]
fn error_frame_maps_to_terminal_failed_event() {
    let mut state = AnthropicStreamState::new(Vec::new());
    let events = state
        .push_frame(
            r#"event: error
data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
        )
        .unwrap();

    assert_eq!(
        events,
        vec![InferenceEvent::Failed(InferenceFailure {
            message: "Anthropic stream error (overloaded_error): Overloaded".to_string(),
        })]
    );
    assert!(state.terminal);
}

#[test]
fn message_stop_flushes_still_open_blocks() {
    let mut state = AnthropicStreamState::new(Vec::new());
    let events = frames(
        &mut state,
        &[
            r#"data: {"type":"message_start","message":{"id":"msg_1","content":[],"usage":{"input_tokens":1,"output_tokens":1}}}"#,
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"hello"}}"#,
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"noop"}}"#,
            // message_stop without content_block_stop for either block.
            r#"data: {"type":"message_stop"}"#,
        ],
    );

    assert!(
        events.contains(&InferenceEvent::ToolCallCompleted(ToolCallCompleted {
            id: "toolu_1".to_string(),
            name: "noop".to_string(),
            arguments: "{}".to_string(),
        }))
    );
    assert_eq!(
        state.message["content"],
        json!([
            { "type": "text", "text": "hello" },
            { "type": "tool_use", "id": "toolu_1", "name": "noop", "input": {} }
        ])
    );
    assert!(matches!(events.last(), Some(InferenceEvent::Completed(_))));
}

#[test]
fn accumulates_server_tool_use_input_and_text_citations() {
    let mut state = AnthropicStreamState::new(Vec::new());
    let events = frames(
        &mut state,
        &[
            r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"server_tool_use","id":"srv_1","name":"tool_search","input":{}}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"query\":"}}"#,
            r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"\"shell\"}"}}"#,
            r#"data: {"type":"content_block_stop","index":0}"#,
            r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"cited"}}"#,
            r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"citations_delta","citation":{"type":"web_search_result_location","url":"https://example.com"}}}"#,
            r#"data: {"type":"content_block_stop","index":1}"#,
        ],
    );

    // tool_search server_tool_use blocks map to canonical hosted tool
    // events; the accumulated input becomes the completion arguments.
    assert_eq!(
        events,
        vec![
            InferenceEvent::HostedToolCallStarted(HostedToolCallStarted {
                id: "srv_1".to_string(),
                name: "tool_search".to_string(),
            }),
            InferenceEvent::HostedToolCallCompleted(HostedToolCallCompleted {
                id: "srv_1".to_string(),
                name: "tool_search".to_string(),
                arguments: r#"{"query":"shell"}"#.to_string(),
            }),
            InferenceEvent::MessageDelta(MessageDelta {
                text: "cited".to_string(),
                phase: None,
            })
        ]
    );
    assert_eq!(
        state.message["content"],
        json!([
            {
                "type": "server_tool_use",
                "id": "srv_1",
                "name": "tool_search",
                "input": { "query": "shell" }
            },
            {
                "type": "text",
                "text": "cited",
                "citations": [
                    { "type": "web_search_result_location", "url": "https://example.com" }
                ]
            }
        ])
    );
}

#[test]
fn invalid_json_data_surfaces_as_stream_error() {
    let mut state = AnthropicStreamState::new(Vec::new());
    let error = state.push_frame("data: {not json").unwrap_err();
    assert!(
        error
            .to_string()
            .contains("failed to parse Anthropic SSE data as JSON"),
        "{error}"
    );
}

#[test]
fn frames_without_data_are_skipped() {
    let mut state = AnthropicStreamState::new(Vec::new());
    assert_eq!(
        state.push_frame(": keep-alive comment").unwrap(),
        Vec::new()
    );
    assert_eq!(state.push_frame("event: ping").unwrap(), Vec::new());
}
