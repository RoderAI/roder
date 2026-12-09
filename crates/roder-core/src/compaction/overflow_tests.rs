//! Overflow handling keeps the task and the newest work.
use roder_api::transcript::{
    AssistantMessage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};

use super::*;

fn user(text: &str) -> TranscriptItem {
    TranscriptItem::UserMessage(UserMessage::text(text))
}

fn call(id: &str) -> TranscriptItem {
    TranscriptItem::ToolCall(ToolCallRecord {
        id: id.to_string(),
        name: "exec_command".to_string(),
        arguments: "{}".to_string(),
    })
}

fn result(id: &str, text: String) -> TranscriptItem {
    TranscriptItem::ToolResult(ToolResultRecord {
        id: id.to_string(),
        name: Some("exec_command".to_string()),
        result: text,
        display_payload: None,
        is_error: false,
    })
}

fn history(rounds: usize, output_bytes: usize) -> Vec<TranscriptItem> {
    let mut items = vec![user("ORIGINAL TASK: port the parser")];
    for round in 0..rounds {
        let id = format!("call-{round}");
        items.push(TranscriptItem::AssistantMessage(AssistantMessage {
            text: format!("step {round}"),
            phase: None,
        }));
        items.push(call(&id));
        items.push(result(
            &id,
            format!("out-{round} {}", "y".repeat(output_bytes)),
        ));
    }
    items.push(user("now run the tests"));
    items
}

#[test]
fn fitting_the_summary_input_keeps_the_original_task_and_newest_items() {
    let head = history(20, 2_000);
    let full = summary_input_len(&head);
    let fitted = fit_summary_head(&head, full / 2).expect("something to remove");
    let rendered = summary_input_len(&fitted.items);
    assert!(rendered <= full / 2, "{rendered} > {}", full / 2);
    assert_eq!(fitted.items[0], head[0], "the original task stays first");
    assert!(fitted.items.contains(&user("now run the tests")));
    assert_eq!(fitted.items.last(), head.last());
    // The newest round is complete.
    assert!(fitted.items.contains(&head[head.len() - 2]));
    assert!(
        fitted
            .omitted
            .contains("older tool outputs replaced by size notes")
    );
}

#[test]
fn fitting_removes_older_items_when_size_notes_are_not_enough() {
    let head = history(40, 200);
    let full = summary_input_len(&head);
    let fitted = fit_summary_head(&head, full / 8).expect("something to remove");
    assert!(summary_input_len(&fitted.items) <= full / 8);
    assert_eq!(fitted.items[0], head[0]);
    assert!(
        fitted.omitted.contains("older items removed"),
        "{}",
        fitted.omitted
    );
    assert!(fitted.items.len() < head.len());
}

#[test]
fn fitting_reports_none_when_only_user_messages_remain() {
    let head = vec![user("task"), user("more")];
    assert_eq!(fit_summary_head(&head, 1), None);
}

#[test]
fn context_retry_prunes_older_outputs_then_trims_the_newest() {
    let mut items = history(3, 40_000);
    items.pop();
    assert_eq!(shrink_for_context_retry(&mut items), 2);
    assert!(
        matches!(&items[3], TranscriptItem::ToolResult(r) if r.result.starts_with(PRUNED_TOOL_OUTPUT_PREFIX))
    );
    let newest = items.len() - 1;
    assert!(matches!(&items[newest], TranscriptItem::ToolResult(r) if r.result.len() > 40_000));

    assert_eq!(shrink_for_context_retry(&mut items), 1);
    let TranscriptItem::ToolResult(kept) = &items[newest] else {
        panic!("newest result moved");
    };
    assert!(kept.result.len() <= 16_000, "{}", kept.result.len());
    assert!(kept.result.ends_with('y'), "the tail is kept");
    assert_eq!(items[0], user("ORIGINAL TASK: port the parser"));
    // Nothing was removed, so every call keeps its result.
    assert_eq!(items.len(), 10);
    assert_eq!(shrink_for_context_retry(&mut items), 0);
}
