use roder_api::reliability::{
    ReliabilityErrorClass, ReliabilityLimitDecision, ReliabilityLimitKind, ReliabilityRequestPolicy,
};
use roder_api::transcript::ToolResultRecord;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeReliabilityConfig {
    pub max_consecutive_tool_failures: u32,
    pub max_tool_failures_per_turn: u32,
    pub max_model_calls_per_turn: Option<u32>,
    /// Whether hitting `max_consecutive_tool_failures` continues the turn
    /// instead of stopping it. A continued streak gets one factual notice (the
    /// streak length and the per-turn failure budget); later failures in the
    /// same streak add nothing until a tool call succeeds. Progress stays
    /// bounded by `max_tool_failures_per_turn` and any configured model-call
    /// limit. `None` follows the profile: interactive turns continue, other
    /// turns stop. The eval profile sets `Some(true)`; `Some(false)` makes
    /// interactive turns stop too.
    pub continue_on_failure_limit: Option<bool>,
    /// Number of times a non-interactive/eval turn may be nudged to keep working
    /// when the model returns a final message with no tool calls. `0` disables
    /// the nudge (default) so interactive completions end promptly.
    pub empty_tool_call_nudges: u32,
    pub provider_retry_max_attempts: u32,
    pub provider_retry_initial_backoff_ms: u64,
    pub provider_retry_backoff_factor: u32,
    pub provider_retry_status_codes: Vec<u16>,
    pub retry_empty_provider_body: bool,
}

impl Default for RuntimeReliabilityConfig {
    fn default() -> Self {
        Self {
            max_consecutive_tool_failures: 5,
            max_tool_failures_per_turn: 128,
            max_model_calls_per_turn: None,
            continue_on_failure_limit: None,
            empty_tool_call_nudges: 0,
            provider_retry_max_attempts: 3,
            provider_retry_initial_backoff_ms: 1_000,
            provider_retry_backoff_factor: 2,
            provider_retry_status_codes: vec![429, 500, 502, 503, 504],
            retry_empty_provider_body: true,
        }
    }
}

impl RuntimeReliabilityConfig {
    /// Whether a consecutive-failure limit hit continues the turn.
    pub fn continues_on_failure_limit(&self, interactive: bool) -> bool {
        self.continue_on_failure_limit.unwrap_or(interactive)
    }
}

impl From<RuntimeReliabilityConfig> for ReliabilityRequestPolicy {
    fn from(config: RuntimeReliabilityConfig) -> Self {
        Self {
            provider_retry_max_attempts: config.provider_retry_max_attempts,
            provider_retry_initial_backoff_ms: config.provider_retry_initial_backoff_ms,
            provider_retry_backoff_factor: config.provider_retry_backoff_factor,
            retry_empty_provider_body: config.retry_empty_provider_body,
            provider_retry_status_codes: config.provider_retry_status_codes,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct TurnReliabilityState {
    model_calls: u32,
    consecutive_tool_failures: u32,
    tool_failures: u32,
    /// The current failure streak already produced a continuation notice.
    streak_notified: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ReliabilityLimitHit {
    pub error_class: ReliabilityErrorClass,
    pub limit_kind: ReliabilityLimitKind,
    pub decision: ReliabilityLimitDecision,
    pub current: u32,
    pub limit: u32,
    pub message: String,
}

pub(crate) fn provider_stream_retry_cause(message: &str) -> Option<&'static str> {
    let lower = message.to_ascii_lowercase();
    if lower.contains("error decoding response body") {
        return Some("stream_decode_error");
    }
    if lower.contains("stream closed before response.completed") {
        return Some("stream_closed_before_completed");
    }
    if lower.contains("stream closed before message_stop") {
        return Some("stream_closed_before_message_stop");
    }
    None
}

impl TurnReliabilityState {
    pub(crate) fn record_model_call(
        &mut self,
        cfg: &RuntimeReliabilityConfig,
        interactive: bool,
    ) -> Option<ReliabilityLimitHit> {
        let limit = cfg.max_model_calls_per_turn?;
        let exhausted = self.model_calls >= limit;
        self.model_calls = self.model_calls.saturating_add(1);
        if exhausted {
            // The per-turn model-call ceiling is the hard loop guard: it always
            // stops the turn regardless of profile. Interactive turns still emit
            // the softer `RequestContinuation` decision for observability parity.
            return Some(limit_hit(
                ReliabilityErrorClass::ProviderError,
                ReliabilityLimitKind::ModelCallsPerTurn,
                self.model_calls,
                limit,
                continuation_decision(interactive),
                "model call limit reached",
            ));
        }
        None
    }

    pub(crate) fn record_tool_results(
        &mut self,
        cfg: &RuntimeReliabilityConfig,
        results: &[ToolResultRecord],
        interactive: bool,
    ) -> Option<ReliabilityLimitHit> {
        for result in results {
            if result.is_error {
                self.tool_failures = self.tool_failures.saturating_add(1);
                self.consecutive_tool_failures = self.consecutive_tool_failures.saturating_add(1);
            } else {
                self.consecutive_tool_failures = 0;
                self.streak_notified = false;
            }
        }
        let streak_limit_hit = self.consecutive_tool_failures >= cfg.max_consecutive_tool_failures;
        let continues = cfg.continues_on_failure_limit(interactive);
        if streak_limit_hit && !continues {
            return Some(limit_hit(
                ReliabilityErrorClass::InvalidArguments,
                ReliabilityLimitKind::ConsecutiveToolFailures,
                self.consecutive_tool_failures,
                cfg.max_consecutive_tool_failures,
                ReliabilityLimitDecision::StopTurn,
                "consecutive tool failure limit reached",
            ));
        }
        if self.tool_failures >= cfg.max_tool_failures_per_turn {
            // The per-turn total is the hard failure ceiling: always stop so a
            // continuation loop cannot spin forever on a broken tool.
            return Some(limit_hit(
                ReliabilityErrorClass::InvalidArguments,
                ReliabilityLimitKind::ToolFailuresPerTurn,
                self.tool_failures,
                cfg.max_tool_failures_per_turn,
                ReliabilityLimitDecision::StopTurn,
                "tool failure limit reached",
            ));
        }
        if streak_limit_hit && !self.streak_notified {
            // One continuation per streak: later failures in the same streak
            // carry on silently until a success starts a new streak.
            return Some(limit_hit(
                ReliabilityErrorClass::InvalidArguments,
                ReliabilityLimitKind::ConsecutiveToolFailures,
                self.consecutive_tool_failures,
                cfg.max_consecutive_tool_failures,
                ReliabilityLimitDecision::RequestContinuation,
                "consecutive tool failure limit reached",
            ));
        }
        None
    }

    /// Records that the current failure streak got its continuation notice and
    /// returns that notice: facts about the streak and the per-turn budget.
    pub(crate) fn notify_failure_streak(&mut self, cfg: &RuntimeReliabilityConfig) -> String {
        self.streak_notified = true;
        format!(
            "[tool failures] The last {} tool calls failed. {} of {} allowed tool failures used this turn.",
            self.consecutive_tool_failures, self.tool_failures, cfg.max_tool_failures_per_turn
        )
    }

    pub(crate) fn tool_failure_count(&self) -> u32 {
        self.tool_failures
    }
}

fn continuation_decision(request_continuation: bool) -> ReliabilityLimitDecision {
    if request_continuation {
        ReliabilityLimitDecision::RequestContinuation
    } else {
        ReliabilityLimitDecision::StopTurn
    }
}

fn limit_hit(
    error_class: ReliabilityErrorClass,
    limit_kind: ReliabilityLimitKind,
    current: u32,
    limit: u32,
    decision: ReliabilityLimitDecision,
    message: &str,
) -> ReliabilityLimitHit {
    ReliabilityLimitHit {
        error_class,
        limit_kind,
        decision,
        current,
        limit,
        message: format!("{message}: {current}/{limit}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(id: &str, is_error: bool) -> ToolResultRecord {
        ToolResultRecord {
            id: id.to_string(),
            name: Some("test".to_string()),
            result: if is_error { "error" } else { "ok" }.to_string(),
            display_payload: None,
            is_error,
        }
    }

    #[test]
    fn reliability_limits_reset_consecutive_failures_after_success() {
        let cfg = RuntimeReliabilityConfig {
            max_consecutive_tool_failures: 2,
            max_tool_failures_per_turn: 128,
            ..RuntimeReliabilityConfig::default()
        };
        let mut state = TurnReliabilityState::default();

        assert!(
            state
                .record_tool_results(&cfg, &[result("first", true)], false)
                .is_none()
        );
        assert!(
            state
                .record_tool_results(&cfg, &[result("success", false)], false)
                .is_none()
        );
        assert!(
            state
                .record_tool_results(&cfg, &[result("second", true)], false)
                .is_none()
        );
        let limit = state
            .record_tool_results(&cfg, &[result("third", true)], false)
            .unwrap();
        assert_eq!(
            limit.limit_kind,
            ReliabilityLimitKind::ConsecutiveToolFailures
        );
        assert_eq!(limit.current, 2);
    }

    #[test]
    fn consecutive_failure_limit_stops_non_interactive_turn_by_default() {
        let cfg = RuntimeReliabilityConfig {
            max_consecutive_tool_failures: 2,
            ..RuntimeReliabilityConfig::default()
        };
        let mut state = TurnReliabilityState::default();
        state.record_tool_results(&cfg, &[result("first", true)], false);
        let limit = state
            .record_tool_results(&cfg, &[result("second", true)], false)
            .unwrap();
        assert_eq!(
            limit.limit_kind,
            ReliabilityLimitKind::ConsecutiveToolFailures
        );
        assert_eq!(limit.decision, ReliabilityLimitDecision::StopTurn);
    }

    #[test]
    fn consecutive_failure_limit_continues_once_per_streak() {
        let cfg = RuntimeReliabilityConfig {
            max_consecutive_tool_failures: 2,
            continue_on_failure_limit: Some(true),
            ..RuntimeReliabilityConfig::default()
        };
        let mut state = TurnReliabilityState::default();
        state.record_tool_results(&cfg, &[result("first", true)], false);
        let limit = state
            .record_tool_results(&cfg, &[result("second", true)], false)
            .unwrap();
        assert_eq!(
            limit.decision,
            ReliabilityLimitDecision::RequestContinuation
        );
        state.notify_failure_streak(&cfg);

        // Further failures in the same streak continue without another notice.
        for id in ["third", "fourth", "fifth"] {
            assert!(
                state
                    .record_tool_results(&cfg, &[result(id, true)], false)
                    .is_none()
            );
        }

        // A success ends the streak; the next streak gets its own notice.
        state.record_tool_results(&cfg, &[result("ok", false)], false);
        state.record_tool_results(&cfg, &[result("sixth", true)], false);
        let limit = state
            .record_tool_results(&cfg, &[result("seventh", true)], false)
            .unwrap();
        assert_eq!(
            limit.decision,
            ReliabilityLimitDecision::RequestContinuation
        );
    }

    #[test]
    fn interactive_turns_continue_by_default_and_can_opt_out() {
        let mut state = TurnReliabilityState::default();
        let cfg = RuntimeReliabilityConfig {
            max_consecutive_tool_failures: 1,
            ..RuntimeReliabilityConfig::default()
        };
        let hit = state
            .record_tool_results(&cfg, &[result("first", true)], true)
            .unwrap();
        assert_eq!(hit.decision, ReliabilityLimitDecision::RequestContinuation);

        let mut state = TurnReliabilityState::default();
        let cfg = RuntimeReliabilityConfig {
            continue_on_failure_limit: Some(false),
            ..cfg
        };
        let hit = state
            .record_tool_results(&cfg, &[result("first", true)], true)
            .unwrap();
        assert_eq!(hit.decision, ReliabilityLimitDecision::StopTurn);
    }

    #[test]
    fn hundred_failure_interactive_turn_gets_one_factual_notice() {
        let cfg = RuntimeReliabilityConfig::default();
        let mut state = TurnReliabilityState::default();
        let mut notices = Vec::new();
        for index in 0..100 {
            let id = format!("call-{index}");
            match state.record_tool_results(&cfg, &[result(&id, true)], true) {
                Some(hit) if hit.decision == ReliabilityLimitDecision::RequestContinuation => {
                    notices.push(state.notify_failure_streak(&cfg));
                }
                Some(hit) => panic!("turn stopped early: {hit:?}"),
                None => {}
            }
        }
        assert_eq!(
            notices,
            vec![
                "[tool failures] The last 5 tool calls failed. 5 of 128 allowed tool failures used this turn."
                    .to_string()
            ]
        );
        // About 25 tokens once, against 20 copies of the 54-token prescriptive
        // prompt (1,080 tokens) before streaks were tracked.
        assert!(notices.iter().map(String::len).sum::<usize>() < 120);
    }

    #[test]
    fn tool_failures_per_turn_always_stops_even_with_continuation_knob() {
        let cfg = RuntimeReliabilityConfig {
            max_consecutive_tool_failures: 100,
            max_tool_failures_per_turn: 2,
            continue_on_failure_limit: Some(true),
            ..RuntimeReliabilityConfig::default()
        };
        let mut state = TurnReliabilityState::default();
        state.record_tool_results(&cfg, &[result("first", true)], false);
        let limit = state
            .record_tool_results(&cfg, &[result("second", true)], false)
            .unwrap();
        assert_eq!(limit.limit_kind, ReliabilityLimitKind::ToolFailuresPerTurn);
        assert_eq!(limit.decision, ReliabilityLimitDecision::StopTurn);
    }

    #[test]
    fn interactive_streak_still_stops_at_the_per_turn_failure_ceiling() {
        let cfg = RuntimeReliabilityConfig::default();
        let mut state = TurnReliabilityState::default();
        let mut stop = None;
        for index in 0..200 {
            let id = format!("call-{index}");
            match state.record_tool_results(&cfg, &[result(&id, true)], true) {
                Some(hit) if hit.decision == ReliabilityLimitDecision::StopTurn => {
                    stop = Some((index + 1, hit));
                    break;
                }
                Some(_) => {
                    state.notify_failure_streak(&cfg);
                }
                None => {}
            }
        }
        let (failures, hit) = stop.expect("per-turn ceiling stops the turn");
        assert_eq!(failures, 128);
        assert_eq!(hit.limit_kind, ReliabilityLimitKind::ToolFailuresPerTurn);
    }

    #[test]
    fn default_model_call_limit_allows_long_agentic_turns() {
        let mut state = TurnReliabilityState::default();
        let cfg = RuntimeReliabilityConfig::default();
        for idx in 0..2048 {
            assert!(state.record_model_call(&cfg, false).is_none());
            assert!(
                state
                    .record_tool_results(&cfg, &[result(&format!("ok-{idx}"), false)], false)
                    .is_none()
            );
        }
    }

    #[test]
    fn explicit_model_call_limit_stops_the_next_call() {
        let mut state = TurnReliabilityState::default();
        let cfg = RuntimeReliabilityConfig {
            max_model_calls_per_turn: Some(1),
            ..Default::default()
        };
        assert!(state.record_model_call(&cfg, false).is_none());
        let hit = state.record_model_call(&cfg, false).unwrap();
        assert_eq!(hit.limit_kind, ReliabilityLimitKind::ModelCallsPerTurn);
    }

    #[test]
    fn provider_stream_retry_cause_classifies_transient_stream_failures() {
        assert_eq!(
            provider_stream_retry_cause("error decoding response body"),
            Some("stream_decode_error")
        );
        assert_eq!(
            provider_stream_retry_cause("stream closed before response.completed"),
            Some("stream_closed_before_completed")
        );
        assert_eq!(
            provider_stream_retry_cause("Anthropic stream closed before message_stop"),
            Some("stream_closed_before_message_stop")
        );
        assert_eq!(provider_stream_retry_cause("invalid request body"), None);
    }
}
