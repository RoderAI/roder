use roder_api::events::{EventEnvelope, EventSource, RoderEvent, SubagentTraceCreated};
use roder_api::extension_state::{ExtensionStateRecord, ExtensionStoreScope};
use roder_api::thread::{ThreadListOptions, ThreadMetadata, ThreadStore};
use roder_api::trace::{
    ParentTurnRef, SubagentDestination, SubagentDestinationKind, SubagentTraceStatus,
    SubagentTraceSummary,
};
use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};
use time::OffsetDateTime;
use tokio::fs;

use super::THREAD_INDEX_FILE;
use super::tests::{TestStore, append_test_turn_item, test_metadata, transcript_item_event};

#[tokio::test]
async fn extension_state_and_subagent_trace_and_provider_metadata_round_trip() {
    let env = TestStore::new("roundtrips");
    let thread_id = "thread-state".to_string();
    let now = OffsetDateTime::UNIX_EPOCH;
    let record = ExtensionStateRecord {
        extension_id: "demo".to_string(),
        key: "prefs".to_string(),
        scope: ExtensionStoreScope::Thread {
            thread_id: thread_id.clone(),
        },
        schema_version: 2,
        value: serde_json::json!({ "theme": "dark" }),
    };
    env.store
        .append_extension_state(&thread_id, &record)
        .await
        .unwrap();
    assert_eq!(
        env.store
            .load_extension_states(&thread_id)
            .await
            .unwrap()
            .len(),
        1
    );

    env.store
        .create_thread(test_metadata(&thread_id, None, now))
        .await
        .unwrap();
    let encrypted = serde_json::json!({
        "id": "resp_1",
        "output": [{ "id": "rs_1", "type": "reasoning", "encrypted_content": "opaque", "summary": [] }]
    });
    append_test_turn_item(
        &env.store,
        &thread_id,
        "turn-1",
        1,
        TranscriptItem::ProviderMetadata(encrypted.clone()),
        now,
    )
    .await;
    env.store
        .append_event(
            &thread_id,
            &EventEnvelope {
                event_id: "trace-event".to_string(),
                seq: 2,
                timestamp: now,
                source: EventSource::Extension,
                kind: "turn/subagentTraceCreated".to_string(),
                thread_id: Some(thread_id.clone()),
                turn_id: Some("turn-1".to_string()),
                event: RoderEvent::SubagentTraceCreated(SubagentTraceCreated {
                    summary: SubagentTraceSummary {
                        trace_id: "trace-1".to_string(),
                        parent: ParentTurnRef {
                            thread_id: thread_id.clone(),
                            turn_id: "turn-1".into(),
                        },
                        child_thread_id: "child-thread".to_string(),
                        child_turn_id: "child-turn".to_string(),
                        title: "Inspect".to_string(),
                        role: "explore".to_string(),
                        model: Some("mock".to_string()),
                        lane: None,
                        status: SubagentTraceStatus::Running,
                        elapsed_ms: 0,
                        usage: None,
                        destination: Some(SubagentDestination {
                            kind: SubagentDestinationKind::InProcess,
                            label: "in-process".to_string(),
                            path: None,
                            provider_id: None,
                            destination_id: None,
                        }),
                        latest_activity: Some("running".to_string()),
                        error_summary: None,
                        exit_reason: None,
                    },
                    timestamp: now,
                }),
            },
        )
        .await
        .unwrap();

    let snapshot = env.store.load_thread(&thread_id).await.unwrap().unwrap();
    assert_eq!(snapshot.extension_states[0].value["theme"], "dark");
    assert_eq!(
        snapshot.turns[0].items[0],
        TranscriptItem::ProviderMetadata(encrypted)
    );
    assert!(matches!(
        snapshot.events[1].event,
        RoderEvent::SubagentTraceCreated(_)
    ));
}

#[tokio::test]
async fn metadata_counts_title_and_paging_with_stale_index_rebuild() {
    let env = TestStore::new("paging-title");
    for index in 0..3 {
        let ts = OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(index);
        env.store
            .create_thread(test_metadata(&format!("thread-{index}"), None, ts))
            .await
            .unwrap();
    }
    let page1 = env
        .store
        .list_threads_page(ThreadListOptions {
            limit: Some(2),
            cursor: None,
        })
        .await
        .unwrap();
    assert_eq!(page1.threads.len(), 2);
    assert_eq!(page1.threads[0].thread_id, "thread-2");
    assert_eq!(page1.next_cursor.as_deref(), Some("2"));
    assert!(env.store.base_path.join(THREAD_INDEX_FILE).exists());

    let page2 = env
        .store
        .list_threads_page(ThreadListOptions {
            limit: Some(2),
            cursor: page1.next_cursor,
        })
        .await
        .unwrap();
    assert_eq!(page2.threads.len(), 1);
    assert!(page2.next_cursor.is_none());

    fs::remove_dir_all(env.store.base_path.join("thread-2"))
        .await
        .unwrap();
    let rebuilt = env
        .store
        .list_threads_page(ThreadListOptions {
            limit: Some(2),
            cursor: None,
        })
        .await
        .unwrap();
    assert_eq!(rebuilt.threads.len(), 2);
    assert_eq!(rebuilt.threads[0].thread_id, "thread-1");

    let tid = "thread-0".to_string();
    append_test_turn_item(
        &env.store,
        &tid,
        "turn-1",
        1,
        TranscriptItem::UserMessage(UserMessage::text("please make resume threads easier")),
        OffsetDateTime::UNIX_EPOCH,
    )
    .await;
    append_test_turn_item(
        &env.store,
        &tid,
        "turn-1",
        2,
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "done".into(),
            phase: None,
        }),
        OffsetDateTime::UNIX_EPOCH,
    )
    .await;
    let loaded = env
        .store
        .load_thread(&tid)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap();
    assert_eq!(
        loaded.title.as_deref(),
        Some("please make resume threads easier")
    );
    assert_eq!(loaded.message_count, 2);
}

#[tokio::test]
async fn metadata_corruption_repairs_trailing_garbage_and_rebuilds_truncated_json() {
    let env = TestStore::new("meta-corrupt");
    let tid = "thread-trailing".to_string();
    let meta = test_metadata(&tid, Some("Recover trailing"), OffsetDateTime::UNIX_EPOCH);
    let dir = env.store.thread_dir(&tid);
    fs::create_dir_all(&dir).await.unwrap();
    let mut corrupted = serde_json::to_string_pretty(&meta).unwrap();
    corrupted.push('}');
    fs::write(dir.join("metadata.json"), corrupted)
        .await
        .unwrap();

    let loaded = env
        .store
        .load_thread(&tid)
        .await
        .unwrap()
        .unwrap()
        .metadata
        .unwrap();
    assert_eq!(loaded.title.as_deref(), Some("Recover trailing"));
    let repaired = fs::read(dir.join("metadata.json")).await.unwrap();
    serde_json::from_slice::<ThreadMetadata>(&repaired).unwrap();

    let workspace = serde_json::to_string(&meta.workspace).unwrap();
    let broken = format!("{{\"workspace\":{workspace},\"title\":\"cut");
    let broken_again = format!("{{\"workspace\":{workspace},");
    fs::write(dir.join("metadata.json"), &broken).await.unwrap();
    assert_eq!(env.store.list_threads().await.unwrap().len(), 1);
    env.store
        .append_event(
            &tid,
            &transcript_item_event(
                1,
                &tid,
                "turn-1",
                TranscriptItem::UserMessage(UserMessage::text("x")),
                OffsetDateTime::UNIX_EPOCH,
            ),
        )
        .await
        .unwrap();
    // Damage it again: the append path rebuilds too, and counts the item once.
    fs::write(dir.join("metadata.json"), &broken_again)
        .await
        .unwrap();
    env.store
        .append_event(
            &tid,
            &transcript_item_event(
                2,
                &tid,
                "turn-1",
                TranscriptItem::UserMessage(UserMessage::text("y")),
                OffsetDateTime::UNIX_EPOCH,
            ),
        )
        .await
        .unwrap();
    let loaded = env.store.load_thread_metadata(&tid).await.unwrap().unwrap();
    assert_eq!(loaded.message_count, 2);
    assert_eq!(loaded.title.as_deref(), Some("x"));
    assert_eq!(
        fs::read_to_string(dir.join("metadata.json.corrupt"))
            .await
            .unwrap(),
        broken
    );
    assert_eq!(
        fs::read_to_string(dir.join("metadata.json.corrupt.1"))
            .await
            .unwrap(),
        broken_again
    );
}

#[tokio::test]
async fn truncated_metadata_keeps_readable_fields_and_other_threads_stay_listed() {
    let env = TestStore::new("meta-truncated");
    let healthy = "thread-healthy".to_string();
    let damaged = "thread-damaged".to_string();
    for tid in [&healthy, &damaged] {
        let mut meta = test_metadata(tid, Some("Kept title"), OffsetDateTime::UNIX_EPOCH);
        meta.provider = Some("openai".into());
        env.store.create_thread(meta).await.unwrap();
    }
    let path = env.store.thread_dir(&damaged).join("metadata.json");
    let before = env
        .store
        .load_thread_metadata(&damaged)
        .await
        .unwrap()
        .unwrap();
    let text = fs::read_to_string(&path).await.unwrap();
    let cut = text.find("\"created_at\"").unwrap();
    fs::write(&path, &text[..cut + 20]).await.unwrap();
    fs::remove_file(env.store.base_path.join("thread-index.json"))
        .await
        .unwrap();

    assert_eq!(env.store.list_threads().await.unwrap().len(), 2);
    let after = env
        .store
        .load_thread_metadata(&damaged)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(after.workspace, before.workspace);
    assert_eq!(after.provider.as_deref(), Some("openai"));
    assert_eq!(after.title.as_deref(), Some("Kept title"));
}

#[tokio::test]
async fn threads_that_cannot_be_rebuilt_safely_stay_closed_without_blocking_others() {
    let env = TestStore::new("meta-restricted");
    let limited = "thread-limited".to_string();
    for tid in ["thread-healthy".to_string(), limited.clone()] {
        let meta = test_metadata(&tid, Some("t"), OffsetDateTime::UNIX_EPOCH);
        env.store.create_thread(meta).await.unwrap();
    }
    let path = env.store.thread_dir(&limited).join("metadata.json");
    for (damaged, missing) in [
        (
            r#"{"workspace":"/tmp/project","tool_allowlist":["read_f"#,
            "tool_allowlist",
        ),
        (r#"{"thread_id":"thread-limited","title":"t"}"#, "workspace"),
        ("invalid metadata", "workspace"),
        ("", "workspace"),
    ] {
        fs::write(&path, damaged).await.unwrap();
        let _ = fs::remove_file(env.store.base_path.join("thread-index.json")).await;

        let listed = env.store.list_threads().await.unwrap();
        assert_eq!(listed.len(), 1, "{damaged}");
        assert_eq!(listed[0].thread_id, "thread-healthy");
        let error = env.store.load_thread_metadata(&limited).await.unwrap_err();
        assert!(format!("{error:#}").contains(missing), "{error:#}");
        assert_eq!(fs::read_to_string(&path).await.unwrap(), damaged);
    }

    // Repairing the file by hand brings the thread back.
    let repaired = test_metadata(&limited, Some("t"), OffsetDateTime::UNIX_EPOCH);
    fs::write(&path, serde_json::to_vec(&repaired).unwrap())
        .await
        .unwrap();
    assert_eq!(env.store.list_threads().await.unwrap().len(), 2);
}

#[tokio::test]
async fn concatenated_jsonl_and_malformed_committed_line_and_missing_thread() {
    let env = TestStore::new("concat-malformed");
    assert!(
        env.store
            .load_thread(&"missing".to_string())
            .await
            .unwrap()
            .is_none()
    );

    let tid = "thread-concat".to_string();
    let now = OffsetDateTime::UNIX_EPOCH;
    env.store
        .create_thread(test_metadata(&tid, Some("Concat"), now))
        .await
        .unwrap();
    let first = transcript_item_event(
        1,
        &tid,
        "turn-1",
        TranscriptItem::UserMessage(UserMessage::text("first")),
        now,
    );
    let second = transcript_item_event(
        2,
        &tid,
        "turn-1",
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "second".into(),
            phase: None,
        }),
        now,
    );
    fs::write(
        env.store.thread_dir(&tid).join("events.jsonl"),
        format!(
            "{}{}\n",
            serde_json::to_string(&first).unwrap(),
            serde_json::to_string(&second).unwrap()
        ),
    )
    .await
    .unwrap();
    let snapshot = env.store.load_thread(&tid).await.unwrap().unwrap();
    assert_eq!(snapshot.turns[0].items.len(), 2);

    fs::write(
        env.store.thread_dir(&tid).join("events.jsonl"),
        "{\"event_id\":\"broken\"\n",
    )
    .await
    .unwrap();
    let rendered = format!("{:#}", env.store.load_thread(&tid).await.unwrap_err());
    assert!(rendered.contains("parse event record in"));
    assert!(rendered.contains("events.jsonl:1"));
}
