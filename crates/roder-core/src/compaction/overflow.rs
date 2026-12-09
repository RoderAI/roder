//! Shrinking history after a provider rejects a request as too large.
//!
//! Both paths keep every user message (the task first among them) and the
//! newest work, and take room from the middle: older tool outputs first. What
//! was removed is stated with counts, never with advice.

use roder_api::transcript::{ToolResultRecord, TranscriptItem};

use super::prune_summary::{
    PRUNED_TOOL_OUTPUT_PREFIX, pruned_tool_output_text, render_transcript_for_summary,
};

/// Share of the target size reserved for the newest items of the summary input.
const SUMMARY_RECENT_SHARE: usize = 3;
/// Largest tool output a context retry keeps in the newest round, in bytes.
const RETRY_RECENT_RESULT_BYTES: usize = 16_000;

/// Summary input reduced to fit a smaller request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FittedSummaryHead {
    pub items: Vec<TranscriptItem>,
    /// Counts of what was left out, for the summary prompt.
    pub omitted: String,
}

/// Reduce the summarizer's input to at most `target_chars` of rendered text.
/// User messages and prior summaries always stay. The newest items up to a
/// third of the target stay complete. Older tool outputs become size notes,
/// oldest first; if that is not enough, older assistant and tool items are
/// left out, oldest first. `None` when nothing could be removed.
pub(crate) fn fit_summary_head(
    head: &[TranscriptItem],
    target_chars: usize,
) -> Option<FittedSummaryHead> {
    let mut items = head.to_vec();
    let mut lens: Vec<usize> = items.iter().map(item_rendered_len).collect();
    let recent_start = recent_start(&lens, target_chars / SUMMARY_RECENT_SHARE);
    let mut total = joined_len(&lens);
    let mut pruned = 0;
    for index in 0..recent_start {
        if total <= target_chars {
            break;
        }
        if let TranscriptItem::ToolResult(result) = &mut items[index]
            && let Some(note) = prune_note(result)
        {
            result.result = note;
            let len = item_rendered_len(&items[index]);
            total = total - lens[index] + len;
            lens[index] = len;
            pruned += 1;
        }
    }
    let mut removed = vec![false; items.len()];
    let mut dropped = DroppedCounts::default();
    for index in 0..recent_start {
        if total <= target_chars {
            break;
        }
        if lens[index] == 0 || protected_in_summary(&items[index]) {
            continue;
        }
        removed[index] = true;
        total = total.saturating_sub(lens[index] + 1);
        dropped.record(&items[index]);
    }
    if pruned == 0 && dropped.total() == 0 {
        return None;
    }
    let items: Vec<_> = items
        .into_iter()
        .zip(removed)
        .filter_map(|(item, removed)| (!removed).then_some(item))
        .collect();
    let mut omitted = Vec::new();
    if pruned > 0 {
        omitted.push(format!(
            "{pruned} older tool outputs replaced by size notes"
        ));
    }
    if dropped.total() > 0 {
        omitted.push(dropped.describe());
    }
    Some(FittedSummaryHead {
        items,
        omitted: format!("{}.", omitted.join("; ")),
    })
}

/// Rendered summary-input length of `items`, in bytes.
pub(crate) fn summary_input_len(items: &[TranscriptItem]) -> usize {
    rendered_len(items)
}

/// Shrink the live window before retrying a request the provider rejected as
/// too large. Every tool output except the newest round's becomes a size
/// note; when there is none to replace, the newest round's outputs keep only
/// their last 16 KB. Nothing is removed, so calls stay paired with results.
/// Returns how many outputs changed.
pub(crate) fn shrink_for_context_retry(items: &mut [TranscriptItem]) -> u32 {
    let newest_round = items
        .iter()
        .rposition(|item| matches!(item, TranscriptItem::ToolCall(_)))
        .unwrap_or(items.len());
    let mut changed = 0;
    for item in &mut items[..newest_round] {
        if let TranscriptItem::ToolResult(result) = item
            && let Some(note) = prune_note(result)
        {
            result.result = note;
            changed += 1;
        }
    }
    if changed > 0 {
        return changed;
    }
    for item in &mut items[newest_round..] {
        if let TranscriptItem::ToolResult(result) = item
            && let Some(kept) = keep_tail(result, RETRY_RECENT_RESULT_BYTES)
        {
            result.result = kept;
            changed += 1;
        }
    }
    changed
}

fn prune_note(result: &ToolResultRecord) -> Option<String> {
    if result.result.starts_with(PRUNED_TOOL_OUTPUT_PREFIX) {
        return None;
    }
    let note = pruned_tool_output_text(&result.name, &result.result);
    (note.len() < result.result.len()).then_some(note)
}

fn keep_tail(result: &ToolResultRecord, limit: usize) -> Option<String> {
    let text = &result.result;
    if text.len() <= limit || text.starts_with(PRUNED_TOOL_OUTPUT_PREFIX) {
        return None;
    }
    let tool = result.name.as_deref().unwrap_or("tool");
    let notice = |kept: usize| {
        format!(
            "{PRUNED_TOOL_OUTPUT_PREFIX} {tool}; kept last {kept} of {} bytes, {} lines total]",
            text.len(),
            text.lines().count()
        )
    };
    // Size the notice with the widest possible kept count; the real one is
    // never longer.
    let mut start = text.len() - limit.saturating_sub(notice(text.len()).len() + 1);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    let kept = &text[start..];
    Some(format!("{}\n{kept}", notice(kept.len())))
}

/// First index of the newest items that together render within `budget`.
fn recent_start(lens: &[usize], budget: usize) -> usize {
    let mut used = 0;
    let mut start = lens.len();
    while start > 0 && used + lens[start - 1] <= budget {
        used += lens[start - 1];
        start -= 1;
    }
    start
}

fn protected_in_summary(item: &TranscriptItem) -> bool {
    matches!(
        item,
        TranscriptItem::UserMessage(_) | TranscriptItem::ContextCompaction(_)
    )
}

fn item_rendered_len(item: &TranscriptItem) -> usize {
    render_transcript_for_summary(std::slice::from_ref(item)).len()
}

/// Length of the rendered lines joined by newlines; items that render
/// nothing add no line.
fn joined_len(lens: &[usize]) -> usize {
    let visible = lens.iter().filter(|len| **len > 0).count();
    lens.iter().sum::<usize>() + visible.saturating_sub(1)
}

fn rendered_len(items: &[TranscriptItem]) -> usize {
    render_transcript_for_summary(items).len()
}

#[derive(Default)]
struct DroppedCounts {
    assistant: usize,
    reasoning: usize,
    tool_results: usize,
    other: usize,
}

impl DroppedCounts {
    fn record(&mut self, item: &TranscriptItem) {
        match item {
            TranscriptItem::AssistantMessage(_) => self.assistant += 1,
            TranscriptItem::ReasoningSummary(_) => self.reasoning += 1,
            TranscriptItem::ToolResult(_) => self.tool_results += 1,
            _ => self.other += 1,
        }
    }

    fn total(&self) -> usize {
        self.assistant + self.reasoning + self.tool_results + self.other
    }

    fn describe(&self) -> String {
        let parts: Vec<String> = [
            (self.assistant, "assistant messages"),
            (self.reasoning, "reasoning summaries"),
            (self.tool_results, "tool outputs"),
            (self.other, "other items"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, label)| format!("{count} {label}"))
        .collect();
        format!(
            "{} older items removed ({})",
            self.total(),
            parts.join(", ")
        )
    }
}
