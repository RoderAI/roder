//! A turn that follows a local compaction starts with the window the
//! compacting turn went on to send: the stable head, the summary, the window
//! the summary kept and everything persisted after it.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use roder_api::catalog::PROVIDER_MOCK;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::transcript::{
    AssistantMessage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;

use super::tests::{transcript_texts, turn_request};
use super::turn_order_tests::{PerTurnContext, WORKSPACE_RULES, first_difference};
use crate::compaction::CompactionOptions;
use crate::fake_provider::FakeInferenceEngine;
use crate::runtime::{Runtime, RuntimeConfig};

/// Compaction threshold in estimated tokens; a quarter of it is the budget
/// for the rounds a cut inside the turn keeps.
const THRESHOLD: u32 = 4_000;
/// Bytes of one tool output, about 500 estimated tokens.
const OUTPUT_BYTES: usize = 2_000;

fn runtime() -> (Runtime, PathBuf) {
    let root = std::env::temp_dir().join(format!("roder-compact-replay-{}", uuid::Uuid::new_v4()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.context_provider(Arc::new(PerTurnContext));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: PROVIDER_MOCK.to_string(),
            default_model: "mock".to_string(),
            auto_compact_token_limit: Some(THRESHOLD),
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    (runtime, root)
}

/// A turn's window while it runs, persisted item by item like the turn loop
/// does.
struct Turn<'a> {
    runtime: &'a Runtime,
    thread_id: String,
    turn_id: String,
    stable_head: Vec<TranscriptItem>,
    prompt: TranscriptItem,
    window: Vec<TranscriptItem>,
}

impl<'a> Turn<'a> {
    /// Admission persists the prompt; building the request persists the
    /// turn's context blocks.
    async fn start(runtime: &'a Runtime, thread_id: &str, turn_id: &str, prompt: &str) -> Self {
        let turn_id = turn_id.to_string();
        runtime
            .persist_turn_item(
                &thread_id.to_string(),
                &turn_id,
                &TranscriptItem::UserMessage(UserMessage::text(prompt)),
            )
            .await
            .unwrap();
        let transcript = runtime
            .transcript_for_turn(&turn_request(thread_id, prompt), &turn_id)
            .await
            .unwrap();
        Self {
            runtime,
            thread_id: thread_id.to_string(),
            turn_id,
            stable_head: transcript.items[..transcript.stable_head_len].to_vec(),
            prompt: transcript.items.last().cloned().unwrap(),
            window: transcript.items,
        }
    }

    async fn push(&mut self, item: TranscriptItem) {
        self.runtime
            .persist_turn_item(&self.thread_id, &self.turn_id, &item)
            .await
            .unwrap();
        self.window.push(item);
    }

    async fn tool_round(&mut self, id: &str) {
        self.push(TranscriptItem::ToolCall(ToolCallRecord {
            id: id.to_string(),
            name: "exec_command".to_string(),
            arguments: "{}".to_string(),
        }))
        .await;
        self.push(TranscriptItem::ToolResult(ToolResultRecord {
            id: id.to_string(),
            name: Some("exec_command".to_string()),
            result: format!("{id} {}", "7".repeat(OUTPUT_BYTES)),
            display_payload: None,
            is_error: false,
        }))
        .await;
    }

    async fn reply(&mut self, text: &str) {
        self.push(TranscriptItem::AssistantMessage(AssistantMessage {
            text: text.to_string(),
            phase: None,
        }))
        .await;
    }

    /// The turn loop's threshold-driven compaction.
    async fn compact(&mut self) {
        self.window = self
            .runtime
            .compact_transcript_if_needed(
                &self.thread_id,
                &self.turn_id,
                PROVIDER_MOCK,
                "mock",
                std::mem::take(&mut self.window),
                CompactionOptions {
                    turn_prompt: Some(self.prompt.clone()),
                    stable_head: self.stable_head.clone(),
                    ..CompactionOptions::default()
                },
            )
            .await
            .unwrap();
    }
}

fn call_ids(items: &[TranscriptItem]) -> Vec<&str> {
    items
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::ToolCall(call) => Some(call.id.as_str()),
            _ => None,
        })
        .collect()
}

fn summaries(items: &[TranscriptItem]) -> Vec<&roder_api::transcript::ContextCompactionRecord> {
    items
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::ContextCompaction(record) => Some(record),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn next_turn_extends_the_window_of_a_turn_that_compacted_midway() {
    let (runtime, root) = runtime();
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;

    let mut first = Turn::start(&runtime, &thread_id, "turn-0", "first task").await;
    assert!(!first.stable_head.is_empty());
    for round in 0..10 {
        first.tool_round(&format!("call-{round}")).await;
    }
    let before = first.window.clone();
    first.compact().await;

    // The cut is inside the turn: the stable head stays in front, then the
    // summary, the turn's blocks and prompt, and the newest rounds.
    let head = first.stable_head.len();
    assert_eq!(first.window[..head], first.stable_head[..]);
    let TranscriptItem::ContextCompaction(summary) = &first.window[head] else {
        panic!(
            "the summary follows the stable head: {:?}",
            first.window[head]
        );
    };
    assert!(
        summary.retained_window.is_empty(),
        "the window's record is followed by its items, it does not repeat them"
    );
    assert!(
        !summary.summary.contains(WORKSPACE_RULES),
        "the stable head is not summarized: {}",
        summary.summary
    );
    let kept = call_ids(&first.window);
    assert!(
        !kept.is_empty() && kept.len() < 10,
        "older rounds moved into the summary, kept {kept:?}"
    );
    assert_eq!(kept.last(), Some(&"call-9"));
    let kept_calls = kept.len();
    let retained = first.window[head + 1..].to_vec();
    assert!(retained.contains(&first.prompt));
    assert!(retained.iter().any(TranscriptItem::is_context_block));

    // The stored record carries exactly the window it kept.
    let stored = runtime.load_thread(&thread_id).await.unwrap().unwrap();
    let stored_items: Vec<_> = stored
        .turns
        .iter()
        .flat_map(|turn| turn.items.clone())
        .collect();
    let stored_summaries = summaries(&stored_items);
    assert_eq!(stored_summaries.len(), 1);
    assert_eq!(stored_summaries[0].retained_window, retained);

    // The turn goes on after the compaction.
    first.tool_round("call-10").await;
    first.tool_round("call-11").await;
    first.reply("done with first task").await;

    let second = Turn::start(&runtime, &thread_id, "turn-1", "second task").await;
    assert_eq!(
        first_difference(&first.window, &second.window),
        first.window.len(),
        "turn 2 starts with turn 1's whole last window"
    );
    // After it come only turn 2's context blocks and prompt.
    let added = &second.window[first.window.len()..];
    assert_eq!(added.last(), Some(&second.prompt));
    assert!(
        added[..added.len() - 1]
            .iter()
            .all(TranscriptItem::is_context_block)
    );
    assert_eq!(
        transcript_texts(&second.window)
            .iter()
            .filter(|text| **text == "first task")
            .count(),
        1,
        "the first prompt is replayed verbatim, once"
    );

    // Every replayed call has its result, and nothing is replayed twice.
    let calls = call_ids(&second.window);
    assert_eq!(calls.len(), kept_calls + 2);
    assert_eq!(calls.iter().collect::<HashSet<_>>().len(), calls.len());
    for id in &calls {
        let results = second
            .window
            .iter()
            .filter(|item| matches!(item, TranscriptItem::ToolResult(result) if result.id == *id))
            .count();
        assert_eq!(results, 1, "{id} has one result");
    }
    assert_eq!(summaries(&second.window).len(), 1);
    assert!(summaries(&second.window)[0].retained_window.is_empty());
    assert!(second.window.len() < before.len());
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_second_compaction_in_the_turn_replays_its_own_window() {
    let (runtime, root) = runtime();
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut first = Turn::start(&runtime, &thread_id, "turn-0", "first task").await;
    for round in 0..10 {
        first.tool_round(&format!("call-{round}")).await;
    }
    first.compact().await;
    for round in 10..20 {
        first.tool_round(&format!("call-{round}")).await;
    }
    // The first compaction's hysteresis mark is the small window it left.
    first.compact().await;
    assert_eq!(summaries(&first.window).len(), 1, "one summary per window");
    assert!(call_ids(&first.window).len() < 10);
    first.reply("done with first task").await;

    let second = Turn::start(&runtime, &thread_id, "turn-1", "second task").await;
    assert_eq!(
        first_difference(&first.window, &second.window),
        first.window.len()
    );
    assert!(second.window.contains(&first.prompt));
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_compaction_at_the_start_of_a_turn_keeps_that_turn_for_later_turns() {
    let (runtime, root) = runtime();
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut first = Turn::start(&runtime, &thread_id, "turn-0", "first task").await;
    first
        .reply(&"long answer ".repeat(THRESHOLD as usize))
        .await;

    // Turn 2 compacts before its first request: the summary is persisted
    // after the turn's prompt and context blocks.
    let mut second = Turn::start(&runtime, &thread_id, "turn-1", "second task").await;
    second.compact().await;
    let head = second.stable_head.len();
    assert!(matches!(
        second.window[head],
        TranscriptItem::ContextCompaction(_)
    ));
    assert_eq!(second.window.last(), Some(&second.prompt));
    second.reply("done with second task").await;

    let third = Turn::start(&runtime, &thread_id, "turn-2", "third task").await;
    assert_eq!(
        first_difference(&second.window, &third.window),
        second.window.len(),
        "turn 3 starts with turn 2's whole last window"
    );
    let texts = transcript_texts(&third.window);
    assert!(texts.contains(&"second task"));
    assert!(texts.contains(&"memory for second task"));
    assert!(!texts.contains(&"first task"), "turn 1 is in the summary");
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_manual_compaction_keeps_the_latest_turn_for_the_next_one() {
    let (runtime, root) = runtime();
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut first = Turn::start(&runtime, &thread_id, "turn-0", "first task").await;
    first.reply("done with first task").await;
    let mut second = Turn::start(&runtime, &thread_id, "turn-1", "second task").await;
    second.reply("done with second task").await;

    let outcome = runtime
        .force_compact_thread(&thread_id, &"turn-1".to_string(), None)
        .await
        .unwrap();
    assert!(outcome.compacted, "{:?}", outcome.reason);

    // The summary covers turn 1; turn 2 was the retained window.
    let third = Turn::start(&runtime, &thread_id, "turn-2", "third task").await;
    let head = third.stable_head.len();
    assert!(matches!(
        third.window[head],
        TranscriptItem::ContextCompaction(_)
    ));
    let texts = transcript_texts(&third.window[head..]);
    assert!(!texts.contains(&"first task"));
    assert!(texts.contains(&"second task"));
    assert!(third.window.iter().any(|item| {
        matches!(item, TranscriptItem::AssistantMessage(message)
            if message.text == "done with second task")
    }));
    let _ = std::fs::remove_dir_all(root);
}

/// The turn id the TUI sends with every `/compact`.
const SLASH_COMPACT: &str = "slash-compact";

async fn slash_compact(runtime: &Runtime, thread_id: &str) {
    let outcome = runtime
        .force_compact_thread(&thread_id.to_string(), &SLASH_COMPACT.to_string(), None)
        .await
        .unwrap();
    assert!(outcome.compacted, "{:?}", outcome.reason);
}

#[tokio::test]
async fn repeated_manual_compactions_replay_each_kept_turn_once() {
    let (runtime, root) = runtime();
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut first = Turn::start(&runtime, &thread_id, "turn-0", "first task").await;
    first.tool_round("call-a").await;
    first.reply("done with first task").await;
    slash_compact(&runtime, &thread_id).await;

    let mut second = Turn::start(&runtime, &thread_id, "turn-1", "second task").await;
    assert_eq!(call_ids(&second.window), ["call-a"]);
    second.tool_round("call-b").await;
    second.reply("done with second task").await;
    // Stored turns replay in the order they started. The second summary must
    // not land with the first one, ahead of the turn it keeps.
    slash_compact(&runtime, &thread_id).await;

    let third = Turn::start(&runtime, &thread_id, "turn-2", "third task").await;
    assert_eq!(call_ids(&third.window), ["call-b"]);
    assert_eq!(summaries(&third.window).len(), 1);
    let texts = transcript_texts(&third.window);
    assert!(!texts.contains(&"first task"), "turn 1 is in the summary");
    assert_eq!(
        texts.iter().filter(|text| **text == "second task").count(),
        1
    );
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn a_manual_compaction_after_a_stopped_turn_closes_its_call_once() {
    let (runtime, root) = runtime();
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut first = Turn::start(&runtime, &thread_id, "turn-0", "first task").await;
    first.reply("done with first task").await;
    // The second turn stopped between a call and its result.
    let mut second = Turn::start(&runtime, &thread_id, "turn-1", "second task").await;
    second
        .push(TranscriptItem::ToolCall(ToolCallRecord {
            id: "call-stopped".to_string(),
            name: "exec_command".to_string(),
            arguments: "{}".to_string(),
        }))
        .await;
    slash_compact(&runtime, &thread_id).await;

    let third = Turn::start(&runtime, &thread_id, "turn-2", "third task").await;
    assert_eq!(call_ids(&third.window), ["call-stopped"]);
    let results: Vec<_> = third
        .window
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::ToolResult(result) => Some(result),
            _ => None,
        })
        .collect();
    assert_eq!(results.len(), 1, "{results:?}");
    assert!(results[0].id == "call-stopped" && results[0].is_error);
    // The kept turn replays its context blocks ahead of its prompt, as sent.
    let texts = transcript_texts(&third.window);
    let position = |text: &str| texts.iter().position(|item| *item == text).unwrap();
    assert!(position("memory for second task") < position("second task"));
    let _ = std::fs::remove_dir_all(root);
}
