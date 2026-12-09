//! Calibrating the prompt estimate with provider-reported input tokens.
//!
//! The runtime sizes a transcript at four characters per token and leaves
//! out the instructions and tool schemas the request also carries. Digit- and
//! JSON-heavy tool output tokenizes at about two characters per token, so
//! that estimate can sit at less than half of what the provider counts and
//! compaction triggers late.
//!
//! When a sampling request reports usage, the reported prompt tokens become
//! the anchor: the size of the whole request for the transcript it carried.
//! A later transcript is the anchor plus the estimated change since, and the
//! change is scaled by how many reported tokens the last growth step cost per
//! estimated token. Without reported usage the plain estimate stands.

use roder_api::inference::TokenUsage;

/// Density of reported tokens per estimated token, in thousandths.
const UNIT_DENSITY: u32 = 1_000;
/// Growth never counts for less than the plain estimate, and one unusual
/// step (reasoning replay, a provider-side rewrite) cannot multiply it by
/// more than this.
const MAX_DENSITY: u32 = 4_000;
/// Estimated growth below this is too small to measure density from.
const MIN_DENSITY_SAMPLE_TOKENS: u32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PromptCalibration {
    /// Prompt tokens the provider reported for the latest sampling request.
    reported: u32,
    /// The plain estimate of the transcript that request carried.
    estimated: u32,
    /// Reported tokens per estimated token of transcript growth, in
    /// thousandths.
    density: u32,
    /// The window was compacted after the anchor, so the next request is not
    /// a growth step to measure density from.
    compacted_since: bool,
}

/// The usage events of one sampling request, reduced to what can size it.
///
/// Decided when the stream completes rather than per event: a provider that
/// runs its own agent loop (Claude Code) reports each inner request without
/// `context_tokens` and only marks the final, summed event with it.
#[derive(Debug, Default)]
pub(crate) struct RequestUsage {
    latest: Option<TokenUsage>,
    agent_loop: bool,
}

impl RequestUsage {
    pub(crate) fn observe(&mut self, usage: &TokenUsage) {
        self.agent_loop |= usage.context_tokens.is_some();
        if usage.prompt_tokens > 0 {
            self.latest = Some(usage.clone());
        }
    }

    /// The usage that sizes the request, or `None` when nothing was reported
    /// or any event came from a provider-side agent loop.
    pub(crate) fn single_request(self) -> Option<TokenUsage> {
        self.latest.filter(|_| !self.agent_loop)
    }
}

impl PromptCalibration {
    /// The calibration after a sampling request whose transcript was
    /// estimated at `estimated` tokens and whose response reported `usage`.
    ///
    /// Returns `previous` unchanged when the usage cannot size one request:
    /// no prompt tokens, or `context_tokens` set, which marks a provider that
    /// runs its own agent loop and sums the prompt of every request in it.
    pub(crate) fn observe(
        previous: Option<Self>,
        estimated: u32,
        usage: &TokenUsage,
    ) -> Option<Self> {
        if usage.prompt_tokens == 0 || usage.context_tokens.is_some() {
            return previous;
        }
        let density = previous.map_or(UNIT_DENSITY, |previous| {
            previous
                .measured_density(estimated, usage.prompt_tokens)
                .unwrap_or(previous.density)
        });
        Some(Self {
            reported: usage.prompt_tokens,
            estimated,
            density,
            compacted_since: false,
        })
    }

    /// Calibrated size of a transcript the plain estimate puts at
    /// `estimated` tokens. Never below the plain estimate.
    pub(crate) fn estimate(&self, estimated: u32) -> u32 {
        let scaled = |tokens: u32| {
            u32::try_from(u64::from(tokens) * u64::from(self.density) / u64::from(UNIT_DENSITY))
                .unwrap_or(u32::MAX)
        };
        let calibrated = if estimated >= self.estimated {
            self.reported
                .saturating_add(scaled(estimated - self.estimated))
        } else {
            self.reported
                .saturating_sub(scaled(self.estimated - estimated))
        };
        calibrated.max(estimated)
    }

    /// Reported tokens the transcript itself accounts for, out of a request
    /// that also carries instructions and tool schemas: the part compaction
    /// can shrink.
    pub(crate) fn transcript_share(&self, estimated: u32) -> u32 {
        u32::try_from(u64::from(estimated) * u64::from(self.density) / u64::from(UNIT_DENSITY))
            .unwrap_or(u32::MAX)
    }

    /// The plain-estimate size that calibrates to `tokens`: the inverse of
    /// [`Self::estimate`] for budgets expressed in reported tokens.
    pub(crate) fn plain_budget(&self, tokens: u32) -> u32 {
        u32::try_from(u64::from(tokens) * u64::from(UNIT_DENSITY) / u64::from(self.density))
            .unwrap_or(u32::MAX)
    }

    /// Marks a compaction, so the next anchor keeps the current density.
    pub(crate) fn mark_compacted(&mut self) {
        self.compacted_since = true;
    }

    fn measured_density(&self, estimated: u32, reported: u32) -> Option<u32> {
        if self.compacted_since {
            return None;
        }
        let growth = estimated.checked_sub(self.estimated)?;
        let reported_growth = reported.checked_sub(self.reported)?;
        if growth < MIN_DENSITY_SAMPLE_TOKENS {
            return None;
        }
        let density = u64::from(reported_growth) * u64::from(UNIT_DENSITY) / u64::from(growth);
        Some(density.clamp(u64::from(UNIT_DENSITY), u64::from(MAX_DENSITY)) as u32)
    }
}

#[cfg(test)]
mod tests {
    use roder_api::transcript::{TranscriptItem, UserMessage};

    use super::super::{
        COMPACTION_HYSTERESIS_TOKENS, CompactionOptions, CompactionSkipReason,
        compaction_skip_reason,
    };
    use super::*;
    use crate::tool_result_images::ToolImages;

    fn usage(prompt: u32) -> TokenUsage {
        TokenUsage::new(prompt, 10, prompt + 10)
    }

    #[test]
    fn anchors_on_reported_prompt_tokens_and_adds_estimated_growth() {
        // The request carried instructions and tools the estimate never saw.
        let calibration = PromptCalibration::observe(None, 100, &usage(5_400)).unwrap();
        assert_eq!(calibration.estimate(100), 5_400);
        assert_eq!(calibration.estimate(1_100), 6_400);
        // A smaller transcript (after compaction) moves down from the anchor.
        assert_eq!(calibration.estimate(40), 5_340);
    }

    #[test]
    fn growth_is_scaled_by_the_measured_density() {
        // 1,000 estimated tokens of digits cost 1,625 reported tokens.
        let first = PromptCalibration::observe(None, 100, &usage(5_400));
        let second = PromptCalibration::observe(first, 1_100, &usage(7_025)).unwrap();
        assert_eq!(second.estimate(1_100), 7_025);
        assert_eq!(second.estimate(2_100), 8_650);
        assert_eq!(second.estimate(100), 5_400);
        assert_eq!(second.plain_budget(3_250), 2_000);
    }

    #[test]
    fn density_stays_between_the_plain_estimate_and_the_cap() {
        let first = PromptCalibration::observe(None, 1_000, &usage(6_000));
        // Prose at five characters per token never counts below chars/4.
        let sparse = PromptCalibration::observe(first, 2_000, &usage(6_800)).unwrap();
        assert_eq!(sparse.estimate(3_000), 7_800);
        // One outlier step is capped at four reported tokens per estimated.
        let dense = PromptCalibration::observe(first, 2_000, &usage(16_000)).unwrap();
        assert_eq!(dense.estimate(3_000), 20_000);
    }

    #[test]
    fn small_or_negative_steps_keep_the_previous_density() {
        let first = PromptCalibration::observe(None, 100, &usage(5_400));
        let second = PromptCalibration::observe(first, 1_100, &usage(7_400));
        // Too little growth to measure.
        let small = PromptCalibration::observe(second, 1_150, &usage(7_900)).unwrap();
        assert_eq!(small.estimate(2_150), 9_900);
        // The provider trimmed its own context: reported tokens went down.
        let shrunk = PromptCalibration::observe(second, 2_100, &usage(3_000)).unwrap();
        assert_eq!(shrunk.estimate(3_100), 5_000);
    }

    #[test]
    fn a_compaction_between_requests_is_not_a_density_sample() {
        let first = PromptCalibration::observe(None, 100, &usage(5_400));
        let mut second = PromptCalibration::observe(first, 1_100, &usage(7_400)).unwrap();
        second.mark_compacted();
        // Summary plus retained rounds: larger estimate, unrelated tokens.
        let after = PromptCalibration::observe(Some(second), 1_600, &usage(7_500)).unwrap();
        assert_eq!(after.estimate(2_600), 9_500);
        // The next ordinary step measures again.
        let next = PromptCalibration::observe(Some(after), 2_600, &usage(8_500)).unwrap();
        assert_eq!(next.estimate(3_600), 9_500);
    }

    #[test]
    fn unusable_usage_leaves_the_calibration_unchanged() {
        assert_eq!(PromptCalibration::observe(None, 100, &usage(0)), None);
        let first = PromptCalibration::observe(None, 100, &usage(5_400));
        assert_eq!(PromptCalibration::observe(first, 900, &usage(0)), first);
        // An agent-loop provider sums the prompt of every request it ran.
        let looped = usage(900_000).with_context_tokens(Some(40_000));
        assert_eq!(PromptCalibration::observe(None, 100, &looped), None);
        assert_eq!(PromptCalibration::observe(first, 900, &looped), first);
    }

    #[test]
    fn a_stream_with_any_agent_loop_usage_sizes_nothing() {
        let mut single = RequestUsage::default();
        single.observe(&usage(5_400));
        // A trailing output-only event does not erase the prompt count.
        single.observe(&usage(0));
        assert_eq!(single.single_request(), Some(usage(5_400)));

        assert_eq!(RequestUsage::default().single_request(), None);

        // Claude Code: each inner request is reported bare, and only the
        // final summed event carries `context_tokens`.
        let mut looped = RequestUsage::default();
        looped.observe(&usage(30_000));
        looped.observe(&usage(42_000));
        looped.observe(&usage(72_000).with_context_tokens(Some(42_500)));
        assert_eq!(looped.single_request(), None);
    }

    #[test]
    fn never_estimates_below_the_plain_estimate() {
        // A provider that under-reports (or a stale anchor) cannot push the
        // estimate under what the transcript alone is estimated at.
        let calibration = PromptCalibration::observe(None, 10_000, &usage(2_000)).unwrap();
        assert_eq!(calibration.estimate(10_000), 10_000);
        assert_eq!(calibration.estimate(30_000), 30_000);
    }

    fn skip_reason(
        estimated: u32,
        threshold: u32,
        options: &CompactionOptions,
    ) -> Option<CompactionSkipReason> {
        let items = [TranscriptItem::UserMessage(UserMessage::text(
            "7".repeat(estimated as usize * 4),
        ))];
        compaction_skip_reason(
            &items,
            None,
            Some(threshold),
            options,
            ToolImages::Forwarded,
        )
    }

    #[test]
    fn the_threshold_is_checked_against_the_calibrated_estimate() {
        let plain = CompactionOptions::default();
        assert_eq!(
            skip_reason(6_000, 14_745, &plain),
            Some(CompactionSkipReason::BelowThreshold)
        );
        // The provider counted 13,100 tokens for a 5,000-token estimate and
        // twice the estimate for growth.
        let first = PromptCalibration::observe(None, 4_000, &usage(11_100));
        let calibrated = CompactionOptions {
            calibration: PromptCalibration::observe(first, 5_000, &usage(13_100)),
            ..CompactionOptions::default()
        };
        assert_eq!(
            skip_reason(5_800, 14_745, &calibrated),
            Some(CompactionSkipReason::BelowThreshold)
        );
        assert_eq!(skip_reason(5_823, 14_745, &calibrated), None);
        assert_eq!(skip_reason(6_000, 14_745, &calibrated), None);
    }

    #[test]
    fn hysteresis_is_measured_in_calibrated_tokens() {
        let first = PromptCalibration::observe(None, 4_000, &usage(11_100));
        let options = CompactionOptions {
            allow_repeat: true,
            // The last compaction left a window estimated at 3,000 tokens,
            // which calibrates to 9,100.
            hysteresis_baseline: Some(3_000),
            calibration: PromptCalibration::observe(first, 5_000, &usage(13_100)),
            ..CompactionOptions::default()
        };
        assert_eq!(COMPACTION_HYSTERESIS_TOKENS, 5_000);
        // 5,400 estimated is 13,900 calibrated: over the threshold, but less
        // than 5,000 tokens above the compacted window.
        assert_eq!(
            skip_reason(5_400, 12_000, &options),
            Some(CompactionSkipReason::Hysteresis)
        );
        // 5,500 estimated is 14,100 calibrated: 5,000 above it.
        assert_eq!(skip_reason(5_500, 12_000, &options), None);
        // Without a calibration the same baseline is compared as estimated.
        let plain = CompactionOptions {
            calibration: None,
            ..options
        };
        assert_eq!(
            skip_reason(7_999, 6_000, &plain),
            Some(CompactionSkipReason::Hysteresis)
        );
        assert_eq!(skip_reason(8_000, 6_000, &plain), None);
    }

    #[test]
    fn a_request_over_the_threshold_with_a_small_transcript_is_not_compacted() {
        // 9,500 reported tokens for a 600-token transcript: instructions and
        // tool schemas put the request over an 8,000 threshold on their own.
        let options = CompactionOptions {
            calibration: PromptCalibration::observe(None, 600, &usage(9_500)),
            ..CompactionOptions::default()
        };
        assert_eq!(
            skip_reason(700, 8_000, &options),
            Some(CompactionSkipReason::NothingToCompact)
        );
        assert_eq!(
            skip_reason(4_999, 8_000, &options),
            Some(CompactionSkipReason::NothingToCompact)
        );
        assert_eq!(skip_reason(5_000, 8_000, &options), None);
        // With room for the fixed part under the threshold, a small
        // transcript that crosses it is still compacted.
        let roomy = CompactionOptions {
            calibration: PromptCalibration::observe(None, 600, &usage(4_000)),
            ..CompactionOptions::default()
        };
        assert_eq!(skip_reason(4_700, 8_000, &roomy), None);
        // A forced compaction is not subject to the check.
        let forced = CompactionOptions {
            force: true,
            ..options
        };
        assert_eq!(skip_reason(700, 8_000, &forced), None);
    }
}
