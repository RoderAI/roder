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
    let suffix = select_compaction_suffix(&items);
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
    let pruned = prune_tool_outputs_in_transcript(&items);
    assert_eq!(pruned.pruned_tool_count, 1);
    assert!(pruned.tokens_saved >= TOOL_OUTPUT_PRUNE_MIN_SAVINGS_TOKENS);
    assert!(pruned.items.iter().any(|item| matches!(
        item,
        TranscriptItem::ToolResult(result)
            if result.id == "old"
                && result.result == format!("{PRUNED_TOOL_OUTPUT_PREFIX} grep; 120000 bytes, 1 lines]")
    )));
    assert!(matches!(
        pruned.items.last(),
        Some(TranscriptItem::ToolResult(result)) if result.result == "fresh output"
    ));
}

#[test]
fn prune_and_reduce_notices_report_facts_without_advice() {
    let old_output = "line\n".repeat(30_000);
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("start")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "old".to_string(),
            name: Some("exec_command".to_string()),
            result: old_output.clone(),
            display_payload: None,
            is_error: false,
        }),
        TranscriptItem::UserMessage(UserMessage::text("current")),
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "recent".to_string(),
            name: Some("read".to_string()),
            result: "y".repeat(180_000),
            display_payload: None,
            is_error: false,
        }),
    ];

    let pruned = prune_tool_outputs_in_transcript(&items);
    let TranscriptItem::ToolResult(old) = &pruned.items[1] else {
        panic!("expected the pruned tool result");
    };
    assert_eq!(
        old.result,
        "[tool output pruned from context: exec_command; 150000 bytes, 30000 lines]"
    );

    let mut reduced_items = items.clone();
    assert_eq!(reduce_native_compaction_tool_outputs(&mut reduced_items), 2);
    let TranscriptItem::ToolResult(recent) = &reduced_items[3] else {
        panic!("expected the reduced tool result");
    };
    let notice = recent.result.lines().last().unwrap();
    let kept = recent.result.len() - notice.len() - 1;
    assert_eq!(
        notice,
        format!(
            "[tool output pruned from context: read; kept first {kept} of 180000 bytes, 1 lines total]"
        )
    );
    assert!(recent.result.len() <= 16_000);

    for item in pruned.items.iter().chain(&reduced_items) {
        if let TranscriptItem::ToolResult(result) = item {
            assert!(!result.result.contains("rerun"), "{}", result.result);
        }
    }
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
    let split = split_keeping_turn(&items);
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

/// Ten finished turns with uniquely tagged messages, then an active turn.
pub(super) fn tagged_history() -> (Vec<TranscriptItem>, Vec<String>) {
    let mut items = Vec::new();
    let mut tags = Vec::new();
    for turn in 0..10 {
        let user = format!("TAG-USER-{turn}");
        let answer = format!("TAG-ANSWER-{turn}");
        let tool = format!("TAG-TOOL-{turn}");
        items.push(TranscriptItem::UserMessage(UserMessage::text(format!(
            "{user} {}",
            "please work on it ".repeat(40)
        ))));
        items.push(TranscriptItem::ToolResult(ToolResultRecord {
            id: format!("call-{turn}"),
            name: Some("read".to_string()),
            result: format!("{tool} {}", "file contents ".repeat(60)),
            display_payload: None,
            is_error: false,
        }));
        items.push(TranscriptItem::AssistantMessage(AssistantMessage {
            text: format!("{answer} {}", "done with that ".repeat(40)),
            phase: None,
        }));
        tags.extend([user, tool, answer]);
    }
    items.push(TranscriptItem::UserMessage(UserMessage::text(
        "TAG-ACTIVE current prompt",
    )));
    tags.push("TAG-ACTIVE".to_string());
    (items, tags)
}

#[test]
fn compaction_split_represents_every_item_in_summary_input_or_suffix() {
    let (items, tags) = tagged_history();
    let split = split_keeping_turn(&items);
    assert_eq!(split.head.len() + split.tail.len(), items.len());
    assert_eq!(split.head[..], items[..split.head.len()]);
    assert_eq!(split.tail[..], items[split.head.len()..]);

    let prompt = build_compaction_summary_prompt(&split.head, None, None);
    let tail_text = serde_json::to_string(&split.tail).unwrap();
    let missing: Vec<_> = tags
        .iter()
        .filter(|tag| !prompt.contains(tag.as_str()) && !tail_text.contains(tag.as_str()))
        .collect();
    assert!(missing.is_empty(), "dropped from compaction: {missing:?}");
    // The newest finished turn sits right before the suffix and must reach
    // the summarizer, not just the oldest part of the head.
    assert!(prompt.contains("TAG-ANSWER-9"));
}

#[test]
fn compaction_split_without_prior_turns_summarizes_and_keeps_everything() {
    let items = vec![
        TranscriptItem::UserMessage(UserMessage::text("only prompt")),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "working".to_string(),
            phase: None,
        }),
    ];
    let split = split_keeping_turn(&items);
    assert_eq!(split.head, items);
    assert_eq!(split.tail, items);
    assert!(split_keeping_turn(&[]).head.is_empty());
}

/// Split without a cut inside the active turn.
pub(super) fn split_keeping_turn(items: &[TranscriptItem]) -> CompactionSplit {
    split_transcript_for_summarization(
        items,
        RetentionPolicy {
            turn_prompt: None,
            recent_round_tokens: u32::MAX,
        },
        ToolImages::Forwarded,
    )
}
