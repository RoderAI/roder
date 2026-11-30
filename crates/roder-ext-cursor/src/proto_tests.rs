use serde_json::{Value, json};

use super::*;

#[test]
fn connect_frame_round_trips_payload() {
    let mut frame = encode_connect_frame(b"abc");
    let parsed = take_connect_frame(&mut frame).unwrap();
    assert_eq!(parsed, Some(ConnectFrame::Payload(b"abc".to_vec())));
    assert!(frame.is_empty());
}

#[test]
fn malformed_overlong_varints_decode_as_empty_message() {
    let payload = vec![0x80; 11];

    let decoded = decode_agent_server_message(&payload);

    assert!(decoded.text.is_empty());
    assert!(decoded.thinking.is_empty());
    assert!(decoded.tool_calls.is_empty());
}

#[test]
fn max_width_varint_still_decodes() {
    let payload = proto_field_varint(1, u64::MAX);

    assert_eq!(scalar_u64(&payload, 1), Some(u64::MAX));
}

#[test]
fn context_frame_detection_checks_payload_field() {
    let frame = encode_connect_frame(&proto_message(vec![proto_field_bytes(
        2,
        proto_message(vec![proto_field_string(1, "context")]),
    )]));
    assert!(is_context_frame(&frame));
    assert!(!is_context_frame(&encode_connect_frame(b"abc")));
}

#[test]
fn agent_client_message_contains_prompt_and_model() {
    let bytes = encode_agent_client_message(
        "hello cursor",
        "composer-2.5",
        "conv",
        "msg",
        &[],
        &[],
        None,
        None,
    );
    let strings = collect_utf8_strings(&bytes, 0);
    assert!(strings.iter().any(|value| value.contains("hello cursor")));
    assert!(strings.iter().any(|value| value.contains("composer-2.5")));
    assert!(strings.iter().any(|value| value == "false"));
}

#[test]
fn requested_model_fast_variant_sets_fast_param_and_wire_id() {
    let bytes = encode_agent_client_message(
        "hello",
        "composer-2.5-fast",
        "conv",
        "msg",
        &[],
        &[],
        None,
        None,
    );
    let strings = collect_utf8_strings(&bytes, 0);
    assert!(strings.iter().any(|value| value == "composer-2.5"));
    assert!(!strings.iter().any(|value| value == "composer-2.5-fast"));
    assert!(strings.iter().any(|value| value == "true"));
}

#[test]
fn decodes_cursor_read_tool_call_from_interaction_update() {
    let payload = proto_message(vec![proto_field_bytes(
        1,
        proto_message(vec![proto_field_bytes(
            2,
            proto_message(vec![
                proto_field_string(1, "tool_read_123"),
                proto_field_bytes(
                    2,
                    proto_message(vec![proto_field_bytes(
                        8,
                        proto_message(vec![proto_field_bytes(
                            1,
                            proto_message(vec![proto_field_string(1, "AGENTS.md")]),
                        )]),
                    )]),
                ),
                proto_field_string(3, "model-call-0"),
            ]),
        )]),
    )]);

    let decoded = decode_agent_server_message(&payload);

    assert_eq!(
        decoded.tool_calls,
        vec![CursorToolCall {
            id: "tool_read_123".to_string(),
            name: "read_file".to_string(),
            arguments: r#"{"path":"AGENTS.md"}"#.to_string(),
        }]
    );
}

#[test]
fn decodes_unknown_cursor_tool_call_as_safe_unsupported_tool() {
    let payload = proto_message(vec![proto_field_bytes(
        1,
        proto_message(vec![proto_field_bytes(
            2,
            proto_message(vec![
                proto_field_string(1, "tool_unknown_123"),
                proto_field_bytes(2, proto_message(vec![proto_field_string(9, "mystery")])),
            ]),
        )]),
    )]);

    let decoded = decode_agent_server_message(&payload);

    assert_eq!(decoded.tool_calls.len(), 1);
    assert_eq!(decoded.tool_calls[0].id, "tool_unknown_123");
    assert_eq!(decoded.tool_calls[0].name, "cursor_unsupported_tool");
    assert!(
        decoded.tool_calls[0]
            .arguments
            .contains("unsupported_cursor_native_tool")
    );
}

/// Build a server message carrying one Cursor `ClientSideToolV2` tool call,
/// matching the on-wire shape: interaction-update(1) -> tool-call(2) ->
/// { id(1), ClientSideToolV2(2) }.
fn tool_update(id: &str, client_side_tool_v2: Vec<u8>) -> Vec<u8> {
    proto_message(vec![proto_field_bytes(
        1,
        proto_message(vec![proto_field_bytes(
            2,
            proto_message(vec![
                proto_field_string(1, id),
                proto_field_bytes(2, client_side_tool_v2),
                proto_field_string(3, "model-call-0"),
            ]),
        )]),
    )])
}

/// `<tool_no>: { 1: { <args> } }` — the `*ToolCall { args, result }` wrapper.
fn tool_with_args(tool_no: u32, args: Vec<u8>) -> Vec<u8> {
    proto_message(vec![proto_field_bytes(
        tool_no,
        proto_message(vec![proto_field_bytes(1, args)]),
    )])
}

fn decode_one(payload: &[u8]) -> CursorToolCall {
    let decoded = decode_agent_server_message(payload);
    assert_eq!(
        decoded.tool_calls.len(),
        1,
        "expected exactly one tool call"
    );
    decoded.tool_calls.into_iter().next().unwrap()
}

#[test]
fn user_message_requests_agent_mode_not_ask() {
    // Regression: roder must send UserMessage.mode = AGENT_MODE_AGENT (1).
    // Sending 2 (AGENT_MODE_ASK) made Cursor run the model read-only.
    let bytes =
        encode_agent_client_message("hi", "claude-opus-4-8", "conv", "msg", &[], &[], None, None);
    let run = submessage(&bytes, 1).expect("agent run request");
    let action = submessage(&run, 2).expect("conversation action");
    let user_message_action = submessage(&action, 1).expect("user message action");
    let user_message = submessage(&user_message_action, 1).expect("user message");
    assert_eq!(scalar_u64(&user_message, 4), Some(AGENT_MODE_AGENT));
}

#[test]
fn decodes_tool_call_with_anthropic_style_toolu_id() {
    // Regression: live Cursor tool ids are `toolu_...`; the decoder must not
    // reject them (the old `tool_` prefix filter dropped every real call).
    let args = proto_message(vec![proto_field_string(1, "AGENTS.md")]);
    let call = decode_one(&tool_update(
        "toolu_015B6aNmUMzPiezhHL6Zbtey",
        tool_with_args(TOOL_READ, args),
    ));
    assert_eq!(call.id, "toolu_015B6aNmUMzPiezhHL6Zbtey");
    assert_eq!(call.name, "read_file");
    let value: Value = serde_json::from_str(&call.arguments).unwrap();
    assert_eq!(value["path"], "AGENTS.md");
}

#[test]
fn advertises_roder_tools_as_mcp_tool_definitions_with_value_schema() {
    let tool = CursorMcpTool {
        name: "grep".to_string(),
        description: "Search text".to_string(),
        input_schema: json!({
            "type": "object",
            "properties": { "query": { "type": "string" } },
            "required": ["query"]
        }),
    };
    let bytes = encode_agent_client_message(
        "find foo",
        "claude-opus-4-8",
        "conv",
        "msg",
        &[],
        std::slice::from_ref(&tool),
        None,
        None,
    );
    // AgentRunRequest.mcp_tools(4).mcp_tools(1) = McpToolDefinition.
    let run = submessage(&bytes, 1).unwrap();
    let mcp_tools = submessage(&run, 4).expect("mcp_tools present");
    let def = submessage(&mcp_tools, 1).expect("tool definition present");
    assert_eq!(scalar_string(&def, 1).as_deref(), Some("grep"));
    assert_eq!(scalar_string(&def, 2).as_deref(), Some("Search text"));
    // input_schema(3) is a google.protobuf.Value carrying a struct_value(5).
    let input_schema = submessage(&def, 3).expect("input_schema present");
    let struct_value = submessage(&input_schema, 5).expect("struct_value present");
    // The "type":"object" entry: map entry { key 1: "type", value 2: Value }
    // whose Value.string_value (field 3) is "object".
    let type_string = decode_fields_safe(&struct_value)
        .iter()
        .filter_map(|field| bytes_field(field, 1).cloned())
        .find(|entry| scalar_string(entry, 1).as_deref() == Some("type"))
        .and_then(|entry| submessage(&entry, 2))
        .and_then(|value| scalar_string(&value, 3));
    assert_eq!(type_string.as_deref(), Some("object"));
}

#[test]
fn omitting_tools_keeps_mcp_tools_message_empty() {
    let bytes = encode_agent_client_message("hi", "m", "c", "mid", &[], &[], None, None);
    let run = submessage(&bytes, 1).unwrap();
    // mcp_tools(4) is present but its repeated definition list is empty.
    let mcp_tools = submessage(&run, 4).unwrap_or_default();
    assert!(submessage(&mcp_tools, 1).is_none());
}

#[test]
fn parses_base64_data_url_into_bytes_and_mime() {
    let image = CursorImage::from_data_url("data:image/png;base64,UE5HREFUQQ==").unwrap();
    assert_eq!(image.mime_type, "image/png");
    assert_eq!(image.data, b"PNGDATA");
    // Remote URLs and non-base64 data URLs cannot carry inline bytes.
    assert!(CursorImage::from_data_url("https://example.com/x.png").is_none());
    assert!(CursorImage::from_data_url("data:image/png,raw").is_none());
}

#[test]
fn current_message_image_rides_in_selected_context_and_sets_inline_flag() {
    let image = CursorImage {
        mime_type: "image/png".to_string(),
        data: b"PNGDATA".to_vec(),
    };
    let bytes = encode_agent_client_message(
        "look at this",
        "claude-opus-4-8",
        "conv",
        "msg",
        std::slice::from_ref(&image),
        &[],
        None,
        None,
    );
    let run = submessage(&bytes, 1).unwrap();
    // AgentRunRequest.client_supports_inline_images (field 19) must be set.
    assert_eq!(scalar_u64(&run, 19), Some(1));
    let action = submessage(&run, 2).unwrap();
    let uma = submessage(&action, 1).unwrap();
    let user_message = submessage(&uma, 1).unwrap();
    // UserMessage.selected_context(3).selected_images(1) = SelectedImage.
    let selected_context = submessage(&user_message, 3).expect("selected_context present");
    let selected_image = submessage(&selected_context, 1).expect("selected_image present");
    // SelectedImage { mime_type 7, data 8 }.
    assert_eq!(
        scalar_string(&selected_image, 7).as_deref(),
        Some("image/png")
    );
    assert_eq!(
        scalar_string(&selected_image, 8).as_deref(),
        Some("PNGDATA")
    );
}

#[test]
fn turn_without_images_keeps_empty_selected_context_and_no_inline_flag() {
    let bytes = encode_agent_client_message("hello", "m", "c", "mid", &[], &[], None, None);
    let run = submessage(&bytes, 1).unwrap();
    assert_eq!(scalar_u64(&run, 19), None);
    let action = submessage(&run, 2).unwrap();
    let uma = submessage(&action, 1).unwrap();
    let user_message = submessage(&uma, 1).unwrap();
    // selected_context (field 3) is present but empty (zero-length message).
    assert_eq!(submessage(&user_message, 3), Some(Vec::new()));
}

#[test]
fn maps_cursor_edit_tool_call_to_write_file() {
    // EditToolCall(12) -> EditArgs { path(1), stream_content(6) }
    let args = proto_message(vec![
        proto_field_string(1, "src/lib.rs"),
        proto_field_string(6, "fn added() {}\n"),
    ]);
    let call = decode_one(&tool_update("tool_edit_1", tool_with_args(TOOL_EDIT, args)));
    assert_eq!(call.name, "write_file");
    let value: Value = serde_json::from_str(&call.arguments).unwrap();
    assert_eq!(value["path"], "src/lib.rs");
    assert_eq!(value["content"], "fn added() {}\n");
}

#[test]
fn maps_cursor_shell_tool_call_to_shell() {
    // ShellToolCall(1) -> ShellArgs { command(1), working_directory(2) }
    let args = proto_message(vec![
        proto_field_string(1, "cargo test -p roder-ext-cursor"),
        proto_field_string(2, "/repo"),
    ]);
    let call = decode_one(&tool_update(
        "tool_shell_1",
        tool_with_args(TOOL_SHELL, args),
    ));
    assert_eq!(call.name, "shell");
    let value: Value = serde_json::from_str(&call.arguments).unwrap();
    assert_eq!(value["command"], "cargo test -p roder-ext-cursor");
    assert_eq!(value["workdir"], "/repo");
}

#[test]
fn maps_cursor_read_tool_call_with_offset_and_limit() {
    // ReadToolCall(8) -> ReadToolArgs { path(1), offset(2), limit(3) }
    let args = proto_message(vec![
        proto_field_string(1, "README.md"),
        proto_field_varint(2, 10),
        proto_field_varint(3, 50),
    ]);
    let call = decode_one(&tool_update("tool_read_2", tool_with_args(TOOL_READ, args)));
    assert_eq!(call.name, "read_file");
    let value: Value = serde_json::from_str(&call.arguments).unwrap();
    assert_eq!(value["path"], "README.md");
    assert_eq!(value["offset"], 10);
    assert_eq!(value["limit"], 50);
}

#[test]
fn maps_cursor_grep_and_glob_tool_calls() {
    // GrepToolCall(5) -> GrepArgs { pattern(1), path(2) }
    let grep_args = proto_message(vec![
        proto_field_string(1, "TODO"),
        proto_field_string(2, "crates"),
    ]);
    let grep = decode_one(&tool_update(
        "tool_grep_1",
        tool_with_args(TOOL_GREP, grep_args),
    ));
    assert_eq!(grep.name, "grep");
    let grep_value: Value = serde_json::from_str(&grep.arguments).unwrap();
    assert_eq!(grep_value["query"], "TODO");
    assert_eq!(grep_value["path"], "crates");

    // GlobToolCall(4) -> GlobToolArgs { glob_pattern(2) }
    let glob_args = proto_message(vec![proto_field_string(2, "**/*.rs")]);
    let glob = decode_one(&tool_update(
        "tool_glob_1",
        tool_with_args(TOOL_GLOB, glob_args),
    ));
    assert_eq!(glob.name, "glob");
    let glob_value: Value = serde_json::from_str(&glob.arguments).unwrap();
    assert_eq!(glob_value["pattern"], "**/*.rs");
}
