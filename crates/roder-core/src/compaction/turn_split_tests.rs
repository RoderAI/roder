//! Compaction can cut inside the active turn without separating calls from
//! results or losing the turn's prompt.
use roder_api::transcript::{
    AssistantMessage, ToolCallRecord, ToolResultRecord, TranscriptItem, UserMessage,
};

use super::*;
use crate::tool_result_images::ToolImages;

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

fn result(id: &str, bytes: usize) -> TranscriptItem {
    TranscriptItem::ToolResult(ToolResultRecord {
        id: id.to_string(),
        name: Some("exec_command".to_string()),
        result: "x".repeat(bytes),
        display_payload: None,
        is_error: false,
    })
}

fn say(text: &str) -> TranscriptItem {
    TranscriptItem::AssistantMessage(AssistantMessage {
        text: text.to_string(),
        phase: None,
    })
}

fn policy(budget: u32, prompt: Option<&TranscriptItem>) -> RetentionPolicy<'_> {
    RetentionPolicy {
        turn_prompt: prompt,
        recent_round_tokens: budget,
    }
}

/// One earlier turn, then a single long turn of `rounds` tool rounds with
/// 4,000-byte (about 1,000-token) outputs.
fn long_turn(rounds: usize) -> Vec<TranscriptItem> {
    let mut items = vec![user("old task"), say("old answer"), user("long task")];
    for round in 0..rounds {
        let id = format!("call-{round}");
        items.push(call(&id));
        items.push(result(&id, 4_000));
    }
    items
}

#[test]
fn a_turn_within_budget_is_kept_whole() {
    let items = long_turn(3);
    let split =
        split_transcript_for_summarization(&items, policy(40_000, None), ToolImages::Forwarded);
    assert!(!split.cut_inside_turn);
    assert_eq!(split.head, items[..2].to_vec());
    assert_eq!(split.tail, items[2..].to_vec());
}

#[test]
fn a_long_turn_moves_its_older_rounds_into_the_summary() {
    let items = long_turn(10);
    let prompt = items[2].clone();
    let split = split_transcript_for_summarization(
        &items,
        policy(3_000, Some(&prompt)),
        ToolImages::Forwarded,
    );
    assert!(split.cut_inside_turn);
    // The summarizer sees the earlier turn, the task and the older rounds.
    assert_eq!(split.head[..3], items[..3]);
    assert!(split.head.contains(&call("call-0")));
    // The retained window starts with the task and ends with the newest
    // rounds, which fit the budget.
    assert_eq!(split.tail[0], prompt);
    assert_eq!(split.tail.last(), items.last());
    let kept = estimate_prompt_tokens(&split.tail[1..], ToolImages::Forwarded);
    assert!(kept <= 3_000, "{kept}");
    assert!(split.tail.len() >= 3, "{:?}", split.tail.len());
    // Every item is either summarized or kept, and only the prompt is in both.
    assert_eq!(split.head.len() + split.tail.len(), items.len() + 1);
    assert_pairs_intact(&split.tail);
}

#[test]
fn a_cut_never_separates_parallel_calls_from_their_results() {
    let mut items = vec![user("task")];
    for round in 0..6 {
        let (a, b) = (format!("a-{round}"), format!("b-{round}"));
        items.extend([
            say("working"),
            call(&a),
            call(&b),
            result(&a, 4_000),
            result(&b, 4_000),
        ]);
    }
    let split =
        split_transcript_for_summarization(&items, policy(2_500, None), ToolImages::Forwarded);
    assert!(split.cut_inside_turn);
    assert_pairs_intact(&split.tail);
    // When no whole round fits, the newest round is still kept.
    assert!(split.tail.contains(&result("b-5", 4_000)));
}

#[test]
fn steering_messages_inside_summarized_rounds_stay_verbatim() {
    let mut items = long_turn(6);
    items.insert(5, user("also update the docs"));
    let prompt = items[2].clone();
    let split = split_transcript_for_summarization(
        &items,
        policy(2_500, Some(&prompt)),
        ToolImages::Forwarded,
    );
    assert!(split.cut_inside_turn);
    assert!(split.tail.contains(&user("also update the docs")));
    assert!(!split.head.contains(&user("also update the docs")));
    // The turn's prompt anchors the window, not the later steer.
    assert_eq!(split.tail[0], prompt);
}

#[test]
fn a_single_round_turn_is_not_cut() {
    let items = long_turn(1);
    let split = split_transcript_for_summarization(&items, policy(10, None), ToolImages::Forwarded);
    assert!(!split.cut_inside_turn);
    assert_eq!(split.tail, items[2..].to_vec());
}

#[test]
fn a_second_compaction_in_the_same_turn_resummarizes_the_first() {
    let items = long_turn(10);
    let prompt = items[2].clone();
    let first = split_transcript_for_summarization(
        &items,
        policy(3_000, Some(&prompt)),
        ToolImages::Forwarded,
    );
    let mut window = vec![build_compaction_record("first summary".to_string())];
    window.extend(first.tail);
    for round in 10..16 {
        let id = format!("call-{round}");
        window.extend([call(&id), result(&id, 4_000)]);
    }
    let second = split_transcript_for_summarization(
        &window,
        policy(3_000, Some(&prompt)),
        ToolImages::Forwarded,
    );
    assert!(second.cut_inside_turn);
    assert!(matches!(
        second.head[0],
        TranscriptItem::ContextCompaction(_)
    ));
    assert_eq!(second.head[1], prompt);
    assert_eq!(second.tail[0], prompt);
    assert_eq!(second.tail.last(), window.last());
}

fn assert_pairs_intact(items: &[TranscriptItem]) {
    for item in items {
        if let TranscriptItem::ToolResult(result) = item {
            assert!(
                items.iter().any(
                    |other| matches!(other, TranscriptItem::ToolCall(call) if call.id == result.id)
                ),
                "result {} kept without its call",
                result.id
            );
        }
        if let TranscriptItem::ToolCall(call) = item {
            assert!(
                items.iter().any(|other| matches!(other, TranscriptItem::ToolResult(result) if result.id == call.id)),
                "call {} kept without its result",
                call.id
            );
        }
    }
}

/// A Responses round as the runtime records it: a reasoning summary and the
/// output envelope (encrypted reasoning plus the call) before the call and
/// its result.
fn responses_round(id: &str) -> [TranscriptItem; 4] {
    [
        TranscriptItem::ReasoningSummary(roder_api::transcript::ReasoningSummary {
            text: format!("thinking about {id}"),
        }),
        TranscriptItem::ProviderMetadata(serde_json::json!({"output": [
            {"type": "reasoning", "id": format!("rs_{id}"), "encrypted_content": "opaque"},
            {"type": "function_call", "call_id": id, "name": "exec_command", "arguments": "{}"},
        ]})),
        call(id),
        result(id, 4_000),
    ]
}

/// Native calls that only appear in the envelope, with results a round later.
#[test]
fn a_cut_keeps_reasoning_and_envelopes_with_their_round() {
    let mut items = vec![user("task")];
    for round in 0..6 {
        items.extend(responses_round(&format!("call-{round}")));
    }
    // A native call carried only by its envelope; its result comes after a
    // steering message, so no cut may fall between them.
    items.push(TranscriptItem::ProviderMetadata(
        serde_json::json!({"output": [
            {"type": "computer_call", "call_id": "native", "actions": []},
        ]}),
    ));
    let native_at = items.len() - 1;
    items.push(user("steer"));
    // Non-envelope metadata could start a round, but the call is still open.
    items.push(TranscriptItem::ProviderMetadata(
        serde_json::json!({"usage": {}}),
    ));
    items.push(result("native", 4_000));
    let native_result_at = items.len() - 1;
    items.extend(responses_round("call-last"));
    assert!(
        !super::turn_split::round_boundaries(&items, 0)
            .iter()
            .any(|&cut| cut > native_at && cut <= native_result_at),
        "a cut separates the native call from its result"
    );
    let split =
        split_transcript_for_summarization(&items, policy(1_500, None), ToolImages::Forwarded);
    assert!(split.cut_inside_turn);
    let kept_from = split
        .tail
        .iter()
        .position(|item| !matches!(item, TranscriptItem::UserMessage(_)))
        .unwrap();
    // The window resumes at the start of a round: its reasoning summary.
    assert!(
        matches!(split.tail[kept_from], TranscriptItem::ReasoningSummary(_)),
        "{:?}",
        split.tail[kept_from]
    );
    let envelope_calls: Vec<String> = split
        .tail
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::ProviderMetadata(metadata) => Some(metadata),
            _ => None,
        })
        .flat_map(|metadata| metadata["output"].as_array().cloned().unwrap_or_default())
        .filter_map(|output| output["call_id"].as_str().map(String::from))
        .collect();
    for id in &envelope_calls {
        assert!(
            split
                .tail
                .iter()
                .any(|item| matches!(item, TranscriptItem::ToolResult(r) if &r.id == id)),
            "envelope call {id} kept without its result"
        );
    }
    for item in &split.tail {
        if let TranscriptItem::ToolResult(r) = item {
            assert!(
                envelope_calls.contains(&r.id),
                "result {} kept without its envelope",
                r.id
            );
        }
    }
    assert_pairs_intact(&split.tail);
}

#[test]
fn a_zero_threshold_falls_back_to_the_default_round_budget() {
    let policy = RetentionPolicy::for_threshold(Some(0));
    assert_eq!(policy.recent_round_tokens, TOOL_OUTPUT_PROTECT_TOKENS);
    let items = long_turn(3);
    assert!(
        !split_transcript_for_summarization(&items, policy, ToolImages::Forwarded).cut_inside_turn
    );
    assert!(!super::turn_split::cuts_inside_turn(
        &items,
        policy,
        ToolImages::Forwarded
    ));
    let items = long_turn(10);
    let tight = self::policy(3_000, None);
    assert!(super::turn_split::cuts_inside_turn(
        &items,
        tight,
        ToolImages::Forwarded
    ));
}
