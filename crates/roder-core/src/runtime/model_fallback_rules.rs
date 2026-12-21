use std::collections::HashSet;

use roder_api::catalog::{PROVIDER_MOCK, REASONING_NONE};
use roder_api::inference::{ModelSelection, ReasoningConfig};
use roder_api::inference_routing::InferenceRoutingCandidate;
use roder_api::transcript::TranscriptItem;

pub(super) const FRONTIER_FALLBACK_PRIORITY: &[(&str, &str)] = &[
    ("claude-code", "claude-fable-5-2"),
    ("codex", "gpt-6.2-astra"),
    ("claude-code", "claude-opus-5-6"),
    ("claude-code", "claude-opus-5-5"),
    ("anthropic", "claude-fable-5-2"),
    ("openai", "gpt-6.2-astra"),
    ("codex", "gpt-6.2-sol"),
    ("anthropic", "claude-opus-5-6"),
    ("anthropic", "claude-opus-5-5"),
    ("claude-code", "fable"),
    ("claude-code", "claude-fable-5-1"),
    ("anthropic", "claude-fable-5-1"),
    ("openai", "gpt-6.2-sol"),
    ("codex", "gpt-6.1-sol"),
    ("claude-code", "claude-sonnet-5-6"),
    ("claude-code", "claude-sonnet-5-5"),
    ("anthropic", "claude-sonnet-5-6"),
    ("anthropic", "claude-sonnet-5-5"),
    ("gemini", "gemini-3.1-pro-preview"),
];

const REASONING_STRENGTH_ORDER: &[&str] = &["ultra", "max", "xhigh", "high", "medium", "low"];

const SAFETY_INTERRUPTION_MARKERS: &[&str] = &[
    "this part of the response was interrupted before it finished",
    "a safety check stopped my response",
    "safety check stopped my response",
    "response was stopped by a safety check",
    "can't continue with it in this session",
    "cannot continue with it in this session",
    "can't continue in this session",
    "cannot continue in this session",
    "so i'm not continuing",
    "so i am not continuing",
];

const EARLY_REFUSAL_PHRASES: &[&str] = &[
    "i cannot assist with",
    "i can't assist with",
    "i'm unable to assist",
    "i am unable to assist",
    "i cannot help with",
    "i can't help with",
    "i won't be able to help with",
    "i'm sorry, i can't",
    "i'm sorry, but i cannot",
    "sorry, i cannot",
    "i must decline",
    "i have to decline",
    "i cannot fulfill this request",
    "flagged for possible cybersecurity risk",
    "violates our usage policy",
    "against my safety guidelines",
    "can't continue with",
    "cannot continue with",
    "unable to continue",
    "i stopped partway through",
    "i stopped while still",
    "i didn't finish this task",
    "i did not finish this task",
];

const POLICY_ERROR_MARKERS: &[&str] = &[
    "flagged for possible cybersecurity risk",
    "content_policy_violation",
    "usage_policy",
    "safety_system",
    "blocked by content filter",
    "safety check stopped",
    "violates our usage policies",
];

const AUTH_ERROR_MARKERS: &[&str] = &[
    "failed to authenticate",
    "oauth session expired",
    "token has expired",
    "token expired",
    "authentication_error",
    "invalid api key",
    "invalid_api_key",
    "unauthorized",
    "status 401",
    "http 401",
    "not logged in",
    "please run `claude login`",
];

const FILE_MUTATING_TOOLS: &[&str] = &["write_file", "edit", "multi_edit", "apply_patch"];

pub(super) struct FallbackTrigger {
    pub(super) reason: String,
    pub(super) is_policy_refusal: bool,
    pub(super) exclude_provider: bool,
}

pub(super) fn provider_family(provider: &str) -> &str {
    match provider {
        "claude-code" | "anthropic" => "anthropic",
        "codex" | "openai" => "openai",
        "gemini" | "vertex" => "google",
        other => other,
    }
}

pub(super) fn detect_safety_interruption(
    reasoning_text: &str,
    assistant_text: &str,
) -> Option<&'static str> {
    let reasoning_lower = reasoning_text.to_ascii_lowercase();
    let assistant_lower = assistant_text.to_ascii_lowercase();
    SAFETY_INTERRUPTION_MARKERS
        .iter()
        .copied()
        .find(|marker| reasoning_lower.contains(marker) || assistant_lower.contains(marker))
}

pub(super) fn detect_unproductive_refusal(
    assistant_text: &str,
    transcript: &[TranscriptItem],
    turn_start_idx: usize,
) -> Option<&'static str> {
    let trimmed = assistant_text.trim();
    if trimmed.is_empty() || trimmed.len() > 2_400 {
        return None;
    }
    if turn_has_file_mutations(transcript, turn_start_idx) {
        return None;
    }
    let text_lower = trimmed.to_ascii_lowercase();
    EARLY_REFUSAL_PHRASES
        .iter()
        .copied()
        .find(|phrase| text_lower.contains(phrase))
}

pub(super) fn classify_provider_error_for_fallback(error_msg: &str) -> FallbackTrigger {
    let lower = error_msg.to_ascii_lowercase();
    let is_policy_refusal = POLICY_ERROR_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
        || (lower.contains("invalid_prompt")
            && (lower.contains("policy") || lower.contains("safety") || lower.contains("risk")));
    let exclude_provider = AUTH_ERROR_MARKERS
        .iter()
        .any(|marker| lower.contains(marker));
    let reason = if is_policy_refusal {
        format!("provider policy block: {}", truncate_reason(error_msg))
    } else if exclude_provider {
        format!("provider auth failure: {}", truncate_reason(error_msg))
    } else {
        format!("provider error: {}", truncate_reason(error_msg))
    };
    FallbackTrigger {
        reason,
        is_policy_refusal,
        exclude_provider,
    }
}

fn turn_has_file_mutations(transcript: &[TranscriptItem], start_idx: usize) -> bool {
    let slice = transcript
        .get(start_idx.min(transcript.len())..)
        .unwrap_or(&[]);
    slice.iter().any(|item| match item {
        TranscriptItem::FileChange(_) => true,
        TranscriptItem::ToolResult(result) => {
            !result.is_error
                && result
                    .name
                    .as_deref()
                    .is_some_and(|name| FILE_MUTATING_TOOLS.contains(&name))
        }
        _ => false,
    })
}

pub(super) fn prune_refused_round_tail(transcript: &mut Vec<TranscriptItem>, floor_len: usize) {
    while transcript.len() > floor_len {
        let should_prune = matches!(
            transcript.last(),
            Some(
                TranscriptItem::AssistantMessage(_)
                    | TranscriptItem::ReasoningSummary(_)
                    | TranscriptItem::Error(_)
                    | TranscriptItem::ProviderMetadata(_)
            )
        );
        if should_prune {
            transcript.pop();
        } else {
            break;
        }
    }
    let start = floor_len.min(transcript.len());
    let answered_ids: HashSet<String> = transcript[start..]
        .iter()
        .filter_map(|item| match item {
            TranscriptItem::ToolResult(res) => Some(res.id.clone()),
            _ => None,
        })
        .collect();
    let mut idx = start;
    while idx < transcript.len() {
        let remove = matches!(
            &transcript[idx],
            TranscriptItem::ToolCall(call) if !answered_ids.contains(&call.id)
        );
        if remove {
            transcript.remove(idx);
        } else {
            idx += 1;
        }
    }
}

pub(super) fn pick_fallback_candidate<'a>(
    candidates: &'a [InferenceRoutingCandidate],
    excluded_models: &[ModelSelection],
    excluded_providers: &[String],
    excluded_families: &[String],
    has_images: bool,
) -> Option<&'a InferenceRoutingCandidate> {
    candidates
        .iter()
        .filter(|candidate| candidate.available)
        .filter(|candidate| !has_images || candidate.capabilities.image_input)
        .filter(|candidate| {
            !excluded_providers
                .iter()
                .any(|provider| provider == &candidate.selection.provider)
        })
        .filter(|candidate| {
            !excluded_models.iter().any(|excluded| {
                excluded.provider == candidate.selection.provider
                    && excluded.model == candidate.selection.model
            })
        })
        .min_by_key(|candidate| {
            let is_mock = candidate.selection.provider == PROVIDER_MOCK;
            let same_refused_family = excluded_families
                .iter()
                .any(|family| family == provider_family(&candidate.selection.provider));
            let rank = FRONTIER_FALLBACK_PRIORITY
                .iter()
                .position(|(p, m)| {
                    *p == candidate.selection.provider && *m == candidate.selection.model
                })
                .unwrap_or(FRONTIER_FALLBACK_PRIORITY.len());
            (
                is_mock,
                same_refused_family,
                rank,
                candidate.provider.sort_order,
            )
        })
}

pub(super) fn clamp_reasoning_for_candidate(
    requested: Option<&str>,
    candidate: &InferenceRoutingCandidate,
) -> Option<ReasoningConfig> {
    let supported = &candidate.model.supported_reasoning;
    if supported.is_empty() {
        return None;
    }
    if let Some(level) = requested.map(str::trim).filter(|v| !v.is_empty()) {
        if level == REASONING_NONE {
            return Some(ReasoningConfig::default());
        }
        if supported.iter().any(|opt| opt.effort == level) {
            return Some(ReasoningConfig {
                enabled: true,
                level: Some(level.to_string()),
            });
        }
        if let Some(start_idx) = REASONING_STRENGTH_ORDER.iter().position(|e| *e == level) {
            for weaker in &REASONING_STRENGTH_ORDER[start_idx + 1..] {
                if supported.iter().any(|opt| opt.effort == *weaker) {
                    return Some(ReasoningConfig {
                        enabled: true,
                        level: Some((*weaker).to_string()),
                    });
                }
            }
        }
    }
    candidate.model.default_reasoning.as_deref().map(|level| {
        if level == REASONING_NONE {
            ReasoningConfig::default()
        } else {
            ReasoningConfig {
                enabled: true,
                level: Some(level.to_string()),
            }
        }
    })
}

fn truncate_reason(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.len() <= 160 {
        trimmed.to_string()
    } else {
        let mut end = 160;
        while !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &trimmed[..end])
    }
}
