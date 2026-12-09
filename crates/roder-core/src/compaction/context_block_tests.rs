//! Context blocks stay with the turn they belong to through compaction.
use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};

use super::tests::split_keeping_turn;
use super::*;

#[test]
fn compaction_suffix_keeps_the_active_turn_context_and_summaries_skip_it() {
    use roder_api::context::ContextBlockKind;
    let block = |text: &str| {
        TranscriptItem::UserMessage(UserMessage::context_block(
            text,
            "entrypoints",
            ContextBlockKind::EntrypointHint,
        ))
    };
    let items = vec![
        block("old hint"),
        TranscriptItem::UserMessage(UserMessage::text("old task")),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "old answer".to_string(),
            phase: None,
        }),
        block("new hint"),
        TranscriptItem::UserMessage(UserMessage::text("new task")),
    ];
    assert_eq!(select_compaction_suffix(&items), items[3..].to_vec());
    let split = split_keeping_turn(&items);
    assert_eq!(split.tail, items[3..].to_vec());

    let summary = summarize_transcript(&items);
    assert!(summary.contains("old task"));
    assert!(!summary.contains("hint"), "{summary}");
    let prompt = build_compaction_summary_prompt(&split.head, None, None);
    assert!(prompt.contains("USER: old task"));
    assert!(!prompt.contains("old hint"), "{prompt}");
}
