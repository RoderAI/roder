use roder_api::catalog::ModelCatalogEntry;
use roder_api::transcript::{ToolResultRecord, TranscriptItem};

use crate::tool_result_images::ToolImages;

use super::{
    COMPACTION_HEAD_RATIO, COMPACTION_SUMMARY_PROMPT_MARKER, CompactionSplit,
    TOOL_OUTPUT_PROTECT_TOKENS, TOOL_OUTPUT_PRUNE_MIN_SAVINGS_TOKENS, ToolOutputPruneResult,
    chars_to_tokens, estimate_prompt_tokens, estimate_text_tokens, item_prompt_tokens,
    meets_compaction_threshold,
};

pub(super) const PRUNED_TOOL_OUTPUT_NOTICE: &str = "[tool output pruned from context to save tokens; rerun the tool with narrower scope if needed]";

/// Reduce just the text of tool results after native compaction rejects a
/// window. Keep the newest evidence first, and leave messages, call IDs,
/// images (including required computer screenshots), and opaque state intact.
pub(crate) fn reduce_native_compaction_tool_outputs(items: &mut [TranscriptItem]) -> u32 {
    const MAX_RECENT_RESULT_BYTES: usize = 16_000;
    let mut remaining = TOOL_OUTPUT_PROTECT_TOKENS as usize * 4;
    let mut reduced = 0;
    for item in items.iter_mut().rev() {
        let TranscriptItem::ToolResult(result) = item else {
            continue;
        };
        let limit = remaining.min(MAX_RECENT_RESULT_BYTES);
        if result.result.len() <= limit {
            remaining -= result.result.len();
            continue;
        }
        let notice = pruned_tool_output_text(&result.name, &result.result);
        if notice.len() >= result.result.len() {
            continue;
        }
        let keep = result
            .result
            .floor_char_boundary(limit.saturating_sub(notice.len() + 1));
        result.result.truncate(keep);
        if keep > 0 {
            result.result.push('\n');
        }
        result.result.push_str(&notice);
        remaining = remaining.saturating_sub(result.result.len());
        reduced += 1;
    }
    reduced
}

pub(crate) fn prune_tool_outputs_in_transcript(items: &[TranscriptItem]) -> ToolOutputPruneResult {
    let mut protected_tokens = 0_u32;
    let mut pruned_tool_count = 0_u32;
    let mut tokens_saved = 0_u32;
    let mut pruned = Vec::with_capacity(items.len());
    let notice_tokens = chars_to_tokens(PRUNED_TOOL_OUTPUT_NOTICE.len());

    for item in items.iter().rev() {
        if protected_tokens < TOOL_OUTPUT_PROTECT_TOKENS {
            protected_tokens = protected_tokens.saturating_add(item_prompt_tokens(item));
            pruned.push(item.clone());
            continue;
        }

        if let TranscriptItem::ToolResult(result) = item {
            let original_tokens = chars_to_tokens(result.result.len());
            if original_tokens <= notice_tokens {
                pruned.push(item.clone());
                continue;
            }
            pruned_tool_count += 1;
            tokens_saved =
                tokens_saved.saturating_add(original_tokens.saturating_sub(notice_tokens));
            pruned.push(TranscriptItem::ToolResult(ToolResultRecord {
                id: result.id.clone(),
                name: result.name.clone(),
                result: pruned_tool_output_text(&result.name, &result.result),
                display_payload: result.display_payload.clone(),
                is_error: result.is_error,
            }));
            continue;
        }

        pruned.push(item.clone());
    }

    pruned.reverse();
    ToolOutputPruneResult {
        items: pruned,
        pruned_tool_count,
        tokens_saved,
    }
}

pub(crate) fn prune_avoids_full_compaction(
    prune_result: &ToolOutputPruneResult,
    model_entry: Option<&ModelCatalogEntry>,
    threshold_override: Option<u32>,
    images: ToolImages,
) -> bool {
    prune_result.tokens_saved >= TOOL_OUTPUT_PRUNE_MIN_SAVINGS_TOKENS
        && !meets_compaction_threshold(
            estimate_prompt_tokens(&prune_result.items, images),
            model_entry,
            threshold_override,
        )
}

pub(crate) fn split_transcript_for_summarization(items: &[TranscriptItem]) -> CompactionSplit {
    let suffix = select_compaction_suffix(items);
    let suffix_start = items.len().saturating_sub(suffix.len());
    let head = items[..suffix_start].to_vec();
    if head.is_empty() {
        return CompactionSplit {
            head: items.to_vec(),
            tail: Vec::new(),
        };
    }

    CompactionSplit { head, tail: suffix }
}

pub(crate) fn head_items_for_summary_prompt(
    head: &[TranscriptItem],
    images: ToolImages,
) -> Vec<TranscriptItem> {
    if head.is_empty() {
        return Vec::new();
    }
    let total_head_tokens = estimate_prompt_tokens(head, images);
    let summary_target_tokens =
        ((total_head_tokens as f32 * COMPACTION_HEAD_RATIO).round() as u32).max(1);
    let mut summarized_tokens = 0_u32;
    let mut split_at = head.len();
    for (index, item) in head.iter().enumerate() {
        summarized_tokens = summarized_tokens.saturating_add(item_prompt_tokens(item));
        if summarized_tokens >= summary_target_tokens {
            split_at = index + 1;
            break;
        }
    }
    head[..split_at.min(head.len())].to_vec()
}

pub(crate) fn select_compaction_suffix(items: &[TranscriptItem]) -> Vec<TranscriptItem> {
    if let Some(idx) = items
        .iter()
        .rposition(|item| matches!(item, TranscriptItem::UserMessage(_)))
    {
        items[idx..].to_vec()
    } else {
        items.last().cloned().into_iter().collect()
    }
}

pub(crate) fn summarize_transcript(items: &[TranscriptItem]) -> String {
    let mut lines = Vec::with_capacity(items.len());
    lines.push("Previous transcript was compacted. Key retained facts:".to_string());
    for item in items.iter().take(items.len().saturating_sub(1)) {
        match item {
            TranscriptItem::UserMessage(message) => {
                lines.push(format!("- user: {}", truncate(&message.text)));
            }
            TranscriptItem::AssistantMessage(message) => {
                lines.push(format!("- assistant: {}", truncate(&message.text)));
            }
            TranscriptItem::ToolResult(ToolResultRecord { name, result, .. }) => {
                let name = name.as_deref().unwrap_or("tool");
                lines.push(format!("- {name} result: {}", truncate(result)));
            }
            TranscriptItem::ContextCompaction(compaction) => {
                lines.push(format!(
                    "- prior summary: {}",
                    truncate(&compaction.summary)
                ));
            }
            TranscriptItem::ProviderMetadata(_) => {}
            _ => {}
        }
    }
    lines.join("\n")
}

pub(crate) fn build_compaction_summary_prompt(
    head: &[TranscriptItem],
    preserve_hint: Option<&str>,
) -> String {
    let mut sections = Vec::with_capacity(16);
    sections.extend([
        COMPACTION_SUMMARY_PROMPT_MARKER.to_string(),
        "Summarize the conversation history below into a compact state snapshot.".to_string(),
        "Use this structure:".to_string(),
        "<state_snapshot>".to_string(),
        "goal: ...".to_string(),
        "constraints: ...".to_string(),
        "progress: ...".to_string(),
        "decisions: ...".to_string(),
        "files_and_artifacts: ...".to_string(),
        "open_questions: ...".to_string(),
        "next_steps: ...".to_string(),
        "</state_snapshot>".to_string(),
        "Keep only durable facts needed to continue work. Omit raw tool dumps.".to_string(),
    ]);
    if let Some(hint) = preserve_hint.filter(|text| !text.trim().is_empty()) {
        sections.push(format!("User asked to preserve: {hint}"));
    }
    sections.push("Conversation to summarize:".to_string());
    sections.push(render_transcript_for_summary(head));
    sections.join("\n")
}

pub(crate) fn build_compaction_verify_prompt(summary: &str) -> String {
    format!(
        "{COMPACTION_SUMMARY_PROMPT_MARKER}\n\
         Review the state snapshot below. Return a tighter version only if it preserves the same facts with fewer tokens.\n\
         If it is already concise, repeat it unchanged.\n\n\
         {summary}"
    )
}

pub(crate) fn accept_llm_compaction_summary(
    head: &[TranscriptItem],
    summary: &str,
    images: ToolImages,
) -> bool {
    let head_tokens = estimate_prompt_tokens(head, images);
    let summary_tokens = estimate_text_tokens(summary);
    !summary.trim().is_empty() && summary_tokens < head_tokens
}

pub(crate) fn format_llm_compaction_summary(summary: &str) -> String {
    format!("Previous transcript was compacted. State snapshot:\n{summary}")
}

fn render_transcript_for_summary(items: &[TranscriptItem]) -> String {
    let mut lines = Vec::with_capacity(items.len());
    for item in items {
        match item {
            TranscriptItem::UserMessage(message) => {
                lines.push(format!(
                    "USER: {}",
                    truncate_for_summary(&message.text, 2_000)
                ));
            }
            TranscriptItem::AssistantMessage(message) => {
                lines.push(format!(
                    "ASSISTANT: {}",
                    truncate_for_summary(&message.text, 2_000)
                ));
            }
            TranscriptItem::ToolResult(ToolResultRecord { name, result, .. }) => {
                let name = name.as_deref().unwrap_or("tool");
                lines.push(format!(
                    "TOOL {name}: {}",
                    truncate_for_summary(result, 1_200)
                ));
            }
            TranscriptItem::ContextCompaction(compaction) => {
                lines.push(format!(
                    "PRIOR SUMMARY: {}",
                    truncate_for_summary(&compaction.summary, 1_200)
                ));
            }
            TranscriptItem::ProviderMetadata(_) => {}
            _ => {}
        }
    }
    lines.join("\n")
}

fn pruned_tool_output_text(name: &Option<String>, original: &str) -> String {
    let tool = name.as_deref().unwrap_or("tool");
    format!(
        "{PRUNED_TOOL_OUTPUT_NOTICE}\nTool: {tool}\nOriginal bytes: {}\nOriginal lines: {}",
        original.len(),
        original.lines().count()
    )
}

/// Drop one bulky non-boundary item so a second compaction/retry can fit under
/// the provider prompt limit. Prefers the newest tool/assistant/reasoning item
/// before the active user turn (or before a trailing error), and never removes
/// compaction boundaries or the latest user message when alternatives exist.
pub(crate) fn strip_last_message_before_error(items: Vec<TranscriptItem>) -> Vec<TranscriptItem> {
    if items.len() < 2 {
        return items;
    }
    let mut out = items;

    let latest_user = out
        .iter()
        .rposition(|item| matches!(item, TranscriptItem::UserMessage(_)));

    let is_strippable = |item: &TranscriptItem| {
        !matches!(
            item,
            TranscriptItem::ContextCompaction(_)
                | TranscriptItem::ProviderMetadata(_)
                | TranscriptItem::Error(_)
        )
    };

    let strip_at = latest_user
        .and_then(|user_idx| {
            out[..user_idx]
                .iter()
                .enumerate()
                .rev()
                .find(|(_, item)| is_strippable(item))
                .map(|(idx, _)| idx)
        })
        .or_else(|| {
            out.iter()
                .enumerate()
                .rev()
                .find(|(idx, item)| {
                    is_strippable(item)
                        && latest_user.is_none_or(|user_idx| *idx != user_idx || out.len() > 2)
                })
                .map(|(idx, _)| idx)
        });

    if let Some(idx) = strip_at {
        out.remove(idx);
    }
    out
}

pub(crate) fn truncate(text: &str) -> String {
    truncate_for_summary(text, 240)
}

/// Collapses runs of whitespace and truncates to at most `limit` UTF-8 bytes
/// in O(limit) memory instead of normalizing the entire input string first.
fn truncate_for_summary(text: &str, limit: usize) -> String {
    let mut out = String::with_capacity(limit.min(text.len()).saturating_add(3));
    let mut truncated = false;
    for word in text.split_whitespace() {
        let sep_len = usize::from(!out.is_empty());
        if out.len() + sep_len + word.len() <= limit {
            if sep_len == 1 {
                out.push(' ');
            }
            out.push_str(word);
        } else {
            if sep_len == 1 && out.len() < limit {
                out.push(' ');
            }
            let remaining = limit.saturating_sub(out.len());
            let mut end = remaining.min(word.len());
            while end > 0 && !word.is_char_boundary(end) {
                end -= 1;
            }
            out.push_str(&word[..end]);
            truncated = true;
            break;
        }
    }
    if truncated {
        out.push_str("...");
    }
    out
}
