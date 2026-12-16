use super::*;
use roder_api::transcript::{AssistantMessage, ErrorRecord, ToolResultRecord, UserMessage};

#[test]
fn typed_provider_overflow_triggers_recovery_without_known_wording() {
    use roder_api::provider_error::{ProviderFailure, ProviderFailureKind};
    let empty_413 = anyhow::Error::new(ProviderFailure::new(
        ProviderFailureKind::RequestTooLarge,
        "OpenAI Responses error 413 Payload Too Large: ",
    ));
    assert!(!is_context_limit_failure_message(&empty_413.to_string()));
    assert!(is_context_overflow_failure(&empty_413));
    let rate_limited = anyhow::Error::new(ProviderFailure::new(
        ProviderFailureKind::RateLimited,
        "slow down",
    ));
    assert!(!is_context_overflow_failure(&rate_limited));
}

#[test]
fn xai_maximum_prompt_length_errors_are_context_limit_failures() {
    assert!(is_context_limit_failure_message(
        r#"xAI Responses error: OpenAI Responses error 400 Bad Request: {"code":"invalid-argument","error":"This model's maximum prompt length is 500000 but the request contains 501133 tokens."}"#
    ));
}

#[test]
fn custom_chat_context_error_code_is_a_context_failure() {
    assert!(is_context_limit_failure_message(
        r#"{"error":{"code":"exceed_context_size_error"}}"#
    ));
}

#[test]
fn overflow_recovery_drops_assistant_item_ahead_of_latest_user() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("old")),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "bulky".to_string(),
            phase: None,
        }),
        TranscriptItem::UserMessage(UserMessage::text("continue")),
        TranscriptItem::Error(ErrorRecord {
            message: "maximum prompt length".to_string(),
        }),
    ];
    let mut stripped = items;
    reduce_overflow_history(&mut stripped);
    assert_eq!(stripped.len(), 3);
    assert!(matches!(
        &stripped[0],
        TranscriptItem::UserMessage(message) if message.text == "old"
    ));
    assert!(matches!(
        &stripped[1],
        TranscriptItem::UserMessage(message) if message.text == "continue"
    ));
    assert!(matches!(&stripped[2], TranscriptItem::Error(_)));
}

#[test]
fn compaction_keeps_parallel_tools_across_steering_and_overflow() {
    let call = |id: &str| {
        TranscriptItem::ToolCall(roder_api::transcript::ToolCallRecord {
            id: id.into(),
            name: "read".into(),
            arguments: "{}".into(),
        })
    };
    let result = |id: &str, text: String| {
        TranscriptItem::ToolResult(ToolResultRecord {
            id: id.into(),
            name: Some("read".into()),
            result: text,
            display_payload: Some(serde_json::json!({"label":"error"})),
            is_error: true,
        })
    };
    let mut items = vec![
        build_compaction_record("original goal".into()),
        call("a"),
        call("b"),
        result("b", "small".into()),
        TranscriptItem::UserMessage(UserMessage::text("steering")),
        result("a", "x".repeat(100_000)),
        TranscriptItem::Error(ErrorRecord {
            message: "maximum prompt length".into(),
        }),
    ];
    assert_eq!(split_transcript_for_summarization(&items).tail, &items[1..]);
    let mut expected = items.clone();
    reduce_overflow_history(&mut items);
    reduce_overflow_history(&mut items);
    let TranscriptItem::ToolResult(r) = &items[5] else {
        panic!("missing tool result")
    };
    assert!(r.result.starts_with(PRUNED_TOOL_OUTPUT_NOTICE));
    expected[5] = result("a", r.result.clone());
    assert_eq!(items, expected);
}

#[test]
fn compaction_covers_last_decision_without_repeating_pending_input() {
    let items = [
        TranscriptItem::UserMessage(UserMessage::text("initial goal ".repeat(300))),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "final decision".into(),
            phase: None,
        }),
        TranscriptItem::UserMessage(UserMessage::text("pending input")),
    ];
    let split = split_transcript_for_summarization(&items);
    for text in [
        summarize_transcript(split.head),
        build_compaction_summary_prompt(split.head, None),
    ] {
        assert!(text.contains("initial goal"));
        assert!(text.contains("final decision"));
        assert!(!text.contains("pending input"));
    }
    assert_eq!(split.tail, &items[2..]);
}

#[test]
fn provider_metadata_is_excluded_from_prompt_token_estimates() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("hello")),
        TranscriptItem::ProviderMetadata(serde_json::json!({
            "output": "x".repeat(1_000_000)
        })),
    ];
    assert_eq!(
        estimate_prompt_tokens(&items, ToolImages::Forwarded),
        chars_to_tokens("hello".len())
    );
}

#[test]
fn trim_to_last_compaction_boundary_keeps_summary_and_tail() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("old")),
        build_compaction_record("summary one".to_string()),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "after first".to_string(),
            phase: None,
        }),
        TranscriptItem::UserMessage(UserMessage::text("new turn")),
        build_compaction_record("summary two".to_string()),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "tool-1".to_string(),
            name: Some("read".to_string()),
            result: "tail".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];
    let trimmed = trim_to_last_compaction_boundary(items);
    assert_eq!(trimmed.len(), 2);
    assert!(matches!(
        &trimmed[0],
        TranscriptItem::ContextCompaction(record) if record.summary == "summary two"
    ));
}

#[test]
fn ensure_provider_metadata_compaction_injects_missing_item() {
    let mut metadata = serde_json::json!({
        "output": [{ "type": "function_call", "call_id": "c1", "name": "read" }]
    });
    let item = serde_json::json!({
        "id": "cmp_1",
        "type": "compaction",
        "encrypted_content": "opaque"
    });
    assert!(ensure_provider_metadata_compaction(&mut metadata, &item));
    let output = metadata["output"].as_array().unwrap();
    assert_eq!(output.len(), 2);
    assert!(provider_metadata_has_compaction(&metadata));
    // Second ensure is idempotent by id.
    assert!(ensure_provider_metadata_compaction(&mut metadata, &item));
    assert_eq!(metadata["output"].as_array().unwrap().len(), 2);
}

#[test]
fn provider_metadata_from_compaction_item_is_a_boundary() {
    let metadata = provider_metadata_from_compaction_item(serde_json::json!({
        "id": "cmp_9",
        "type": "compaction",
        "encrypted_content": "x"
    }));
    assert!(provider_metadata_has_compaction(&metadata));
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("old")),
        TranscriptItem::ProviderMetadata(metadata),
        TranscriptItem::UserMessage(UserMessage::text("new")),
    ];
    let trimmed = trim_to_last_compaction_boundary(items);
    assert_eq!(trimmed.len(), 2);
    assert!(matches!(
        &trimmed[0],
        TranscriptItem::ProviderMetadata(value) if provider_metadata_has_compaction(value)
    ));
}

#[test]
fn trim_to_last_compaction_boundary_honors_provider_compaction_items() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("old context ".repeat(100))),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "old answer".to_string(),
            phase: None,
        }),
        TranscriptItem::ProviderMetadata(serde_json::json!({
            "output": [
                {
                    "id": "cmp_1",
                    "type": "compaction",
                    "encrypted_content": "opaque"
                },
                {
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read_file",
                    "arguments": "{}"
                }
            ]
        })),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call_1".to_string(),
            name: Some("read_file".to_string()),
            result: "fresh".to_string(),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::UserMessage(UserMessage::text("continue")),
    ];
    let trimmed = trim_to_last_compaction_boundary(items);
    assert_eq!(trimmed.len(), 3);
    assert!(matches!(
        &trimmed[0],
        TranscriptItem::ProviderMetadata(metadata)
            if provider_metadata_has_compaction(metadata)
    ));
    assert!(matches!(
        &trimmed[2],
        TranscriptItem::UserMessage(message) if message.text == "continue"
    ));
    assert!(!trimmed.iter().any(|item| matches!(
        item,
        TranscriptItem::UserMessage(message) if message.text.starts_with("old context")
    )));
}

#[test]
fn select_compaction_suffix_keeps_active_user_turn_and_tool_work() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("old context")),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "old answer".to_string(),
            phase: None,
        }),
        TranscriptItem::UserMessage(UserMessage::text("current prompt")),
        TranscriptItem::ToolCall(roder_api::transcript::ToolCallRecord {
            id: "call-1".to_string(),
            name: "read".to_string(),
            arguments: "{}".to_string(),
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call-1".to_string(),
            name: Some("read".to_string()),
            result: "file contents".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];
    let suffix = split_transcript_for_summarization(&items).tail;
    assert_eq!(suffix.len(), 3);
    assert!(matches!(
        &suffix[0],
        TranscriptItem::UserMessage(message) if message.text == "current prompt"
    ));
}

#[test]
fn repeat_compaction_is_blocked_after_summary_exists() {
    let items = vec![
        build_compaction_record("already compacted".to_string()),
        TranscriptItem::UserMessage(UserMessage::text("continue")),
    ];
    let options = CompactionOptions {
        allow_repeat: false,
        ..CompactionOptions::default()
    };
    assert!(!should_compact_transcript(&items, None, Some(1), &options));
}

#[test]
fn context_failure_forces_repeat_compaction() {
    let items = vec![
        build_compaction_record("already compacted".to_string()),
        TranscriptItem::Error(ErrorRecord {
            message: "Prompt is too long".to_string(),
        }),
    ];
    let options = CompactionOptions {
        allow_repeat: false,
        ..CompactionOptions::default()
    };
    assert!(should_compact_transcript(&items, None, Some(1), &options));
}

#[test]
fn prune_masks_old_tool_outputs_outside_protect_window() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("start")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "old".to_string(),
            name: Some("grep".to_string()),
            result: "x".repeat(120_000),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::UserMessage(UserMessage::text("current")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "recent-buffer".to_string(),
            name: Some("read".to_string()),
            result: "y".repeat(180_000),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "new".to_string(),
            name: Some("read".to_string()),
            result: "fresh output".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];
    let pruned = prune_tool_outputs_in_transcript(items);
    assert_eq!(pruned.pruned_tool_count, 1);
    assert!(pruned.tokens_saved >= TOOL_OUTPUT_PRUNE_MIN_SAVINGS_TOKENS);
    assert!(pruned.items.iter().any(|item| matches!(
        item,
        TranscriptItem::ToolResult(result)
            if result.id == "old" && result.result.contains(PRUNED_TOOL_OUTPUT_NOTICE)
    )));
    assert!(matches!(
        pruned.items.last(),
        Some(TranscriptItem::ToolResult(result)) if result.result == "fresh output"
    ));
    let again = prune_tool_outputs_in_transcript(pruned.items);
    assert_eq!((again.pruned_tool_count, again.tokens_saved), (0, 0));
}

#[test]
fn hysteresis_blocks_recompact_until_growth() {
    let items = vec![
        build_compaction_record("summary".to_string()),
        TranscriptItem::UserMessage(UserMessage::text("x".repeat(10_000))),
    ];
    let estimated = estimate_prompt_tokens(&items, ToolImages::Forwarded);
    let options = CompactionOptions {
        allow_repeat: true,
        hysteresis_baseline: Some(estimated),
        ..CompactionOptions::default()
    };
    assert_eq!(
        compaction_skip_reason(
            &items,
            None,
            Some(estimated.saturating_sub(1)),
            &options,
            ToolImages::Forwarded
        ),
        Some(CompactionSkipReason::Hysteresis)
    );
}

#[test]
fn split_transcript_for_summarization_keeps_only_active_suffix() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("old".repeat(100))),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "old answer".repeat(100),
            phase: None,
        }),
        TranscriptItem::UserMessage(UserMessage::text("current prompt")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "tool-1".to_string(),
            name: Some("read".to_string()),
            result: "tail".to_string(),
            display_payload: None,
            is_error: false,
        }),
    ];
    let split = split_transcript_for_summarization(&items);
    assert!(!split.head.is_empty());
    assert!(split.tail.iter().any(|item| matches!(
        item,
        TranscriptItem::UserMessage(message) if message.text == "current prompt"
    )));
    assert!(split
        .head
        .iter()
        .all(|item| !matches!(item, TranscriptItem::UserMessage(message) if message.text == "current prompt")));
}

#[test]
fn llm_summary_must_be_smaller_than_head() {
    let head = vec![TranscriptItem::UserMessage(UserMessage::text(
        "x".repeat(10_000),
    ))];
    let images = ToolImages::Forwarded;
    assert!(!accept_llm_compaction_summary(
        &head,
        &"short".repeat(10_000),
        images
    ));
    assert!(accept_llm_compaction_summary(
        &head,
        "short snapshot",
        images
    ));
}
