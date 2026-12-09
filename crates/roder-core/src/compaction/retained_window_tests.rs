//! A stored summary carries the window it kept; replay puts it back.
use roder_api::transcript::{
    AssistantMessage, ContextCompactionRecord, TranscriptItem, UserMessage,
};

use super::*;

fn user(text: &str) -> TranscriptItem {
    TranscriptItem::UserMessage(UserMessage::text(text))
}

fn say(text: &str) -> TranscriptItem {
    TranscriptItem::AssistantMessage(AssistantMessage {
        text: text.to_string(),
        phase: None,
    })
}

#[test]
fn replay_puts_the_retained_window_between_the_summary_and_later_items() {
    let retained = vec![user("task"), say("newest round")];
    // Stored order: the turn's items, then the summary, then later rounds.
    let stored = vec![
        user("task"),
        say("old round"),
        say("newest round"),
        stored_compaction_record("summary", &retained),
        say("after the summary"),
    ];
    assert_eq!(
        trim_to_last_compaction_boundary(stored),
        vec![
            build_compaction_record("summary".to_string()),
            user("task"),
            say("newest round"),
            say("after the summary"),
        ]
    );
}

#[test]
fn only_the_latest_summary_expands() {
    let stored = vec![
        stored_compaction_record("first", &[user("first task")]),
        say("between"),
        stored_compaction_record("second", &[user("second task")]),
        say("after"),
    ];
    assert_eq!(
        trim_to_last_compaction_boundary(stored),
        vec![
            build_compaction_record("second".to_string()),
            user("second task"),
            say("after"),
        ]
    );
}

#[test]
fn a_summary_without_a_window_replays_alone() {
    let stored = vec![
        user("task"),
        build_compaction_record("summary".to_string()),
        say("after"),
    ];
    assert_eq!(
        trim_to_last_compaction_boundary(stored),
        vec![build_compaction_record("summary".to_string()), say("after")]
    );
}

#[test]
fn an_empty_window_is_not_serialized() {
    let bare = serde_json::to_value(ContextCompactionRecord::new("summary")).unwrap();
    assert_eq!(bare, serde_json::json!({"summary": "summary"}));
    let record: ContextCompactionRecord = serde_json::from_value(bare).unwrap();
    assert!(record.retained_window.is_empty());

    let stored = stored_compaction_record("summary", &[user("task")]);
    let round_trip: TranscriptItem =
        serde_json::from_value(serde_json::to_value(&stored).unwrap()).unwrap();
    assert_eq!(round_trip, stored);
}

#[test]
fn the_stable_head_counts_only_while_it_leads_the_window() {
    let head = vec![user("skills"), user("workspace rules")];
    let mut window = head.clone();
    window.push(user("task"));
    assert_eq!(stable_head_len(&window, &head), 2);
    assert_eq!(stable_head_len(&window[1..], &head), 0);
    assert_eq!(stable_head_len(&window, &[]), 0);
}
