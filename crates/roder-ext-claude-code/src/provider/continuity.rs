use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};

use claude_code_sdk_rust::{ImageSource, InputContentBlock, UserMessageInput};
use roder_api::inference::AgentInferenceRequest;
use roder_api::transcript::TranscriptItem;

/// Tracks the persisted `claude` CLI session so successive turns resume it
/// instead of replaying the whole transcript. `synced` holds a per-item
/// fingerprint of the transcript prefix the CLI session is already known to
/// contain (everything up to and including the last assistant message of the
/// previous turn). If a later request no longer extends that prefix — e.g.
/// Roder compacted the transcript or a brand-new conversation started — the
/// fingerprint check fails and the provider falls back to a fresh full send.
#[derive(Debug, Default)]
pub(super) struct SessionContinuity {
    session_id: Option<String>,
    synced: Vec<u64>,
}

/// Outcome of deciding whether the upcoming turn resumes the persisted CLI
/// session (sending only the new transcript tail) or starts fresh (sending the
/// whole transcript).
pub(super) struct TurnPlan {
    pub(super) resume_session_id: Option<String>,
    pub(super) content: UserMessageInput,
    /// Fingerprint of the transcript prefix the session will be known to
    /// contain once this turn is sent. Committed to `SessionContinuity` only
    /// after the turn completes successfully.
    pub(super) synced: Vec<u64>,
}

pub(super) fn plan_turn(
    session_reuse_enabled: bool,
    continuity: &Arc<Mutex<SessionContinuity>>,
    request: &AgentInferenceRequest,
) -> TurnPlan {
    let fingerprints = transcript_fingerprints(&request.transcript);
    // The CLI session always contains everything up to and including the
    // previous turn's final assistant message; only items after it are new
    // input the resumed session has not seen yet.
    let boundary = delta_boundary(&request.transcript);

    if session_reuse_enabled && let Ok(state) = continuity.lock() {
        let can_resume = state.session_id.is_some()
            && boundary > 0
            && is_prefix(&state.synced, &fingerprints)
            && boundary <= request.transcript.len();
        if can_resume {
            let delta = prompt_from_delta(request, boundary);
            if input_has_content(&delta) {
                return TurnPlan {
                    resume_session_id: state.session_id.clone(),
                    content: delta,
                    // After this resume the session covers the full current
                    // transcript (prior items + this new tail).
                    synced: fingerprints,
                };
            }
        }
    }

    // Fresh send: replay the whole transcript and start a new session. The
    // synced baseline becomes the current transcript so the next turn can
    // resume from here.
    TurnPlan {
        resume_session_id: None,
        content: prompt_from_request(request),
        synced: fingerprints,
    }
}

/// Records the resumable session id and the transcript prefix it now covers so
/// the next turn can resume instead of replaying the full transcript.
pub(super) fn commit_session(
    continuity: &Arc<Mutex<SessionContinuity>>,
    session_id: Option<&str>,
    synced: &[u64],
) {
    let Some(session_id) = session_id.filter(|value| !value.trim().is_empty()) else {
        // No usable session id: force a fresh send next turn rather than
        // resuming against a session we cannot name.
        clear_session(continuity);
        return;
    };
    if let Ok(mut state) = continuity.lock() {
        state.session_id = Some(session_id.to_string());
        state.synced = synced.to_vec();
    }
}

pub(super) fn clear_session(continuity: &Arc<Mutex<SessionContinuity>>) {
    if let Ok(mut state) = continuity.lock() {
        state.session_id = None;
        state.synced.clear();
    }
}

fn prompt_from_request(request: &AgentInferenceRequest) -> UserMessageInput {
    prompt_from_items(request, &request.transcript)
}

/// Builds the prompt from only the transcript items at/after `boundary`, used
/// when resuming a persisted CLI session that already holds the earlier items.
fn prompt_from_delta(request: &AgentInferenceRequest, boundary: usize) -> UserMessageInput {
    let tail = request.transcript.get(boundary..).unwrap_or(&[]);
    prompt_from_items(request, tail)
}

/// Renders the transcript `items` into a CLI prompt. When all visible items
/// are user messages (first turn or a resumed-session delta), their text is
/// forwarded verbatim without wrapper noise; multi-role replays (after
/// compaction or a session reset) use compact readable section headers. Any
/// images carried by user messages are decoded into real image content blocks
/// so Claude receives the pixels instead of a base64 string dumped into text.
fn prompt_from_items(
    request: &AgentInferenceRequest,
    items: &[TranscriptItem],
) -> UserMessageInput {
    let visible: Vec<&TranscriptItem> = items
        .iter()
        .filter(|item| !matches!(item, TranscriptItem::ProviderMetadata(_)))
        .collect();
    let only_user_messages = visible
        .iter()
        .all(|item| matches!(item, TranscriptItem::UserMessage(_)));

    let mut parts = Vec::new();
    let mut images = Vec::new();
    for item in visible {
        match item {
            TranscriptItem::UserMessage(message) => {
                for image in &message.images {
                    if let Some(block) = image_block_from_url(&image.image_url) {
                        images.push(block);
                    }
                }
                if !message.text.is_empty() {
                    if only_user_messages {
                        parts.push(message.text.clone());
                    } else {
                        parts.push(format!("[User]\n{}", message.text));
                    }
                }
            }
            TranscriptItem::AssistantMessage(message) => {
                if !message.text.is_empty() {
                    parts.push(format!("[Assistant]\n{}", message.text));
                }
            }
            TranscriptItem::ReasoningSummary(summary) => {
                if !summary.text.is_empty() {
                    parts.push(format!("[Reasoning]\n{}", summary.text));
                }
            }
            TranscriptItem::ToolCall(call) => {
                parts.push(format!(
                    "[Tool call: {} ({})]\n{}",
                    call.name, call.id, call.arguments
                ));
            }
            TranscriptItem::ToolResult(result) => {
                let label = result.name.as_deref().unwrap_or(result.id.as_str());
                let header = if result.is_error {
                    format!("[Tool error: {label} ({})]", result.id)
                } else {
                    format!("[Tool result: {label} ({})]", result.id)
                };
                parts.push(format!("{header}\n{}", result.result));
            }
            TranscriptItem::FileChange(change) => {
                parts.push(format!("[File {}: {}]", change.change_type, change.path));
            }
            TranscriptItem::ContextCompaction(compaction) => {
                if !compaction.summary.is_empty() {
                    parts.push(format!("[Context summary]\n{}", compaction.summary));
                }
            }
            TranscriptItem::Error(err) => {
                if !err.message.is_empty() {
                    parts.push(format!("[Error]\n{}", err.message));
                }
            }
            TranscriptItem::ProviderMetadata(_) => {}
        }
    }
    if let Some(value) = request
        .metadata
        .get("prompt")
        .and_then(|value| value.as_str())
    {
        parts.push(value.to_string());
    }
    let text = if parts.is_empty() {
        "Continue the current Roder turn.".to_string()
    } else {
        parts.join("\n\n")
    };

    if images.is_empty() {
        UserMessageInput::Text(text)
    } else {
        let mut blocks = Vec::with_capacity(images.len() + 1);
        blocks.push(InputContentBlock::text(text));
        blocks.extend(images);
        UserMessageInput::Blocks(blocks)
    }
}

/// Converts a Roder `InputImage` URL into a Claude image content block.
///
/// `data:<mime>;base64,<payload>` URLs become base64 image sources; plain
/// `http(s)` URLs become URL image sources. Anything else (e.g. an unsupported
/// scheme) is skipped.
fn image_block_from_url(url: &str) -> Option<InputContentBlock> {
    if let Some(source) = ImageSource::from_data_url(url) {
        return Some(InputContentBlock::image(source));
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        return Some(InputContentBlock::image(ImageSource::Url {
            url: url.to_string(),
        }));
    }
    None
}

/// True when the input carries any text or image content worth sending.
fn input_has_content(input: &UserMessageInput) -> bool {
    match input {
        UserMessageInput::Text(text) => !text.trim().is_empty(),
        UserMessageInput::Blocks(blocks) => !blocks.is_empty(),
    }
}

/// Index of the first transcript item the CLI session has NOT seen yet: the
/// position just after the previous turn's last assistant message and any
/// provider output that directly follows it (tool calls after its last text
/// segment, thinking, metadata). Returns 0 when there is no prior assistant
/// message (first turn -> send everything).
pub(super) fn delta_boundary(transcript: &[TranscriptItem]) -> usize {
    let Some(last_assistant) = transcript
        .iter()
        .rposition(|item| matches!(item, TranscriptItem::AssistantMessage(_)))
    else {
        return 0;
    };
    let trailing_output = transcript[last_assistant + 1..]
        .iter()
        .take_while(|item| {
            matches!(
                item,
                TranscriptItem::ToolCall(_)
                    | TranscriptItem::ToolResult(_)
                    | TranscriptItem::ReasoningSummary(_)
                    | TranscriptItem::ProviderMetadata(_)
            )
        })
        .count();
    last_assistant + 1 + trailing_output
}

fn transcript_fingerprints(transcript: &[TranscriptItem]) -> Vec<u64> {
    transcript.iter().map(fingerprint_item).collect()
}

fn fingerprint_item(item: &TranscriptItem) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{item:?}").hash(&mut hasher);
    hasher.finish()
}

/// True when `prefix` is a (non-strict) leading slice of `full`.
fn is_prefix(prefix: &[u64], full: &[u64]) -> bool {
    prefix.len() <= full.len() && full[..prefix.len()] == *prefix
}
