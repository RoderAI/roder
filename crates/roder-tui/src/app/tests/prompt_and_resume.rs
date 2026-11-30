use super::*;

#[tokio::test]
async fn remote_slash_command_starts_stops_and_displays_qr() {
    let mut app = test_app();
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let pairing_dir = std::env::temp_dir().join(format!(
        "roder-remote-slash-pairing-{}-{unique}",
        std::process::id()
    ));
    app.remote_panel = app
        .remote_panel
        .with_pairing_path(pairing_dir.join("remote-pairing.json"));

    app.run_remote_slash_command("start").await;
    assert!(app.remote_panel.is_running());
    let rendered = rendered_timeline_text(&mut app);
    assert!(rendered.contains("Remote app-server: running"));
    assert!(rendered.contains("QR:"));
    assert!(rendered.contains("roder://connect"));

    app.run_remote_slash_command("stop").await;
    assert!(!app.remote_panel.is_running());
    let rendered = rendered_timeline_text(&mut app);
    assert!(rendered.contains("Remote app-server: stopped"));
    std::fs::remove_dir_all(pairing_dir).unwrap();
}

#[test]
fn resumed_task_ledger_tool_result_restores_plan_panel() {
    let mut app = test_app();
    let thread = Thread {
        id: "thread-ledger".to_string(),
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
            id: "turn-ledger".to_string(),
            items: vec![Item::ToolExecution {
                id: "tool-ledger".to_string(),
                tool_call_id: "tool-ledger".to_string(),
                tool_name: "task_ledger.update".to_string(),
                status: ThreadItemStatus::Completed,
                input: None,
                output: Some(
                    "Task ledger: 1/2 completed\n- completed: Inspect [inspect]\n- in_progress: Verify [verify]"
                        .to_string(),
                ),
                error: None,
            }],
            items_view: "all".to_string(),
            status: "completed".to_string(),
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            usage: None,
            finish_reason: None,
        }]),
    };

    app.apply_thread(thread);

    assert!(app.plan_panel.is_visible());
    assert_eq!(app.plan_panel.len(), 2);
    assert_eq!(app.plan_panel.completed_count(), 1);
}

#[test]
fn apply_thread_scrolls_resumed_history_to_bottom() {
    let mut app = test_app();
    for index in 0..20 {
        app.timeline.push_system(format!("stale event {index}"));
    }
    app.timeline.render(app.theme, Rect::new(0, 0, 80, 5));
    app.timeline.focus_latest();
    assert!(
        app.timeline
            .handle_key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE))
    );

    let thread = Thread {
        id: "thread-resume-bottom".to_string(),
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
            id: "turn-resume-bottom".to_string(),
            items: vec![
                Item::UserMessage {
                    id: "user-resume-bottom".to_string(),
                    text: "previous prompt".to_string(),
                    images: Vec::new(),
                    status: None,
                },
                Item::AgentMessage {
                    id: "agent-resume-bottom".to_string(),
                    text: (0..16)
                        .map(|index| format!("resumed assistant line {index}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                    phase: None,
                    status: None,
                },
            ],
            items_view: "all".to_string(),
            status: "completed".to_string(),
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            usage: None,
            finish_reason: None,
        }]),
    };

    app.apply_thread(thread);

    let render = app.timeline.render(app.theme, Rect::new(0, 0, 80, 5));
    assert!(render.scroll > 0);
    let rows = rendered_text_rows(&render.text, 80, 5, render.text_scroll);
    assert!(
        rows.iter()
            .any(|row| row.text.contains("resumed thread") && row.text.contains("saved item")),
        "visible rows: {rows:?}"
    );
    assert!(
        !rows.iter().any(|row| row.text.contains("stale event")),
        "visible rows: {rows:?}"
    );
}

#[test]
fn apply_thread_lazy_renders_recent_tail_for_long_resumes() {
    let mut app = test_app();
    let items = (0..220)
        .flat_map(|index| [test_user_item(index), test_agent_item(index)])
        .collect::<Vec<_>>();

    app.apply_thread(test_thread_with_items("thread-lazy-tail", items));

    assert!(app.resume_history.has_older_items());
    assert_eq!(app.resume_history.loaded_items, RESUME_VISIBLE_TAIL_ITEMS);
    assert_eq!(app.resume_history.total_items, 440);
    let render = app.timeline.render(app.theme, Rect::new(0, 0, 100, 8));
    let rows = rendered_text_rows(&render.text, 100, 8, render.text_scroll);
    assert!(rows.iter().any(|row| row.text.contains("reply 219")));
    assert!(!rows.iter().any(|row| row.text.contains("prompt 0")));
    assert!(
        rows.iter()
            .any(|row| row.text.contains("scroll up to load"))
    );
}

#[test]
fn apply_thread_keeps_recent_conversation_after_latest_compaction() {
    let mut app = test_app();
    let mut items = (0..180)
        .flat_map(|index| [test_user_item(index), test_agent_item(index)])
        .collect::<Vec<_>>();
    items.push(Item::Compaction {
        id: "compact-latest".to_string(),
        summary: "hidden compacted context".to_string(),
        status: None,
    });
    items.extend((180..190).flat_map(|index| [test_user_item(index), test_agent_item(index)]));

    app.apply_thread(test_thread_with_items("thread-lazy-compaction", items));

    assert_eq!(app.resume_history.loaded_items, 20);
    assert!(app.resume_history.has_older_items());
    let render = app.timeline.render(app.theme, Rect::new(0, 0, 100, 8));
    let rows = rendered_text_rows(&render.text, 100, 8, render.text_scroll);
    assert!(rows.iter().any(|row| row.text.contains("reply 189")));
    assert!(
        !rows
            .iter()
            .any(|row| row.text.contains("hidden compacted context"))
    );
}

#[test]
fn scrolling_to_top_loads_older_resume_history_batch() {
    let mut app = test_app();
    let items = (0..180)
        .flat_map(|index| [test_user_item(index), test_agent_item(index)])
        .collect::<Vec<_>>();
    app.apply_thread(test_thread_with_items("thread-lazy-load", items));
    app.timeline.render(app.theme, Rect::new(0, 0, 100, 8));
    let initial_older = app.resume_history.older_items.len();

    assert!(
        app.timeline
            .handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE))
    );
    app.timeline.render(app.theme, Rect::new(0, 0, 100, 8));
    app.load_older_resume_history_if_needed();

    assert_eq!(
        app.resume_history.older_items.len(),
        initial_older - RESUME_OLDER_BATCH_ITEMS
    );
    assert_eq!(
        app.resume_history.loaded_items,
        RESUME_VISIBLE_TAIL_ITEMS + RESUME_OLDER_BATCH_ITEMS
    );
    assert!(app.timeline.scroll_offset() > 0);
}

#[test]
fn apply_thread_omits_compaction_summaries_from_resumed_timeline() {
    let mut app = test_app();
    let thread = Thread {
        id: "thread-compaction".to_string(),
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
            id: "turn-compaction".to_string(),
            items: vec![
                Item::UserMessage {
                    id: "user-compaction".to_string(),
                    text: "continue".to_string(),
                    images: Vec::new(),
                    status: None,
                },
                Item::Compaction {
                    id: "compaction-summary".to_string(),
                    summary: "large hidden compaction summary".to_string(),
                    status: None,
                },
                Item::AgentMessage {
                    id: "agent-compaction".to_string(),
                    text: "visible reply".to_string(),
                    phase: None,
                    status: None,
                },
            ],
            items_view: "all".to_string(),
            status: "completed".to_string(),
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            usage: None,
            finish_reason: None,
        }]),
    };

    app.apply_thread(thread);

    let render = app.timeline.render(app.theme, Rect::new(0, 0, 100, 20));
    let rows = rendered_text_rows(&render.text, 100, 20, render.text_scroll);
    assert!(rows.iter().any(|row| row.text.contains("visible reply")));
    assert!(
        !rows
            .iter()
            .any(|row| row.text.contains("hidden compaction summary")),
        "visible rows: {rows:?}"
    );
}

#[test]
fn apply_thread_uses_protocol_active_turn_status() {
    let mut app = test_app();
    let running = Thread {
        id: "thread-running".to_string(),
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
            kind: "running".to_string(),
            active_turn_id: Some("turn-live".to_string()),
            active_flags: Vec::new(),
        },
        cwd: "/tmp".to_string(),
        workspace_id: None,
        root_id: None,
        name: None,
        message_count: None,
        usage: None,
        turns: None,
    };

    app.apply_thread(running);

    assert_eq!(app.active_turn_id.as_deref(), Some("turn-live"));

    let idle = Thread {
        id: "thread-idle".to_string(),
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
        turns: None,
    };

    app.apply_thread(idle);

    assert_eq!(app.active_turn_id, None);
}
