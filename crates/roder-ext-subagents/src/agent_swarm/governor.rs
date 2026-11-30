use std::sync::Arc;
use std::time::Duration;

use roder_api::subagents::AgentSwarmConfig;
use tokio::sync::Notify;
use tokio::time::Instant;

use super::AgentSwarmCancel;

/// Shared, global coordinator for the swarm's provider rate-limit phase.
///
/// The per-child exponential backoff alone lets every child keep hammering the
/// provider independently. This governor adds the *global* throttle Kimi Code
/// uses: while the provider keeps returning rate-limit errors it shrinks how
/// many children may attempt at once (down to one), pacing launches so the
/// whole swarm backs off together instead of each child retrying in parallel.
/// After a quiet window with no rate limit it recovers one unit of capacity so
/// the swarm speeds back up.
///
/// It is a no-op until the first rate limit is observed, so the normal-phase
/// ramp, overlap, ordering, and `max_concurrency` cap are unchanged. Times use
/// [`tokio::time::Instant`] so fake-clock tests can drive shrink/recovery
/// deterministically.
pub(super) struct RateLimitGovernor {
    state: std::sync::Mutex<GovernorState>,
    notify: Notify,
    /// Minimum spacing between successive global capacity shrinks.
    shrink_interval: Duration,
    /// Quiet window with no rate limit before one capacity unit recovers.
    recovery_interval: Duration,
    /// Base spacing between launches once in the rate-limit phase.
    global_pace: Duration,
}

struct GovernorState {
    /// True once the first provider rate limit has been seen.
    mode: bool,
    /// Children allowed to attempt at once during the rate-limit phase.
    capacity: usize,
    /// Children currently holding a launch slot (tracked in every phase so the
    /// first rate limit can size capacity from the real concurrent load).
    active: usize,
    last_rate_limit_at: Option<Instant>,
    last_shrink_at: Option<Instant>,
    last_recovery_at: Option<Instant>,
    /// Earliest instant the next rate-limit-phase launch may begin.
    next_launch_at: Option<Instant>,
}

/// RAII guard for one governor launch slot; decrements `active` on drop and
/// wakes any waiters so a freed slot is taken promptly.
pub(super) struct GovernorSlot {
    governor: Arc<RateLimitGovernor>,
}

impl Drop for GovernorSlot {
    fn drop(&mut self) {
        {
            let mut state = self.governor.state.lock().unwrap();
            state.active = state.active.saturating_sub(1);
        }
        self.governor.notify.notify_waiters();
    }
}

impl RateLimitGovernor {
    pub(super) fn new(config: &AgentSwarmConfig) -> Arc<Self> {
        Arc::new(Self {
            state: std::sync::Mutex::new(GovernorState {
                mode: false,
                capacity: 1,
                active: 0,
                last_rate_limit_at: None,
                last_shrink_at: None,
                last_recovery_at: None,
                next_launch_at: None,
            }),
            notify: Notify::new(),
            shrink_interval: Duration::from_millis(config.rate_limit_shrink_interval_ms),
            recovery_interval: Duration::from_millis(config.rate_limit_recovery_interval_ms),
            global_pace: Duration::from_millis(config.rate_limit_base_backoff_ms),
        })
    }

    /// Acquire a launch slot. In the normal phase this grants immediately; in
    /// the rate-limit phase it blocks until global capacity, global pacing, and
    /// this child's own `child_ready_at` eligibility all allow a launch.
    /// Returns `None` only if the swarm was cancelled while waiting.
    pub(super) async fn acquire(
        self: &Arc<Self>,
        child_ready_at: Instant,
        cancel: &AgentSwarmCancel,
    ) -> Option<GovernorSlot> {
        loop {
            if cancel.is_cancelled() {
                return None;
            }
            // A notification permit must be registered before we drop the lock
            // so a state change between the check and the wait is not missed.
            let notified = self.notify.notified();
            let wake_at = {
                let mut state = self.state.lock().unwrap();
                let now = Instant::now();
                if !state.mode {
                    state.active += 1;
                    return Some(GovernorSlot {
                        governor: self.clone(),
                    });
                }
                self.maybe_recover(&mut state, now);
                let eligible_at = match state.next_launch_at {
                    Some(next) => next.max(child_ready_at),
                    None => child_ready_at,
                };
                if state.active < state.capacity && now >= eligible_at {
                    state.active += 1;
                    state.next_launch_at = Some(now + self.global_pace);
                    return Some(GovernorSlot {
                        governor: self.clone(),
                    });
                }
                let recovery_at = self.next_recovery_at(&state);
                if state.active >= state.capacity {
                    recovery_at
                } else {
                    match recovery_at {
                        Some(recovery) => Some(eligible_at.min(recovery)),
                        None => Some(eligible_at),
                    }
                }
            };
            match wake_at {
                Some(at) => {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return None,
                        _ = notified => {}
                        _ = tokio::time::sleep_until(at) => {}
                    }
                }
                None => {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return None,
                        _ = notified => {}
                    }
                }
            }
        }
    }

    /// Record a provider rate limit: enter the rate-limit phase (sizing capacity
    /// from the concurrent load that triggered it), or shrink capacity by one
    /// (rate-limited to one shrink per `shrink_interval`). The caller still
    /// holds its slot, so `active` includes the rate-limited child.
    pub(super) fn on_rate_limit(&self) {
        let now = Instant::now();
        {
            let mut state = self.state.lock().unwrap();
            if !state.mode {
                state.mode = true;
                // Size from the children concurrently active when the provider
                // first throttled us, then force the first shrink (min one).
                state.capacity = state.active.max(1).saturating_sub(1).max(1);
                state.last_shrink_at = Some(now);
                state.next_launch_at = Some(now + self.global_pace);
            } else {
                let may_shrink = state
                    .last_shrink_at
                    .map(|prev| now.duration_since(prev) >= self.shrink_interval)
                    .unwrap_or(true);
                if may_shrink {
                    state.capacity = state.capacity.saturating_sub(1).max(1);
                    state.last_shrink_at = Some(now);
                }
                let paced = now + self.global_pace;
                state.next_launch_at = Some(state.next_launch_at.map_or(paced, |n| n.max(paced)));
            }
            state.last_rate_limit_at = Some(now);
        }
        self.notify.notify_waiters();
    }

    /// Grow capacity by one when the quiet window has fully elapsed, allowing an
    /// immediate launch. Happens at most once per window; a new rate limit
    /// restarts the window via `last_rate_limit_at`.
    fn maybe_recover(&self, state: &mut GovernorState, now: Instant) {
        if let Some(at) = self.next_recovery_at(state)
            && now >= at
        {
            state.capacity += 1;
            state.last_recovery_at = Some(now);
            if let Some(next) = state.next_launch_at {
                state.next_launch_at = Some(next.min(now));
            }
        }
    }

    fn next_recovery_at(&self, state: &GovernorState) -> Option<Instant> {
        let last_rate_limit = state.last_rate_limit_at?;
        let base = state
            .last_recovery_at
            .map_or(last_rate_limit, |recovery| recovery.max(last_rate_limit));
        Some(base + self.recovery_interval)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn governor_config(shrink_ms: u64, recovery_ms: u64) -> AgentSwarmConfig {
        AgentSwarmConfig {
            max_subagents: 128,
            initial_launch_limit: 5,
            launch_interval_ms: 0,
            max_concurrency: None,
            child_timeout_seconds: None,
            rate_limit_base_backoff_ms: 0,
            rate_limit_shrink_interval_ms: shrink_ms,
            rate_limit_recovery_interval_ms: recovery_ms,
            ..AgentSwarmConfig::default()
        }
    }

    fn capacity(governor: &RateLimitGovernor) -> usize {
        governor.state.lock().unwrap().capacity
    }

    /// The first provider rate limit sizes global capacity from the concurrent
    /// load that triggered it and force-shrinks once; later rate limits shrink
    /// by one but no more often than `shrink_interval`, down to a floor of one.
    #[tokio::test(start_paused = true)]
    async fn governor_shrinks_global_capacity_under_sustained_rate_limits() {
        let governor = RateLimitGovernor::new(&governor_config(2_000, 180_000));
        let cancel = AgentSwarmCancel::new();
        let now = Instant::now();

        // Three children concurrently active in the normal phase (mode off).
        let s1 = governor.acquire(now, &cancel).await.expect("slot 1");
        let s2 = governor.acquire(now, &cancel).await.expect("slot 2");
        let s3 = governor.acquire(now, &cancel).await.expect("slot 3");
        assert!(!governor.state.lock().unwrap().mode);

        // First rate limit: capacity sized from active(3), force-shrunk to 2.
        governor.on_rate_limit();
        assert!(governor.state.lock().unwrap().mode);
        assert_eq!(capacity(&governor), 2);
        drop((s1, s2, s3));

        // A second rate limit within the shrink interval does not shrink again.
        governor.on_rate_limit();
        assert_eq!(capacity(&governor), 2);

        // Once the shrink interval elapses, the next rate limit shrinks to 1.
        tokio::time::advance(Duration::from_millis(2_100)).await;
        governor.on_rate_limit();
        assert_eq!(capacity(&governor), 1);

        // Capacity never shrinks below one no matter how many rate limits hit.
        tokio::time::advance(Duration::from_millis(2_100)).await;
        governor.on_rate_limit();
        assert_eq!(capacity(&governor), 1);
    }

    /// After a quiet window with no rate limit, the governor recovers one unit
    /// of global capacity (at most once per window), letting the swarm speed
    /// back up.
    #[tokio::test(start_paused = true)]
    async fn governor_recovers_one_capacity_after_quiet_window() {
        let governor = RateLimitGovernor::new(&governor_config(2_000, 180_000));
        let cancel = AgentSwarmCancel::new();
        let start = Instant::now();

        let slot = governor
            .acquire(start, &cancel)
            .await
            .expect("initial slot");
        governor.on_rate_limit();
        drop(slot);
        assert_eq!(capacity(&governor), 1);

        // Less than the full quiet window: no recovery yet.
        tokio::time::advance(Duration::from_millis(179_000)).await;
        {
            let mut state = governor.state.lock().unwrap();
            governor.maybe_recover(&mut state, Instant::now());
        }
        assert_eq!(capacity(&governor), 1);

        // Crossing the quiet window recovers exactly one unit of capacity.
        tokio::time::advance(Duration::from_millis(1_100)).await;
        let slot = governor
            .acquire(start, &cancel)
            .await
            .expect("post-recovery slot");
        assert_eq!(capacity(&governor), 2);
        drop(slot);

        // Recovery happens at most once per window: immediately re-checking does
        // not grow capacity again until another full quiet window elapses.
        {
            let mut state = governor.state.lock().unwrap();
            governor.maybe_recover(&mut state, Instant::now());
        }
        assert_eq!(capacity(&governor), 2);
    }
}
