use super::*;
use crate::inference::ModelSelection;

#[test]
fn synthetic_event_thread_ids_are_reserved_production_ids() {
    assert!(is_synthetic_event_thread_id("app-server"));
    assert!(is_synthetic_event_thread_id("runtime"));
    assert!(is_synthetic_event_thread_id("thread-workflow"));

    assert!(!is_synthetic_event_thread_id("thread-discovery"));
    assert!(!is_synthetic_event_thread_id("thread-plan"));
    assert!(!is_synthetic_event_thread_id("thread-process"));
    assert!(!is_synthetic_event_thread_id("thread-1"));
}

#[test]
fn thread_fork_metadata_is_additive_for_legacy_records() {
    // A legacy thread record without any fork fields still deserializes.
    let legacy = serde_json::json!({
        "thread_id": "thread-old",
        "title": null,
        "workspace": "/workspace",
        "provider": null,
        "model": null,
        "created_at": "1970-01-01T00:00:00Z",
        "updated_at": "1970-01-01T00:00:00Z",
        "message_count": 3
    });
    let metadata: ThreadMetadata = serde_json::from_value(legacy).unwrap();
    assert!(metadata.parent_thread_id.is_none());
    assert!(metadata.forked_from_turn_id.is_none());
    assert!(metadata.workspace_fork.is_none());

    // Non-forked threads serialize without any fork keys.
    let value = serde_json::to_value(&metadata).unwrap();
    assert!(value.get("parentThreadId").is_none());
    assert!(value.get("parent_thread_id").is_none());
    assert!(value.get("workspace_fork").is_none());
}

#[test]
fn thread_fork_metadata_round_trips_workspace_fork_provenance() {
    let fork = crate::forks::WorkspaceFork {
        ownership: Some(crate::forks::ForkOwnership {
            creator_thread_id: Some("parent-thread".into()),
            owner_thread_id: Some("fork-thread".into()),
        }),
        id: "/repo/.roder/worktrees/parser-experiment".to_string(),
        provider_id: "git-worktree".to_string(),
        source_workspace: std::path::PathBuf::from("/repo"),
        workspace: std::path::PathBuf::from("/repo/.roder/worktrees/parser-experiment"),
        status: crate::forks::ForkStatus::Active,
        provenance: crate::forks::ForkProvenance {
            branch: Some("roder/fork/parser-experiment".to_string()),
            source_branch: Some("main".to_string()),
            source_commit: Some("abc123".to_string()),
            snapshot_id: None,
            session_id: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        },
        cleanup: crate::forks::ForkCleanupPolicy::Explicit,
        metadata: serde_json::json!({}),
    };
    let value = serde_json::to_value(&fork).unwrap();
    assert_eq!(value["providerId"], "git-worktree");
    assert_eq!(value["status"], "active");
    assert_eq!(value["cleanup"], "explicit");
    assert_eq!(value["provenance"]["sourceCommit"], "abc123");

    let round_trip: crate::forks::WorkspaceFork = serde_json::from_value(value).unwrap();
    assert_eq!(round_trip, fork);

    // A detached-HEAD fork keeps clear provenance without a branch name.
    let detached = crate::forks::WorkspaceFork {
        provenance: crate::forks::ForkProvenance {
            source_branch: None,
            ..fork.provenance.clone()
        },
        ..fork
    };
    let value = serde_json::to_value(&detached).unwrap();
    assert!(value["provenance"].get("sourceBranch").is_none());
}

#[test]
fn thread_metadata_timestamps_serialize_as_rfc3339_strings() {
    let value = serde_json::to_value(ThreadMetadata {
        thread_id: "thread-a".to_string(),
        title: None,
        workspace: "/workspace".to_string(),
        workspace_id: None,
        root_id: None,
        provider: None,
        model: None,
        selection_mode: None,
        tool_allowlist: Vec::new(),
        service_tier: None,
        developer_instructions: None,
        external_tools: Vec::new(),
        runner_destination: None,
        runner_state: None,
        runner_binding: None,
        parent_thread_id: None,
        forked_from_turn_id: None,
        workspace_fork: None,
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
        message_count: 0,
        usage: None,
    })
    .unwrap();

    assert_eq!(value["created_at"], "1970-01-01T00:00:00Z");
    assert_eq!(value["updated_at"], "1970-01-01T00:00:00Z");
    assert_eq!(value["workspace"], "/workspace");
}

#[test]
fn thread_metadata_deserializes_without_selection_mode() {
    let value = serde_json::json!({
        "thread_id": "thread-a",
        "title": null,
        "workspace": "/workspace",
        "provider": "codex",
        "model": "gpt-5.5",
        "created_at": "1970-01-01T00:00:00Z",
        "updated_at": "1970-01-01T00:00:00Z",
        "message_count": 0
    });

    let metadata = serde_json::from_value::<ThreadMetadata>(value).unwrap();

    assert_eq!(metadata.provider.as_deref(), Some("codex"));
    assert_eq!(metadata.model.as_deref(), Some("gpt-5.5"));
    assert_eq!(metadata.selection_mode, None);
}

#[test]
fn thread_metadata_round_trips_auto_selection_mode() {
    let metadata = ThreadMetadata {
        thread_id: "thread-a".to_string(),
        title: None,
        workspace: "/workspace".to_string(),
        workspace_id: None,
        root_id: None,
        provider: Some("codex".to_string()),
        model: Some("gpt-5.5".to_string()),
        selection_mode: Some(ModelSelectionMode::auto(
            "local-router:coding",
            "local-router",
            "Auto: Coding",
            ModelSelection::roder("codex", "gpt-5.5"),
            Some("coding".to_string()),
            Some("low".to_string()),
        )),
        tool_allowlist: Vec::new(),
        service_tier: None,
        developer_instructions: None,
        external_tools: Vec::new(),
        runner_destination: None,
        runner_state: None,
        runner_binding: None,
        parent_thread_id: None,
        forked_from_turn_id: None,
        workspace_fork: None,
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
        message_count: 0,
        usage: None,
    };

    let value = serde_json::to_value(&metadata).unwrap();
    let round_trip = serde_json::from_value::<ThreadMetadata>(value).unwrap();

    assert_eq!(round_trip, metadata);
}

#[test]
fn thread_metadata_requires_workspace_when_deserializing() {
    let value = serde_json::json!({
        "thread_id": "thread-a",
        "title": null,
        "provider": null,
        "model": null,
        "created_at": "1970-01-01T00:00:00Z",
        "updated_at": "1970-01-01T00:00:00Z",
        "message_count": 0
    });

    let result = serde_json::from_value::<ThreadMetadata>(value);

    assert!(result.is_err());
}

#[test]
fn thread_metadata_rejects_blank_or_relative_workspace_when_deserializing() {
    for workspace in ["", "project"] {
        let value = serde_json::json!({
            "thread_id": "thread-a",
            "title": null,
            "workspace": workspace,
            "provider": null,
            "model": null,
            "created_at": "1970-01-01T00:00:00Z",
            "updated_at": "1970-01-01T00:00:00Z",
            "message_count": 0
        });

        let result = serde_json::from_value::<ThreadMetadata>(value);

        assert!(result.is_err(), "workspace {workspace:?} should fail");
    }
}

#[test]
fn thread_usage_metadata_accumulates_cache_hit_rate() {
    let mut usage = ThreadUsageMetadata::default();

    usage.add_token_usage(
        &TokenUsage::new(100, 10, 110)
            .with_cached_prompt_tokens(92)
            .with_cache_creation_prompt_tokens(5),
    );
    usage.add_token_usage(
        &TokenUsage::new(50, 5, 55)
            .with_cached_prompt_tokens(43)
            .with_cache_creation_prompt_tokens(3),
    );

    assert_eq!(usage.prompt_tokens, 150);
    assert_eq!(usage.cached_prompt_tokens, 135);
    assert_eq!(usage.cache_creation_prompt_tokens, 8);
    assert!((usage.cache_hit_rate.unwrap() - 0.9).abs() < f64::EPSILON);
}

#[test]
fn thread_item_events_replay_reasoning_and_final_answer_into_stable_items() {
    let timestamp = OffsetDateTime::UNIX_EPOCH;
    let events = vec![
        ThreadItemEvent {
            seq: 1,
            event_id: "event-1".to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            timestamp,
            event: ThreadItemEventKind::ItemStarted {
                item: ThreadItem::Reasoning {
                    id: "turn-1-agent-reasoning".to_string(),
                    summary: Vec::new(),
                    content: vec![String::new()],
                    status: Some(ThreadItemStatus::InProgress),
                },
            },
        },
        ThreadItemEvent {
            seq: 2,
            event_id: "event-2".to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            timestamp,
            event: ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-agent-reasoning".to_string(),
                delta: ThreadItemDelta::ReasoningText {
                    delta: "Inspecting".to_string(),
                    content_index: 0,
                },
            },
        },
        ThreadItemEvent {
            seq: 3,
            event_id: "event-3".to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            timestamp,
            event: ThreadItemEventKind::ItemDelta {
                item_id: "turn-1-agent-final_answer".to_string(),
                delta: ThreadItemDelta::AgentMessageText {
                    delta: "Done".to_string(),
                    phase: Some("final_answer".to_string()),
                },
            },
        },
        ThreadItemEvent {
            seq: 4,
            event_id: "event-4".to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            timestamp,
            event: ThreadItemEventKind::ItemCompleted {
                item: ThreadItem::AgentMessage {
                    id: "turn-1-agent-final_answer".to_string(),
                    text: "Done.".to_string(),
                    phase: Some("final_answer".to_string()),
                    status: Some(ThreadItemStatus::Completed),
                },
            },
        },
    ];

    let turns = project_thread_item_events(&events);

    assert_eq!(turns.len(), 1);
    assert_eq!(turns[0].turn_id, "turn-1");
    assert_eq!(
        turns[0].items,
        vec![
            ThreadItem::Reasoning {
                id: "turn-1-agent-reasoning".to_string(),
                summary: Vec::new(),
                content: vec!["Inspecting".to_string()],
                status: Some(ThreadItemStatus::InProgress),
            },
            ThreadItem::AgentMessage {
                id: "turn-1-agent-final_answer".to_string(),
                text: "Done.".to_string(),
                phase: Some("final_answer".to_string()),
                status: Some(ThreadItemStatus::Completed),
            }
        ]
    );
}
