use roder_api::lifecycle::{TurnCleanupState, TurnLifecycleRecord};
use roder_protocol::{ThreadStatus, Turn};
use time::OffsetDateTime;

use super::*;

#[test]
fn pi_compaction_marker_does_not_hide_retained_history() {
    let mut items: Vec<ResumeItem> = (0..RESUME_VISIBLE_TAIL_ITEMS + 2)
        .map(|i| Item::AgentMessage {
            id: format!("reply-{i}"),
            text: format!("Reply {i}"),
            phase: None,
            status: Some(roder_protocol::ThreadItemStatus::Completed),
        })
        .map(ResumeItem::from)
        .collect();
    items.push(
        Item::Compaction {
            id: "compaction".into(),
            summary: "Pi summary".into(),
            status: Some(roder_protocol::ThreadItemStatus::Completed),
        }
        .into(),
    );

    let (older, visible) = split_resume_items(items.clone(), false);
    assert_eq!(older.len(), 3);
    assert_eq!(visible.len(), RESUME_VISIBLE_TAIL_ITEMS);
    assert!(matches!(&visible[0].item, Item::AgentMessage { id, .. } if id == "reply-3"));
    assert!(matches!(
        visible.last().unwrap().item,
        Item::Compaction { .. }
    ));

    let (_, native_tail) = split_resume_items(items, true);
    assert!(native_tail.is_empty());
}

fn test_thread(items: Vec<Item>) -> Thread {
    Thread {
        id: "thread-a".to_string(),
        preview: String::new(),
        tool_allowlist: Vec::new(),
        service_tier: None,
        developer_instructions: None,
        external_tools: Vec::new(),
        runner: None,
        parent_thread_id: None,
        workspace_fork: None,
        model_provider: "mock".to_string(),
        model: "mock".to_string(),
        selection_mode: None,
        created_at: 0,
        updated_at: 0,
        status: ThreadStatus {
            kind: "idle".to_string(),
            active_turn_id: None,
            active_flags: Vec::new(),
        },
        cwd: "/tmp".to_string(),
        workspace_id: None,
        root_id: None,
        name: None,
        message_count: None,
        usage: None,
        turns: Some(vec![Turn {
            id: "turn-a".to_string(),
            items,
            items_view: "all".to_string(),
            status: "completed".to_string(),
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            usage: None,
            finish_reason: None,
        }]),
    }
}

fn user_message(text: &str) -> Item {
    Item::UserMessage {
        id: "userMessage-id".to_string(),
        text: text.to_string(),
        images: Vec::new(),
        status: Some(ThreadItemStatus::Completed),
    }
}

fn agent_message(text: &str) -> Item {
    Item::AgentMessage {
        id: "agentMessage-id".to_string(),
        text: text.to_string(),
        phase: None,
        status: Some(ThreadItemStatus::Completed),
    }
}

#[test]
fn native_completed_reply_survives_split_pages_and_reused_item_ids() {
    let mut app = crate::app::tests::test_app();
    let mut tail = test_thread(vec![agent_message("answer")]);
    tail.turns.as_mut().unwrap()[0].duration_ms = Some(615_000);
    app.apply_resumed_thread(tail, TurnLifecycleSnapshot::default(), Some("older".into()));
    let resumed = app.timeline.native_messages(app.theme);
    assert_eq!(
        resumed[0].completed_reply,
        Some(NativeCompletedReply {
            saved_turn: Some(Arc::from("turn-a")),
            elapsed: Some(Duration::from_secs(615))
        })
    );

    let mut page = test_thread(vec![
        user_message("question"),
        Item::AgentMessage {
            id: "progress".into(),
            text: "checking".into(),
            phase: None,
            status: None,
        },
        agent_message("duplicate answer"),
    ]);
    let mut earlier = test_thread(vec![
        user_message("earlier question"),
        agent_message("earlier answer"),
    ])
    .turns
    .unwrap()
    .pop()
    .unwrap();
    earlier.id = "turn-previous".into();
    page.turns.as_mut().unwrap().insert(0, earlier);
    app.apply_older_resume_page(ThreadHistoryReadResult {
        thread: Some(page),
        before: None,
        has_more: false,
    })
    .unwrap();
    let rows = app.timeline.native_messages(app.theme);
    assert_eq!(rows.len(), 5);
    assert_eq!(
        rows[1].completed_reply,
        Some(NativeCompletedReply {
            saved_turn: Some(Arc::from("turn-previous")),
            elapsed: None
        })
    );
    assert_eq!(rows[3].text, "checking");
    assert!(rows[3].completed_reply.is_none());
    assert!(Arc::ptr_eq(&resumed[0], &rows[4]));
}

#[test]
fn native_completed_reply_keeps_adjacent_unphased_messages_distinct() {
    let mut app = crate::app::tests::test_app();
    app.apply_thread(test_thread(vec![
        user_message("question"),
        Item::AgentMessage {
            id: "progress".into(),
            text: "checking".into(),
            phase: None,
            status: None,
        },
        agent_message("answer"),
    ]));
    let rows = app.timeline.native_messages(app.theme);
    assert_eq!(rows.len(), 3);
    assert!(rows[1].completed_reply.is_none());
    assert_eq!(rows[2].text, "answer");
    assert!(rows[2].completed_reply.is_some());
}

#[test]
fn native_completed_reply_excludes_unsuccessful_active_and_commentary_turns() {
    let mut app = crate::app::tests::test_app();
    for status in ["failed", "interrupted", "inProgress", "completed"] {
        let mut thread = test_thread(vec![user_message("question"), agent_message("partial")]);
        thread.turns.as_mut().unwrap()[0].status = status.into();
        if status == "completed" {
            thread.status.active_turn_id = Some("turn-a".into());
        }
        app.apply_thread(thread);
        assert!(
            app.timeline.native_messages(app.theme)[1]
                .completed_reply
                .is_none()
        );
    }
    app.apply_thread(test_thread(vec![
        user_message("question"),
        Item::AgentMessage {
            id: "progress".into(),
            text: "checking".into(),
            phase: Some("commentary".into()),
            status: None,
        },
    ]));
    assert!(
        app.timeline.native_messages(app.theme)[1]
            .completed_reply
            .is_none()
    );
}

fn reasoning(text: &str) -> Item {
    Item::Reasoning {
        id: "reasoning-id".to_string(),
        summary: Vec::new(),
        content: vec![text.to_string()],
        status: Some(ThreadItemStatus::Completed),
    }
}

#[test]
fn derives_resume_title_from_first_user_message() {
    let thread = test_thread(vec![user_message("explain this repository")]);

    assert_eq!(
        title_from_thread(&thread).as_deref(),
        Some("explain this repository")
    );
}

#[test]
fn counts_user_and_assistant_messages_only() {
    let thread = test_thread(vec![
        user_message("hi"),
        agent_message("hello"),
        reasoning("thinking"),
    ]);

    assert_eq!(message_count_from_thread(&thread), 2);
}

#[test]
fn detects_threads_with_user_messages() {
    let with_user = test_thread(vec![user_message("hi")]);
    let assistant_only = test_thread(vec![agent_message("hello")]);

    assert!(thread_has_user_message(&with_user));
    assert!(!thread_has_user_message(&assistant_only));
}

#[test]
fn recovery_warning_reports_reconciled_turns_and_corrupt_records() {
    let lifecycle = TurnLifecycleSnapshot {
        records: vec![TurnLifecycleRecord::new(
            "thread-a".to_string(),
            "turn-a".to_string(),
            TurnLifecycleState::RecoveryNeeded,
            TurnCleanupState::Unknown,
            None,
            OffsetDateTime::UNIX_EPOCH,
        )],
        corrupt_record_count: 2,
    };

    let warning = lifecycle_recovery_warning("thread-a", &lifecycle)
        .expect("recovery state should be visible");

    assert!(warning.contains("1 turn was reconciled"));
    assert!(warning.contains("2 corrupt lifecycle records were skipped"));
    assert!(warning.contains("roder thread lifecycle thread-a --json"));
}

#[test]
fn recovery_warning_is_absent_without_recovery_diagnostics() {
    assert!(lifecycle_recovery_warning("thread-a", &TurnLifecycleSnapshot::default()).is_none());
}
