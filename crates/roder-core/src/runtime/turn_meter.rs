//! Opt-in descriptive per-round meter (`[context] meter = true`).
//!
//! After each tool round the runtime appends one status line to the last
//! tool result of that round. The line reports state only (round, context
//! fill, thread input tokens with cached share, turn time) and never gives
//! advice. Thread totals exclude subagent usage.
//!
//! The meter is written to the turn's in-memory transcript only. Tool results
//! are persisted before the meter is stamped, so reloads never see it. Later
//! rounds of the same turn resend the same stamped items, which keeps the
//! request prefix byte-stable within the turn for prompt caching.

use std::time::{Duration as StdDuration, Instant};

use super::turn_driver::TurnState;
use super::*;

pub(super) struct TurnMeterState {
    started: Instant,
    /// Thread totals persisted before this turn; the turn's own usage is added live.
    thread_at_start: ThreadUsageMetadata,
}

/// Everything one meter line describes.
#[derive(Debug, Clone, Default)]
pub(super) struct MeterReading {
    /// 1-based round index within the turn.
    pub(super) round: usize,
    pub(super) context_tokens: Option<u32>,
    pub(super) context_window: Option<u32>,
    pub(super) thread_prompt_tokens: u64,
    pub(super) thread_cached_prompt_tokens: u64,
    pub(super) turn_elapsed: StdDuration,
}

pub(super) const METER_PREFIX: &str = "[meter]";

/// Separates the meter from the tool output it is appended to.
const METER_SEPARATOR: &str = "\n\n";

/// Formats one descriptive line, e.g.
/// `[meter] round 7 ctx 184K/500K thread in 2.4M 93% cached turn 14m`.
/// The format is kept to about 30 o200k tokens because it is resent on
/// every later round of the turn.
pub(super) fn format_meter(reading: &MeterReading) -> String {
    let mut line = format!("{METER_PREFIX} round {}", reading.round);
    if let Some(tokens) = reading.context_tokens {
        line.push_str(&format!(" ctx {}", context_tokens(tokens)));
        if let Some(window) = reading.context_window {
            line.push_str(&format!("/{}", context_tokens(window)));
        }
    }
    line.push_str(&format!(
        " thread in {}",
        compact_tokens(reading.thread_prompt_tokens)
    ));
    if let Some(cached) = reading
        .thread_cached_prompt_tokens
        .min(reading.thread_prompt_tokens)
        .saturating_mul(100)
        .checked_div(reading.thread_prompt_tokens)
    {
        line.push_str(&format!(" {cached}% cached"));
    }
    line.push_str(&format!(" turn {}", compact_elapsed(reading.turn_elapsed)));
    line
}

/// Context fill and window in whole thousands, so the line stays precise
/// near the limit even for million-token windows (`1049K/1050K`, not `1.0M/1.1M`).
fn context_tokens(tokens: u32) -> String {
    if tokens < 1_000 {
        tokens.to_string()
    } else {
        format!("{}K", (u64::from(tokens) + 500) / 1_000)
    }
}

/// Two significant figures below ten units, whole units above.
fn compact_tokens(tokens: u64) -> String {
    let scaled = |unit: f64, suffix: &str| {
        let value = tokens as f64 / unit;
        if value < 9.95 {
            format!("{value:.1}{suffix}")
        } else {
            format!("{}{suffix}", value.round())
        }
    };
    if tokens < 1_000 {
        tokens.to_string()
    } else if tokens < 999_500 {
        scaled(1_000.0, "K")
    } else {
        scaled(1_000_000.0, "M")
    }
}

/// Removes meter lines stamped this turn. Compaction calls this before it
/// summarises or archives the window, so a stale meter never reaches a
/// persisted compaction record or pre-compaction history artifact.
pub(crate) fn strip_turn_meters(transcript: &mut [TranscriptItem]) {
    for item in transcript {
        if let TranscriptItem::ToolResult(result) = item
            && let Some((body, line)) = result.result.rsplit_once(METER_SEPARATOR)
            && line.starts_with(METER_PREFIX)
            && !line.contains('\n')
        {
            let body_len = body.len();
            result.result.truncate(body_len);
        }
    }
}

fn compact_elapsed(elapsed: StdDuration) -> String {
    let seconds = elapsed.as_secs();
    if seconds < 60 {
        format!("{seconds}s")
    } else if seconds < 3_600 {
        format!("{}m", seconds / 60)
    } else {
        format!("{}h{:02}m", seconds / 3_600, (seconds % 3_600) / 60)
    }
}

impl Runtime {
    /// Starts the meter for a turn when `[context] meter` is enabled. Thread
    /// totals are read once here; the turn's own usage is added per round.
    pub(super) async fn begin_turn_meter(
        &self,
        cfg: &RuntimeConfig,
        thread_id: &ThreadId,
    ) -> Option<TurnMeterState> {
        if !cfg.turn_meter {
            return None;
        }
        let thread_at_start = match &self.thread_store {
            Some(store) => store
                .load_thread_metadata(thread_id)
                .await
                .ok()
                .flatten()
                .and_then(|metadata| metadata.usage)
                .unwrap_or_default(),
            None => ThreadUsageMetadata::default(),
        };
        Some(TurnMeterState {
            started: Instant::now(),
            thread_at_start,
        })
    }

    /// Appends the meter line to the tool result at `result_index` in the
    /// in-memory transcript. Never persisted.
    pub(super) async fn stamp_turn_meter(
        &self,
        state: &mut TurnState,
        round_index: usize,
        result_index: usize,
    ) {
        let Some(meter) = &state.meter else {
            return;
        };
        let usage = self.turn_usage_view(&state.turn_id).await;
        let mut thread = meter.thread_at_start.clone();
        if let Some(turn) = &usage.turn {
            thread.add_token_usage(turn);
        }
        let line = format_meter(&MeterReading {
            round: round_index + 1,
            context_tokens: usage.latest.as_ref().map(TokenUsage::context_window_tokens),
            context_window: crate::context_window::effective_context_window(
                &state.cfg,
                &state.provider,
                &state.model,
            ),
            thread_prompt_tokens: thread.prompt_tokens,
            thread_cached_prompt_tokens: thread.cached_prompt_tokens,
            turn_elapsed: meter.started.elapsed(),
        });
        if let Some(TranscriptItem::ToolResult(result)) = state.transcript.get_mut(result_index) {
            result.result.push_str(METER_SEPARATOR);
            result.result.push_str(&line);
        }
    }
}
