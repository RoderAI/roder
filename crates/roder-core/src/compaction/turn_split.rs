//! Choosing what local compaction summarizes and what it keeps verbatim.
//!
//! The retained window starts at the active turn: its context blocks and its
//! prompt. When that turn alone is larger than the recent-round budget, the
//! cut moves inside it: the turn's user messages stay verbatim, its older tool
//! rounds go to the summarizer, and the newest rounds that fit the budget stay
//! intact. A cut never separates a tool call from its result.

use std::collections::HashMap;

use roder_api::transcript::TranscriptItem;

use crate::tool_result_images::ToolImages;

use super::{
    CompactionSplit, PromptCalibration, TOOL_OUTPUT_PROTECT_TOKENS, estimate_prompt_tokens,
};

/// What compaction keeps after the summary.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RetentionPolicy<'a> {
    /// The active turn's prompt. When absent, or no longer in the window, the
    /// latest user input stands in for it.
    pub turn_prompt: Option<&'a TranscriptItem>,
    /// Token budget for the active turn's retained tool rounds.
    pub recent_round_tokens: u32,
}

impl RetentionPolicy<'_> {
    /// A quarter of the compaction threshold, so a compacted window has room
    /// to grow before the next compaction. A zero threshold means none is
    /// configured.
    pub(crate) fn for_threshold(threshold: Option<u32>) -> RetentionPolicy<'static> {
        RetentionPolicy {
            turn_prompt: None,
            recent_round_tokens: threshold
                .filter(|threshold| *threshold > 0)
                .map_or(TOOL_OUTPUT_PROTECT_TOKENS, |threshold| threshold / 4),
        }
    }

    /// Converts the round budget from reported tokens to the plain estimate
    /// the split measures rounds with, so dense output keeps fewer rounds.
    pub(crate) fn calibrated(mut self, calibration: Option<PromptCalibration>) -> Self {
        if let Some(calibration) = calibration {
            self.recent_round_tokens = calibration.plain_budget(self.recent_round_tokens);
        }
        self
    }

    pub(crate) fn with_turn_prompt(self, prompt: Option<&TranscriptItem>) -> RetentionPolicy<'_> {
        RetentionPolicy {
            turn_prompt: prompt,
            recent_round_tokens: self.recent_round_tokens,
        }
    }
}

/// Split `items` into the head that the summarizer sees and the tail kept
/// verbatim after the summary. Without a cut inside the active turn, the head
/// is every item before the active turn, so nothing is dropped from both;
/// when the active turn covers the whole transcript, the head is the whole
/// transcript too. With a cut inside the turn, the head also carries the
/// turn's older rounds, preceded by its prompt so the summary records the task.
pub(crate) fn split_transcript_for_summarization(
    items: &[TranscriptItem],
    policy: RetentionPolicy<'_>,
    images: ToolImages,
) -> CompactionSplit {
    let Some(anchor) = turn_anchor(items, policy.turn_prompt) else {
        return CompactionSplit {
            head: items.to_vec(),
            tail: items.last().cloned().into_iter().collect(),
            cut_inside_turn: false,
        };
    };
    let start = turn_start(items, anchor);
    if let Some(cut) = cut_inside_turn(items, anchor, start, policy.recent_round_tokens, images) {
        return split_inside_turn(items, anchor, start, cut);
    }
    let head = if start == 0 {
        items.to_vec()
    } else {
        items[..start].to_vec()
    };
    CompactionSplit {
        head,
        tail: items[start..].to_vec(),
        cut_inside_turn: false,
    }
}

/// Whether [`split_transcript_for_summarization`] would cut inside the active
/// turn, without building the split.
pub(crate) fn cuts_inside_turn(
    items: &[TranscriptItem],
    policy: RetentionPolicy<'_>,
    images: ToolImages,
) -> bool {
    turn_anchor(items, policy.turn_prompt).is_some_and(|anchor| {
        let start = turn_start(items, anchor);
        cut_inside_turn(items, anchor, start, policy.recent_round_tokens, images).is_some()
    })
}

/// The retained suffix without a cut inside the turn: from the active turn's
/// context blocks and prompt to the end, or just the last item when there is
/// no user input.
#[cfg(test)]
pub(crate) fn select_compaction_suffix(items: &[TranscriptItem]) -> Vec<TranscriptItem> {
    match turn_anchor(items, None) {
        Some(anchor) => items[turn_start(items, anchor)..].to_vec(),
        None => items.last().cloned().into_iter().collect(),
    }
}

/// Index of the active turn's prompt.
pub(crate) fn turn_anchor(
    items: &[TranscriptItem],
    prompt: Option<&TranscriptItem>,
) -> Option<usize> {
    prompt
        .and_then(|prompt| items.iter().rposition(|item| item == prompt))
        .or_else(|| {
            items.iter().rposition(|item| {
                matches!(item, TranscriptItem::UserMessage(message) if !message.is_context_block())
            })
        })
}

/// The prompt's index moved back over the context blocks sent right before
/// it, so the active turn's context survives compaction with it.
fn turn_start(items: &[TranscriptItem], anchor: usize) -> usize {
    let mut start = anchor;
    while start > 0 && items[start - 1].is_context_block() {
        start -= 1;
    }
    start
}

/// The earliest round boundary after the prompt whose rounds fit `budget`,
/// or the start of the last round when none do. `None` when the turn already
/// fits or has no boundary that leaves a round to summarize.
fn cut_inside_turn(
    items: &[TranscriptItem],
    anchor: usize,
    start: usize,
    budget: u32,
    images: ToolImages,
) -> Option<usize> {
    if estimate_prompt_tokens(&items[start..], images) <= budget {
        return None;
    }
    let cuts = round_boundaries(items, anchor);
    let mut suffix_tokens = vec![0_u32; items.len() + 1];
    for index in (anchor + 1..items.len()).rev() {
        suffix_tokens[index] = suffix_tokens[index + 1].saturating_add(estimate_prompt_tokens(
            std::slice::from_ref(&items[index]),
            images,
        ));
    }
    cuts.iter()
        .copied()
        .find(|&cut| suffix_tokens[cut] <= budget)
        .or_else(|| cuts.last().copied())
}

/// Indexes after the prompt where a new model round begins and every tool
/// call before it has its result before it. A boundary always leaves at least
/// one item before it to summarize.
pub(crate) fn round_boundaries(items: &[TranscriptItem], anchor: usize) -> Vec<usize> {
    let mut last_result: HashMap<&str, usize> = HashMap::new();
    for (index, item) in items.iter().enumerate().skip(anchor + 1) {
        if let TranscriptItem::ToolResult(result) = item {
            last_result.insert(result.id.as_str(), index);
        }
    }
    let mut boundaries = Vec::new();
    // Highest index holding a result for a call seen so far.
    let mut pending_until = 0;
    let mut summarizable = false;
    for index in anchor + 1..items.len() {
        let item = &items[index];
        if summarizable
            && pending_until < index
            && starts_round(item)
            && ends_round(&items[index - 1])
        {
            boundaries.push(index);
        }
        let calls: Vec<&str> = match item {
            TranscriptItem::UserMessage(_) => continue,
            TranscriptItem::ToolCall(call) => vec![call.id.as_str()],
            TranscriptItem::ProviderMetadata(metadata) => provider_call_ids(metadata).collect(),
            _ => Vec::new(),
        };
        summarizable = true;
        for id in calls {
            if let Some(&result) = last_result.get(id) {
                pending_until = pending_until.max(result);
            }
        }
    }
    boundaries
}

fn starts_round(item: &TranscriptItem) -> bool {
    matches!(
        item,
        TranscriptItem::AssistantMessage(_)
            | TranscriptItem::ReasoningSummary(_)
            | TranscriptItem::ToolCall(_)
            | TranscriptItem::ProviderMetadata(_)
    )
}

fn ends_round(item: &TranscriptItem) -> bool {
    matches!(
        item,
        TranscriptItem::ToolResult(_) | TranscriptItem::UserMessage(_) | TranscriptItem::Error(_)
    )
}

/// Call IDs of native tool calls carried in a provider output envelope.
fn provider_call_ids(metadata: &serde_json::Value) -> impl Iterator<Item = &str> {
    metadata
        .get("output")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| {
            item.get("type")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|kind| kind.ends_with("_call"))
        })
        .filter_map(|item| item.get("call_id").and_then(serde_json::Value::as_str))
}

fn split_inside_turn(
    items: &[TranscriptItem],
    anchor: usize,
    start: usize,
    cut: usize,
) -> CompactionSplit {
    let summarized = &items[anchor + 1..cut];
    let kept_messages = summarized
        .iter()
        .filter(|item| matches!(item, TranscriptItem::UserMessage(_)));
    let mut head = items[..start].to_vec();
    head.push(items[anchor].clone());
    head.extend(
        summarized
            .iter()
            .filter(|item| !matches!(item, TranscriptItem::UserMessage(_)))
            .cloned(),
    );
    let mut tail = items[start..=anchor].to_vec();
    tail.extend(kept_messages.cloned());
    tail.extend_from_slice(&items[cut..]);
    CompactionSplit {
        head,
        tail,
        cut_inside_turn: true,
    }
}
