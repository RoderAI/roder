use std::path::PathBuf;

use roder_api::events::{EventEnvelope, EventSource, RoderEvent, TranscriptItemAppended};
use roder_api::extension_state::{ExtensionStateRecord, ExtensionStoreScope};
use roder_api::lifecycle::turn_lifecycle_snapshot;
use roder_api::thread::{
    ThreadHistoryReadOptions, ThreadItemDelta, ThreadItemEvent, ThreadItemEventKind,
    ThreadMetadata, ThreadStore,
};
use roder_api::transcript::{AssistantMessage, TranscriptItem, UserMessage};
use roder_ext_jsonl_thread_store::store::JsonlThreadStore;
use time::OffsetDateTime;
use tokio::fs::{self, OpenOptions};
use tokio::io::AsyncWriteExt;

/// Deterministic splitmix64 PRNG so fuzz/property tests reproduce identically across runs.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }

    fn arbitrary_utf8(&mut self, max_len: usize) -> String {
        const ALPHABET: &[&str] = &[
            "a",
            "Z",
            "0",
            " ",
            "\n",
            "\r\n",
            "\t",
            "\"",
            "\\",
            "{",
            "}",
            "[",
            "]",
            ":",
            ",",
            "\u{0000}",
            "\u{001f}",
            "é",
            "ñ",
            "Ω",
            "ж",
            "日本語",
            "한국어",
            "العربية",
            "🚀",
            "👩🏽‍💻",
            "🏳️‍🌈",
            "e\u{0301}",
            "\u{200d}",
            "\u{feff}",
        ];
        let count = self.usize(max_len + 1);
        let mut out = String::new();
        for _ in 0..count {
            out.push_str(ALPHABET[self.usize(ALPHABET.len())]);
        }
        out
    }

    fn arbitrary_bytes(&mut self, max_len: usize) -> Vec<u8> {
        let len = self.usize(max_len + 1);
        let mut out = Vec::with_capacity(len);
        for _ in 0..len {
            let mut byte = (self.next_u64() & 0xff) as u8;
            if byte == b'\n' {
                byte = b'x';
            }
            out.push(byte);
        }
        out
    }
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("roder-jsonl-fuzz-{name}-{}", uuid::Uuid::new_v4()));
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_metadata(thread_id: &str) -> ThreadMetadata {
    let now = OffsetDateTime::UNIX_EPOCH;
    ThreadMetadata {
        thread_id: thread_id.to_string(),
        title: Some("fuzz".to_string()),
        workspace: std::env::temp_dir().join("fuzz-ws").display().to_string(),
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
        created_at: now,
        updated_at: now,
        message_count: 0,
        usage: None,
    }
}

fn make_event(
    thread_id: &str,
    turn_id: &str,
    seq: u64,
    text: String,
    is_user: bool,
) -> EventEnvelope {
    let now = OffsetDateTime::UNIX_EPOCH + time::Duration::milliseconds(seq as i64);
    let item = if is_user {
        TranscriptItem::UserMessage(UserMessage::text(text))
    } else {
        TranscriptItem::AssistantMessage(AssistantMessage { text, phase: None })
    };
    EventEnvelope {
        event_id: format!("ev-{seq}"),
        seq,
        timestamp: now,
        source: EventSource::Core,
        kind: "transcript.item_appended".to_string(),
        thread_id: Some(thread_id.to_string()),
        turn_id: Some(turn_id.to_string()),
        event: RoderEvent::TranscriptItemAppended(TranscriptItemAppended {
            thread_id: thread_id.to_string(),
            turn_id: turn_id.to_string(),
            item_type: if is_user {
                "user_message"
            } else {
                "assistant_message"
            }
            .to_string(),
            item_index: Some(seq as usize),
            item: Some(item),
            timestamp: now,
        }),
    }
}

#[tokio::test]
async fn fuzz_arbitrary_utf8_records_round_trip_without_loss() {
    let mut rng = Rng::new(0x5eed_cafe_1234_5678);
    let temp = TempDir::new("utf8-roundtrip");
    let store = JsonlThreadStore {
        base_path: temp.0.clone(),
    };
    let thread_id = "utf8-thread".to_string();
    store
        .create_thread(make_metadata(&thread_id))
        .await
        .unwrap();

    let mut expected_texts = Vec::new();
    for seq in 1..=64u64 {
        let text = rng.arbitrary_utf8(40);
        expected_texts.push(text.clone());
        let ev = make_event(&thread_id, "turn-1", seq, text.clone(), seq % 2 == 1);
        store.append_event(&thread_id, &ev).await.unwrap();
        store
            .append_item_event(
                &thread_id,
                &ThreadItemEvent {
                    seq,
                    event_id: format!("item-{seq}"),
                    thread_id: thread_id.clone(),
                    turn_id: "turn-1".to_string(),
                    timestamp: ev.timestamp,
                    event: ThreadItemEventKind::ItemDelta {
                        item_id: format!("item-id-{seq}"),
                        delta: ThreadItemDelta::AgentMessageText {
                            delta: text.clone(),
                            phase: None,
                        },
                    },
                },
            )
            .await
            .unwrap();
        store
            .append_extension_state(
                &thread_id,
                &ExtensionStateRecord {
                    extension_id: "fuzz-ext".to_string(),
                    key: format!("key-{seq}"),
                    scope: ExtensionStoreScope::Thread {
                        thread_id: thread_id.clone(),
                    },
                    schema_version: 1,
                    value: serde_json::json!({ "payload": text }),
                },
            )
            .await
            .unwrap();
    }

    let snapshot = store.load_thread(&thread_id).await.unwrap().unwrap();
    assert_eq!(snapshot.events.len(), 64);
    assert_eq!(snapshot.item_events.len(), 64);
    assert_eq!(snapshot.extension_states.len(), 64);
    for (idx, expected) in expected_texts.iter().enumerate() {
        assert_eq!(
            snapshot.extension_states[idx].value["payload"],
            expected.as_str()
        );
    }
    let page = store
        .read_history_page(&thread_id, ThreadHistoryReadOptions::default())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(page.turns.len(), 1);
}

#[tokio::test]
async fn fuzz_truncated_trailing_jsonl_never_panics_or_loses_prior_entries() {
    let mut rng = Rng::new(0xdead_beef_9876_5432);
    let temp = TempDir::new("truncated-tail");
    let store = JsonlThreadStore {
        base_path: temp.0.clone(),
    };

    for trial in 0..48usize {
        let thread_id = format!("trunc-{trial}");
        store
            .create_thread(make_metadata(&thread_id))
            .await
            .unwrap();
        let prior_count = 1 + rng.usize(6);
        for seq in 1..=(prior_count as u64) {
            let text = rng.arbitrary_utf8(24);
            let ev = make_event(&thread_id, "turn-1", seq, text.clone(), true);
            store.append_event(&thread_id, &ev).await.unwrap();
            store
                .append_item_event(
                    &thread_id,
                    &ThreadItemEvent {
                        seq,
                        event_id: format!("ie-{seq}"),
                        thread_id: thread_id.clone(),
                        turn_id: "turn-1".to_string(),
                        timestamp: ev.timestamp,
                        event: ThreadItemEventKind::ItemDelta {
                            item_id: format!("id-{seq}"),
                            delta: ThreadItemDelta::ReasoningText {
                                delta: text,
                                content_index: 0,
                            },
                        },
                    },
                )
                .await
                .unwrap();
        }

        // Append a mid-write crash truncation (no trailing '\n', possibly cutting mid-UTF-8 char).
        let victim = make_event(&thread_id, "turn-1", 999, rng.arbitrary_utf8(30), true);
        let full_bytes = serde_json::to_vec(&victim).unwrap();
        let cut = 1 + rng.usize(full_bytes.len().saturating_sub(1).max(1));
        for file_name in ["events.jsonl", "item_events.jsonl"] {
            let path = temp.0.join(&thread_id).join(file_name);
            let mut file = OpenOptions::new().append(true).open(&path).await.unwrap();
            file.write_all(&full_bytes[..cut]).await.unwrap();
            file.flush().await.unwrap();
        }

        let snapshot = store.load_thread(&thread_id).await.unwrap().unwrap();
        assert_eq!(
            snapshot.events.len(),
            prior_count,
            "trial {trial} lost events"
        );
        assert_eq!(
            snapshot.item_events.len(),
            prior_count,
            "trial {trial} lost item_events"
        );
    }
}

#[tokio::test]
async fn fuzz_corrupted_extension_state_lines_preserve_all_valid_records() {
    let mut rng = Rng::new(0x1337_c0de_aaaa_bbbb);
    let temp = TempDir::new("ext-corrupt-fuzz");
    let store = JsonlThreadStore {
        base_path: temp.0.clone(),
    };

    for trial in 0..40usize {
        let thread_id = format!("ext-fuzz-{trial}");
        store
            .create_thread(make_metadata(&thread_id))
            .await
            .unwrap();
        let path = temp.0.join(&thread_id).join("extension_state.jsonl");
        let mut raw = Vec::new();
        let mut valid_keys = Vec::new();
        let mut corrupt_lines = 0usize;

        let total_lines = 4 + rng.usize(16);
        for idx in 0..total_lines {
            match rng.usize(4) {
                0 | 1 => {
                    let key = format!("k-{idx}");
                    let record = ExtensionStateRecord {
                        extension_id: "fuzz".to_string(),
                        key: key.clone(),
                        scope: ExtensionStoreScope::Thread {
                            thread_id: thread_id.clone(),
                        },
                        schema_version: 1,
                        value: serde_json::json!({ "text": rng.arbitrary_utf8(20) }),
                    };
                    raw.extend_from_slice(&serde_json::to_vec(&record).unwrap());
                    raw.push(b'\n');
                    valid_keys.push(key);
                }
                2 => {
                    // Arbitrary non-UTF-8 / garbage bytes that are non-empty non-JSON.
                    let mut garbage = rng.arbitrary_bytes(32);
                    garbage.insert(0, 0xff);
                    garbage.push(b'{');
                    raw.extend_from_slice(&garbage);
                    raw.push(b'\n');
                    corrupt_lines += 1;
                }
                _ => {
                    // Truncated JSON record.
                    let record = ExtensionStateRecord {
                        extension_id: "fuzz".to_string(),
                        key: "broken".to_string(),
                        scope: ExtensionStoreScope::Thread {
                            thread_id: thread_id.clone(),
                        },
                        schema_version: 1,
                        value: serde_json::json!({ "v": rng.arbitrary_utf8(16) }),
                    };
                    let bytes = serde_json::to_vec(&record).unwrap();
                    let cut = 1 + rng.usize(bytes.len() - 1);
                    raw.extend_from_slice(&bytes[..cut]);
                    if idx + 1 < total_lines {
                        raw.push(b'\n');
                    }
                    corrupt_lines += 1;
                }
            }
        }
        fs::write(&path, &raw).await.unwrap();

        let states = store.load_extension_states(&thread_id).await.unwrap();
        let recovered_keys: Vec<String> = states
            .iter()
            .filter(|r| r.extension_id == "fuzz")
            .map(|r| r.key.clone())
            .collect();
        assert_eq!(
            recovered_keys, valid_keys,
            "trial {trial} lost valid extension state"
        );
        let lifecycle = turn_lifecycle_snapshot(&states);
        assert_eq!(
            lifecycle.corrupt_record_count, corrupt_lines,
            "trial {trial} corrupt count mismatch"
        );
    }
}
