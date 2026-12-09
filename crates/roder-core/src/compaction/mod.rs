mod calibration;
#[cfg(test)]
mod context_block_tests;
#[cfg(test)]
mod head_coverage_tests;
mod overflow;
#[cfg(test)]
mod overflow_tests;
mod prune_summary;
mod retained_window;
#[cfg(test)]
mod retained_window_tests;
#[cfg(test)]
mod tests;
mod turn_split;
#[cfg(test)]
mod turn_split_tests;

use roder_api::catalog::{ModelCatalogEntry, lookup_provider_model};
use roder_api::transcript::{ContextCompactionRecord, TranscriptItem};

use crate::tool_result_images::ToolImages;

pub(crate) use calibration::{PromptCalibration, RequestUsage};
pub(crate) use overflow::{fit_summary_head, shrink_for_context_retry, summary_input_len};
#[cfg(test)]
use prune_summary::PRUNED_TOOL_OUTPUT_PREFIX;
#[cfg(test)]
pub(crate) use prune_summary::truncate;
pub(crate) use prune_summary::{
    accept_llm_compaction_summary, build_compaction_summary_prompt, build_compaction_verify_prompt,
    format_llm_compaction_summary, prune_avoids_full_compaction, prune_tool_outputs_in_transcript,
    reduce_native_compaction_tool_outputs, summarize_items, summarize_transcript,
};
pub(crate) use retained_window::{
    replay_from_local_boundary, stable_head_len, stored_compaction_record,
};
#[cfg(test)]
pub(crate) use turn_split::select_compaction_suffix;
pub(crate) use turn_split::{
    RetentionPolicy, cuts_inside_turn, split_transcript_for_summarization,
};

pub(crate) const TOOL_OUTPUT_PROTECT_TOKENS: u32 = 40_000;
pub(crate) const TOOL_OUTPUT_PRUNE_MIN_SAVINGS_TOKENS: u32 = 20_000;
pub(crate) const COMPACTION_HYSTERESIS_TOKENS: u32 = 5_000;
pub(crate) const COMPACTION_SUMMARY_PROMPT_MARKER: &str = "RODER_COMPACTION_STATE_SNAPSHOT";

#[derive(Debug, Clone, Default)]
pub(crate) struct CompactionOptions {
    /// When false, skip threshold-driven compaction if this turn already compacted.
    pub allow_repeat: bool,
    /// Manual `/compact` or emergency paths bypass threshold and hysteresis guards.
    pub force: bool,
    /// Plain token estimate of the window the last compaction left, for
    /// hysteresis coalescing.
    pub hysteresis_baseline: Option<u32>,
    /// Provider-reported sizing for the thread, set by the runtime when it
    /// checks a whole-request threshold. The threshold and hysteresis checks
    /// use the plain estimate when absent.
    pub calibration: Option<PromptCalibration>,
    /// Optional user hint from `/compact <hint>`.
    pub preserve_hint: Option<String>,
    /// The active turn's prompt, kept verbatim when compaction cuts inside
    /// the turn.
    pub turn_prompt: Option<TranscriptItem>,
    /// The thread's stable context head, as it leads the active turn's
    /// window. Later turns send it again ahead of the history, so local
    /// compaction leaves it in place instead of summarizing it.
    pub stable_head: Vec<TranscriptItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CompactionSkipReason {
    NewInput,
    BelowThreshold,
    PruneSufficient,
    Hysteresis,
    AlreadyCompactedThisTurn,
    /// What compaction cannot shrink (instructions, tool schemas) is over the
    /// threshold on its own and the transcript itself is small.
    NothingToCompact,
}

impl CompactionSkipReason {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::NewInput => "new_input",
            Self::BelowThreshold => "below_threshold",
            Self::PruneSufficient => "prune_sufficient",
            Self::Hysteresis => "hysteresis",
            Self::AlreadyCompactedThisTurn => "already_compacted_this_turn",
            Self::NothingToCompact => "nothing_to_compact",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct ToolOutputPruneResult {
    pub items: Vec<TranscriptItem>,
    pub pruned_tool_count: u32,
    pub tokens_saved: u32,
}

#[derive(Debug, Clone)]
pub(crate) struct CompactionSplit {
    /// Items the summary covers.
    pub head: Vec<TranscriptItem>,
    /// Items kept verbatim after the summary.
    pub tail: Vec<TranscriptItem>,
    /// True when older rounds of the active turn moved into the head.
    pub cut_inside_turn: bool,
}

pub(crate) fn estimate_prompt_tokens(items: &[TranscriptItem], images: ToolImages) -> u32 {
    let chars: usize = items
        .iter()
        .filter(|item| !matches!(item, TranscriptItem::ProviderMetadata(_)))
        .map(item_text_len)
        .sum();
    chars_to_tokens(chars)
        .saturating_add(crate::prompt_accounting::extra_prompt_tokens(items, images))
}

/// The prompt estimate corrected by the provider's reported input tokens
/// when the thread has a calibration, otherwise the plain estimate.
pub(crate) fn calibrated_prompt_tokens(
    items: &[TranscriptItem],
    images: ToolImages,
    calibration: Option<PromptCalibration>,
) -> u32 {
    calibrated_tokens(estimate_prompt_tokens(items, images), calibration)
}

fn calibrated_tokens(estimated: u32, calibration: Option<PromptCalibration>) -> u32 {
    calibration.map_or(estimated, |calibration| calibration.estimate(estimated))
}

pub(crate) fn trim_to_last_compaction_boundary(items: Vec<TranscriptItem>) -> Vec<TranscriptItem> {
    let Some(idx) = items.iter().rposition(is_compaction_boundary) else {
        return items;
    };
    if matches!(items[idx], TranscriptItem::ContextCompaction(_)) {
        return replay_from_local_boundary(items, idx);
    }
    crate::runtime::turn_compaction::committed_replay(items, idx)
}

/// Local `ContextCompaction` summaries and opaque provider compaction items both
/// mark a hard context boundary. Subsequent turns must start at the latest
/// boundary so server-side (OpenAI/Anthropic) compaction is not undone by
/// replaying the full pre-compact history.
pub(crate) fn is_compaction_boundary(item: &TranscriptItem) -> bool {
    match item {
        TranscriptItem::ContextCompaction(_) => true,
        TranscriptItem::ProviderMetadata(metadata) => provider_metadata_has_compaction(metadata),
        _ => false,
    }
}

pub(crate) fn provider_metadata_has_compaction(metadata: &serde_json::Value) -> bool {
    ["output", "compacted_input"].iter().any(|key| {
        metadata
            .get(key)
            .and_then(serde_json::Value::as_array)
            .is_some_and(|output| output.iter().any(is_provider_compaction_item))
    })
}

pub(crate) fn is_provider_compaction_item(item: &serde_json::Value) -> bool {
    item.get("type")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|kind| kind.contains("compaction"))
}

/// Build a minimal ProviderMetadata envelope that carries a server-side
/// compaction item as the next-input boundary.
pub(crate) fn provider_metadata_from_compaction_item(item: serde_json::Value) -> serde_json::Value {
    serde_json::json!({ "output": [item] })
}

/// Ensure `metadata.output` contains `compaction_item` (by id when present).
/// Returns true when the item is present after this call.
pub(crate) fn ensure_provider_metadata_compaction(
    metadata: &mut serde_json::Value,
    compaction_item: &serde_json::Value,
) -> bool {
    let Some(output) = metadata.as_object_mut().map(|object| {
        object
            .entry("output")
            .or_insert_with(|| serde_json::json!([]))
    }) else {
        return false;
    };
    let Some(array) = output.as_array_mut() else {
        *output = serde_json::json!([compaction_item.clone()]);
        return true;
    };
    let already_present = match compaction_item
        .get("id")
        .and_then(serde_json::Value::as_str)
    {
        Some(id) => array.iter().any(|item| {
            item.get("id")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|existing| existing == id)
        }),
        None => array.iter().any(is_provider_compaction_item),
    };
    if !already_present {
        array.push(compaction_item.clone());
    }
    true
}

pub(crate) fn compaction_skip_reason(
    items: &[TranscriptItem],
    model_entry: Option<&ModelCatalogEntry>,
    threshold_override: Option<u32>,
    options: &CompactionOptions,
    images: ToolImages,
) -> Option<CompactionSkipReason> {
    if options.force || transcript_contains_context_limit_failure(items) {
        return None;
    }
    if !options.allow_repeat && transcript_already_compacted(items) {
        return Some(CompactionSkipReason::AlreadyCompactedThisTurn);
    }
    let estimated_tokens = calibrated_prompt_tokens(items, images, options.calibration);
    if !meets_compaction_threshold(estimated_tokens, model_entry, threshold_override) {
        return Some(CompactionSkipReason::BelowThreshold);
    }
    // A calibrated estimate counts the whole request. When what the
    // transcript does not account for (instructions, tool schemas) is over
    // the threshold on its own and the transcript is under the hysteresis
    // step, a summary cannot bring the request back below the threshold and
    // would only cost a request.
    if let Some(calibration) = options.calibration {
        let transcript = calibration.transcript_share(estimate_prompt_tokens(items, images));
        let fixed = estimated_tokens.saturating_sub(transcript);
        if transcript < COMPACTION_HYSTERESIS_TOKENS
            && meets_compaction_threshold(fixed, model_entry, threshold_override)
        {
            return Some(CompactionSkipReason::NothingToCompact);
        }
    }
    if let Some(baseline) = options.hysteresis_baseline
        && estimated_tokens
            < calibrated_tokens(baseline, options.calibration)
                .saturating_add(COMPACTION_HYSTERESIS_TOKENS)
    {
        return Some(CompactionSkipReason::Hysteresis);
    }
    None
}

#[cfg(test)]
pub(crate) fn should_compact_transcript(
    items: &[TranscriptItem],
    model_entry: Option<&ModelCatalogEntry>,
    threshold_override: Option<u32>,
    options: &CompactionOptions,
) -> bool {
    compaction_skip_reason(
        items,
        model_entry,
        threshold_override,
        options,
        ToolImages::Forwarded,
    )
    .is_none()
}

pub(super) fn meets_compaction_threshold(
    estimated_tokens: u32,
    model_entry: Option<&ModelCatalogEntry>,
    threshold_override: Option<u32>,
) -> bool {
    let emergency_limit =
        model_entry.and_then(|entry| (entry.context_window > 0).then_some(entry.context_window));
    let threshold = threshold_override
        .or_else(|| model_entry.map(|entry| entry.auto_compact_token_limit))
        .unwrap_or(0);
    if model_entry.is_some_and(|entry| entry.supports_compaction) {
        emergency_limit.is_some_and(|limit| estimated_tokens >= limit)
    } else {
        threshold > 0 && estimated_tokens >= threshold
    }
}

fn transcript_already_compacted(items: &[TranscriptItem]) -> bool {
    items.iter().any(is_compaction_boundary)
}

pub(super) fn item_prompt_tokens(item: &TranscriptItem) -> u32 {
    chars_to_tokens(item_text_len(item))
}

pub(crate) fn item_text_len(item: &TranscriptItem) -> usize {
    match item {
        TranscriptItem::UserMessage(message) => message.text.len(),
        TranscriptItem::AssistantMessage(message) => message.text.len(),
        TranscriptItem::ReasoningSummary(summary) => summary.text.len(),
        TranscriptItem::ToolCall(call) => call.arguments.len() + call.name.len(),
        TranscriptItem::ToolResult(result) => result.result.len(),
        TranscriptItem::FileChange(change) => change.path.len() + change.change_type.len(),
        TranscriptItem::ContextCompaction(compaction) => compaction.summary.len(),
        TranscriptItem::Error(error) => error.message.len(),
        TranscriptItem::ProviderMetadata(_) => 0,
    }
}

pub(super) fn chars_to_tokens(chars: usize) -> u32 {
    u32::try_from(chars.div_ceil(4)).unwrap_or(u32::MAX)
}

pub(crate) fn estimate_text_tokens(text: &str) -> u32 {
    chars_to_tokens(text.len())
}

/// True when a provider/runtime error indicates the prompt exceeded the model
/// context / maximum prompt length.
pub(crate) fn is_context_overflow_failure(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<roder_api::provider_error::ProviderFailure>()
        .is_some_and(|failure| {
            matches!(
                failure.kind,
                roder_api::provider_error::ProviderFailureKind::ContextWindowExceeded
                    | roder_api::provider_error::ProviderFailureKind::RequestTooLarge
            )
        })
}

pub(crate) fn is_context_limit_failure_message(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("context window")
        || message.contains("input exceeds")
        || message.contains("response.incomplete")
        || message.contains("prompt is too long")
        || message.contains("prompt too long")
        || message.contains("maximum prompt length")
        || message.contains("max prompt length")
        || message.contains("prompt length is")
        || (message.contains("prompt length") && message.contains("token"))
        || (message.contains("request contains")
            && message.contains("token")
            && message.contains("maximum"))
        || message.contains("context_length_exceeded")
        || message.contains("exceed_context_size_error")
        || message.contains("context length exceeded")
        || message.contains("maximum context length")
        || message.contains("max context length")
}

pub(crate) fn transcript_contains_context_limit_failure(items: &[TranscriptItem]) -> bool {
    items.iter().any(|item| {
        let TranscriptItem::Error(error) = item else {
            return false;
        };
        is_context_limit_failure_message(&error.message)
    })
}

pub(crate) fn model_entry_for_compaction(
    provider: &str,
    model: &str,
) -> Option<&'static ModelCatalogEntry> {
    lookup_provider_model(provider, model)
}

pub(crate) fn build_compaction_record(summary: String) -> TranscriptItem {
    TranscriptItem::ContextCompaction(ContextCompactionRecord::new(summary))
}
