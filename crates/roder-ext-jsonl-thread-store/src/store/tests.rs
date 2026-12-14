use std::path::PathBuf;

use roder_api::events::{EventEnvelope, EventSource, RoderEvent, ThreadId, TurnCompleted};
use roder_api::forks::{
    ForkCleanupPolicy, ForkOwnership, ForkProvenance, ForkStatus, WorkspaceFork,
};
use roder_api::inference::InferenceEvent;
use roder_api::thread::{
    ThreadItemDelta, ThreadItemEvent, ThreadItemEventKind, ThreadMetadata, ThreadStore,
};
use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};
use time::OffsetDateTime;
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;

use super::JsonlThreadStore;

pub(super) struct TestStore {
    root: PathBuf,
    pub(super) store: JsonlThreadStore,
}

impl TestStore {
    pub(super) fn new(prefix: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("roder-jsonl-{prefix}-{}", uuid::Uuid::new_v4()));
        let base_path = root.join("threads");
        Self {
            root,
            store: JsonlThreadStore { base_path },
        }
    }
}

impl Drop for TestStore {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn test_workspace(name: &str) -> String {
    std::env::temp_dir().join(name).display().to_string()
}

#[tokio::test]
async fn generated_thread_title_only_replaces_the_original_fallback() {
    let fixture = TestStore::new("title");
    let store = &fixture.store;
    let meta = test_metadata("first", Some("the prompt"), OffsetDateTime::now_utc());
    let id = meta.thread_id.clone();
    store.create_thread(meta.clone()).await.unwrap();
    assert!(
        store
            .replace_prompt_title(&id, "the\nprompt", "Fix UI flash")
            .await
            .unwrap()
    );
    let mut saved = store.list_threads().await.unwrap().pop().unwrap();
    assert_eq!(saved.title.as_deref(), Some("Fix UI flash"));
    assert_eq!(saved.updated_at, meta.updated_at);
    saved.title = Some("Manual name".into());
    store.update_thread_metadata(saved).await.unwrap();
    assert!(
        !store
            .replace_prompt_title(&id, "the prompt", "Late title")
            .await
            .unwrap()
    );
    assert_eq!(
        store
            .load_thread_metadata(&id)
            .await
            .unwrap()
            .unwrap()
            .title
            .as_deref(),
        Some("Manual name")
    );
}

pub(super) fn test_metadata(
    thread_id: &str,
    title: Option<&str>,
    timestamp: OffsetDateTime,
) -> ThreadMetadata {
    ThreadMetadata {
        thread_id: thread_id.to_string(),
        title: title.map(str::to_string),
        workspace: test_workspace("workspace"),
        workspace_id: None,
        root_id: None,
        provider: Some("mock".to_string()),
        model: Some("mock".to_string()),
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
        created_at: timestamp,
        updated_at: timestamp,
        message_count: 0,
        usage: None,
    }
}

pub(super) fn transcript_item_event(
    seq: u64,
    thread_id: &ThreadId,
    turn_id: &str,
    item: TranscriptItem,
    timestamp: OffsetDateTime,
) -> EventEnvelope {
    let item_type = match &item {
        TranscriptItem::UserMessage(_) => "user_message",
        TranscriptItem::AssistantMessage(_) => "assistant_message",
        TranscriptItem::ReasoningSummary(_) => "reasoning_summary",
        TranscriptItem::ToolCall(_) => "tool_call",
        TranscriptItem::ToolResult(_) => "tool_result",
        TranscriptItem::FileChange(_) => "file_change",
        TranscriptItem::ContextCompaction(_) => "context_compaction",
        TranscriptItem::Error(_) => "error",
        TranscriptItem::ProviderMetadata(_) => "provider_metadata",
    };
    EventEnvelope {
        event_id: format!("transcript-event-{seq}"),
        seq,
        timestamp,
        source: EventSource::Core,
        kind: "transcript.item_appended".to_string(),
        thread_id: Some(thread_id.clone()),
        turn_id: Some(turn_id.to_string()),
        event: RoderEvent::TranscriptItemAppended(roder_api::events::TranscriptItemAppended {
            thread_id: thread_id.clone(),
            turn_id: turn_id.to_string(),
            item_type: item_type.to_string(),
            item_index: Some(seq.saturating_sub(1) as usize),
            item: Some(item),
            timestamp,
        }),
    }
}

pub(super) async fn append_test_turn_item(
    store: &JsonlThreadStore,
    thread_id: &ThreadId,
    turn_id: &str,
    seq: u64,
    item: TranscriptItem,
    timestamp: OffsetDateTime,
) {
    store
        .append_event(
            thread_id,
            &transcript_item_event(seq, thread_id, turn_id, item, timestamp),
        )
        .await
        .unwrap();
}

async fn write_event_without_metadata(
    store: &JsonlThreadStore,
    thread_id: &ThreadId,
    envelope: &EventEnvelope,
) {
    let dir = store.thread_dir(thread_id);
    fs::create_dir_all(&dir).await.unwrap();
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("events.jsonl"))
        .await
        .unwrap();
    let mut line = serde_json::to_vec(envelope).unwrap();
    line.push(b'\n');
    file.write_all(&line).await.unwrap();
}

#[tokio::test]
async fn fork_metadata_round_trips_across_store_instances() {
    let env = TestStore::new("fork-roundtrip");
    let now = OffsetDateTime::UNIX_EPOCH;
    let checkout = env.root.join("parent-repo-worktree");
    fs::create_dir_all(&checkout).await.unwrap();
    let file = checkout.join("README.md");
    fs::write(&file, "keep this worktree").await.unwrap();
    let fork = WorkspaceFork {
        ownership: Some(ForkOwnership {
            creator_thread_id: Some("parent-thread".into()),
            owner_thread_id: Some("child-thread".into()),
        }),
        id: checkout.display().to_string(),
        provider_id: "git-worktree".to_string(),
        source_workspace: test_workspace("parent-repo").into(),
        workspace: checkout,
        status: ForkStatus::Active,
        provenance: ForkProvenance {
            branch: Some("roder/fork/experiment".to_string()),
            source_branch: Some("main".to_string()),
            source_commit: Some("abc123".to_string()),
            snapshot_id: None,
            session_id: None,
            created_at: now,
        },
        cleanup: ForkCleanupPolicy::Explicit,
        metadata: serde_json::json!({}),
    };
    let mut meta = test_metadata("child-thread", Some("Fork child"), now);
    meta.workspace = fork.workspace.display().to_string();
    meta.parent_thread_id = Some("parent-thread".to_string());
    meta.forked_from_turn_id = Some("turn-7".to_string());
    meta.workspace_fork = Some(fork.clone());
    env.store.create_thread(meta).await.unwrap();

    let reopened = JsonlThreadStore {
        base_path: env.store.base_path.clone(),
    };
    let loaded = reopened
        .load_thread_metadata(&"child-thread".to_string())
        .await
        .unwrap()
        .expect("child metadata after restart");
    assert_eq!(loaded.parent_thread_id.as_deref(), Some("parent-thread"));
    assert_eq!(loaded.forked_from_turn_id.as_deref(), Some("turn-7"));
    assert_eq!(loaded.workspace_fork, Some(fork));
    assert!(reopened.delete_thread(&loaded.thread_id).await.unwrap());
    assert_eq!(
        fs::read_to_string(file).await.unwrap(),
        "keep this worktree"
    );
}

#[tokio::test]
async fn load_thread_projects_turn_items_and_completion() {
    let env = TestStore::new("project-turns");
    let thread_id = "thread-a".to_string();
    let turn_id = "turn-a".to_string();
    let now = OffsetDateTime::UNIX_EPOCH;

    env.store
        .create_thread(test_metadata(&thread_id, Some("Resume me"), now))
        .await
        .unwrap();
    append_test_turn_item(
        &env.store,
        &thread_id,
        &turn_id,
        1,
        TranscriptItem::UserMessage(UserMessage::text("hello")),
        now,
    )
    .await;
    append_test_turn_item(
        &env.store,
        &thread_id,
        &turn_id,
        2,
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "world".into(),
            phase: None,
        }),
        now,
    )
    .await;
    env.store
        .append_event(
            &thread_id,
            &EventEnvelope {
                event_id: "event-a".to_string(),
                seq: 3,
                timestamp: now,
                source: EventSource::Core,
                kind: "turn.completed".to_string(),
                thread_id: Some(thread_id.clone()),
                turn_id: Some(turn_id.clone()),
                event: RoderEvent::TurnCompleted(TurnCompleted {
                    thread_id: thread_id.clone(),
                    turn_id: turn_id.clone(),
                    usage: None,
                    finish_reason: None,
                    timestamp: now,
                }),
            },
        )
        .await
        .unwrap();

    let snapshot = env.store.load_thread(&thread_id).await.unwrap().unwrap();
    assert_eq!(
        snapshot.metadata.unwrap().title.as_deref(),
        Some("Resume me")
    );
    assert_eq!(snapshot.events.len(), 3);
    assert_eq!(snapshot.turns.len(), 1);
    assert_eq!(snapshot.turns[0].items.len(), 2);
    assert_eq!(snapshot.turns[0].completed_at, Some(now));
}

#[tokio::test]
async fn malformed_extension_state_is_retained_as_a_redacted_lifecycle_diagnostic() {
    let env = TestStore::new("ext-corrupt");
    let thread_id = "thread-state-corrupt".to_string();
    env.store
        .create_thread(test_metadata(&thread_id, None, OffsetDateTime::UNIX_EPOCH))
        .await
        .unwrap();
    fs::write(
        env.store
            .thread_dir(&thread_id)
            .join("extension_state.jsonl"),
        b"{not-json}\n",
    )
    .await
    .unwrap();

    let snapshot = env.store.load_thread(&thread_id).await.unwrap().unwrap();
    let lifecycle = roder_api::lifecycle::turn_lifecycle_snapshot(&snapshot.extension_states);
    assert_eq!(lifecycle.corrupt_record_count, 1);
    assert!(snapshot.extension_states.iter().any(|record| {
        record.extension_id == roder_api::lifecycle::TURN_LIFECYCLE_EXTENSION_ID
            && record.key == roder_api::lifecycle::TURN_LIFECYCLE_CORRUPTION_STATE_KEY
    }));
}

#[tokio::test]
async fn missing_metadata_recovers_on_load_and_append() {
    let env = TestStore::new("missing-meta");
    let thread_id = "thread-missing".to_string();
    let now = OffsetDateTime::UNIX_EPOCH;
    write_event_without_metadata(
        &env.store,
        &thread_id,
        &transcript_item_event(
            1,
            &thread_id,
            "turn-a",
            TranscriptItem::UserMessage(UserMessage::text("recover my title")),
            now,
        ),
    )
    .await;

    let snapshot = env.store.load_thread(&thread_id).await.unwrap().unwrap();
    let metadata = snapshot.metadata.unwrap();
    assert_eq!(metadata.title.as_deref(), Some("recover my title"));
    assert_eq!(metadata.message_count, 1);
    assert!(
        env.store
            .thread_dir(&thread_id)
            .join("metadata.json")
            .exists()
    );

    let thread2 = "thread-append-recovers".to_string();
    write_event_without_metadata(
        &env.store,
        &thread2,
        &transcript_item_event(
            1,
            &thread2,
            "turn-a",
            TranscriptItem::UserMessage(UserMessage::text("old event title")),
            now,
        ),
    )
    .await;
    append_test_turn_item(
        &env.store,
        &thread2,
        "turn-a",
        2,
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "second message".into(),
            phase: None,
        }),
        now,
    )
    .await;
    let snapshot2 = env.store.load_thread(&thread2).await.unwrap().unwrap();
    assert_eq!(snapshot2.metadata.unwrap().message_count, 2);
    assert_eq!(snapshot2.events.len(), 2);
}

#[tokio::test]
async fn append_event_keeps_raw_events_separate_from_public_item_events() {
    let env = TestStore::new("item-seq");
    let thread_id = "thread-item-seq".to_string();
    let turn_id = "turn-item-seq".to_string();
    let now = OffsetDateTime::UNIX_EPOCH;
    env.store
        .create_thread(test_metadata(&thread_id, Some("Keep item seq"), now))
        .await
        .unwrap();
    env.store
        .append_event(
            &thread_id,
            &EventEnvelope {
                event_id: "raw-reasoning-event".to_string(),
                seq: 1,
                timestamp: now,
                source: EventSource::Core,
                kind: "inference.event_received".to_string(),
                thread_id: Some(thread_id.clone()),
                turn_id: Some(turn_id.clone()),
                event: RoderEvent::InferenceEventReceived(
                    roder_api::events::InferenceEventReceived {
                        thread_id: thread_id.clone(),
                        turn_id: turn_id.clone(),
                        event: InferenceEvent::ReasoningDelta(
                            roder_api::inference::ReasoningDelta {
                                text: "thinking".into(),
                            },
                        ),
                        timestamp: now,
                    },
                ),
            },
        )
        .await
        .unwrap();
    assert!(
        env.store
            .load_item_events(&thread_id)
            .await
            .unwrap()
            .is_empty()
    );

    env.store
        .append_item_event(
            &thread_id,
            &ThreadItemEvent {
                seq: 1,
                event_id: "item-event-1".to_string(),
                thread_id: thread_id.clone(),
                turn_id,
                timestamp: now,
                event: ThreadItemEventKind::ItemDelta {
                    item_id: "turn-item-seq-agent-reasoning".to_string(),
                    delta: ThreadItemDelta::ReasoningText {
                        delta: "thinking".into(),
                        content_index: 0,
                    },
                },
            },
        )
        .await
        .unwrap();
    let item_events = env.store.load_item_events(&thread_id).await.unwrap();
    assert_eq!(item_events.len(), 1);
    assert_eq!(item_events[0].event_id, "item-event-1");
}

#[tokio::test]
async fn archive_and_sentinel_directories_behave_as_expected() {
    let env = TestStore::new("archive-sentinel");
    let thread_id = "thread-archive".to_string();
    let now = OffsetDateTime::UNIX_EPOCH;
    env.store
        .create_thread(test_metadata(&thread_id, Some("Archive me"), now))
        .await
        .unwrap();
    assert!(env.store.archive_thread(&thread_id).await.unwrap());
    assert!(env.store.list_threads().await.unwrap().is_empty());
    assert!(env.store.load_thread(&thread_id).await.unwrap().is_none());
    assert!(
        env.store
            .archived_thread_dir(&thread_id)
            .join("metadata.json")
            .exists()
    );

    for non_thread in [
        "runtime",
        "app-server",
        "thread-workflow",
        "thread-discovery",
    ] {
        let dir = env.store.thread_dir(&non_thread.to_string());
        fs::create_dir_all(&dir).await.unwrap();
        fs::write(dir.join("events.jsonl"), "{}\n").await.unwrap();
        assert!(
            env.store
                .load_thread(&non_thread.to_string())
                .await
                .unwrap()
                .is_none()
        );
    }
    assert!(env.store.list_threads().await.unwrap().is_empty());

    env.store
        .create_thread(test_metadata("thread-discovery", Some("Discovery"), now))
        .await
        .unwrap();
    assert_eq!(
        env.store.list_threads().await.unwrap()[0].thread_id,
        "thread-discovery"
    );
}
