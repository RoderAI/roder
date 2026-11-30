//! Agent-swarm fanout (roadmap phase 104).
//!
//! This module adds the model-facing `agent_swarm` tool plus a bounded,
//! cancellation-aware scheduler that dispatches many homogeneous children
//! through the canonical [`SubagentDispatcher`] surface. It is a composition
//! layer: it never opens a second child-agent runtime, it only paces and
//! orders dispatch and renders an ordered, machine-readable result.

mod governor;
#[cfg(test)]
mod tests;
mod tool;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use roder_api::inference::TokenUsage;
use roder_api::subagents::{
    AgentSwarmChildOutcome, AgentSwarmChildResult, AgentSwarmChildSpec, AgentSwarmChildState,
    AgentSwarmConfig, AgentSwarmProgressSnapshot, AgentSwarmResult,
};
use tokio::sync::{Notify, Semaphore};
use tokio::task::JoinSet;
use tokio::time::Instant;

use governor::RateLimitGovernor;

/// Canonical model-facing swarm tool name (shared with `roder-api` and the
/// core turn loop's exclusivity enforcement).
pub use roder_api::subagents::AGENT_SWARM_TOOL_NAME as AGENT_SWARM_TOOL;
pub use tool::{AgentSwarmTool, DispatcherChildLauncher};

/// Raw outcome of launching one child, before it is placed into ordered slots.
#[derive(Debug, Clone)]
pub struct AgentSwarmChildRun {
    pub agent_id: Option<String>,
    pub outcome: AgentSwarmChildOutcome,
    pub body: String,
    pub usage: Option<TokenUsage>,
    /// True when the child failed due to a provider rate limit. The scheduler
    /// uses this to requeue the child with backoff instead of failing it
    /// outright.
    pub rate_limited: bool,
}

/// Launches a single swarm child. Implementations must be infallible: dispatch
/// failures are reported as a `Failed` outcome, not as an `Err`, so the
/// scheduler can always return ordered results.
#[async_trait::async_trait]
pub trait AgentSwarmChildLauncher: Send + Sync {
    async fn launch(&self, spec: AgentSwarmChildSpec) -> AgentSwarmChildRun;
}

/// Observes a running swarm: `on_progress` is called once per child as it
/// resolves, with the running tally, so a client can render a live
/// `N/total done` tick. The final snapshot equals the aggregate result counts.
#[async_trait::async_trait]
pub trait AgentSwarmProgressObserver: Send + Sync {
    async fn on_progress(&self, snapshot: AgentSwarmProgressSnapshot);
}

/// Cooperative cancellation handle for a running swarm. The tool path never
/// cancels (children are bounded by their own dispatch timeouts), but the
/// scheduler honors it so a future turn-interrupt wiring can stop fanout
/// cleanly without leaving children dangling.
#[derive(Clone)]
pub struct AgentSwarmCancel {
    flag: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

impl Default for AgentSwarmCancel {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentSwarmCancel {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
            notify: Arc::new(Notify::new()),
        }
    }

    pub fn cancel(&self) {
        self.flag.store(true, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }

    pub(super) async fn cancelled(&self) {
        if self.is_cancelled() {
            return;
        }
        let notified = self.notify.notified();
        if self.is_cancelled() {
            return;
        }
        notified.await;
    }
}

enum ChildRunOrAbort {
    Run(AgentSwarmChildRun),
    Started,
    NotStarted,
}

/// Run a swarm: dispatch `specs` through `launcher` with a bounded normal-phase
/// ramp (initial burst, then one launch per interval), an optional concurrency
/// cap, ordered results, and cooperative cancellation.
pub async fn run_agent_swarm(
    launcher: Arc<dyn AgentSwarmChildLauncher>,
    specs: Vec<AgentSwarmChildSpec>,
    config: &AgentSwarmConfig,
    cancel: AgentSwarmCancel,
) -> AgentSwarmResult {
    run_agent_swarm_with_observer(launcher, specs, config, cancel, None).await
}

/// Like [`run_agent_swarm`], but reports a live progress snapshot to `observer`
/// each time a child resolves.
pub async fn run_agent_swarm_with_observer(
    launcher: Arc<dyn AgentSwarmChildLauncher>,
    specs: Vec<AgentSwarmChildSpec>,
    config: &AgentSwarmConfig,
    cancel: AgentSwarmCancel,
    observer: Option<Arc<dyn AgentSwarmProgressObserver>>,
) -> AgentSwarmResult {
    let total = specs.len();
    if total == 0 {
        return AgentSwarmResult::from_children(Vec::new());
    }

    let config = config.clone().clamped();
    let cap = config.max_concurrency.unwrap_or(total).max(1);
    let concurrency = Arc::new(Semaphore::new(cap));

    // Global rate-limit throttle shared by every child. A no-op until the first
    // provider rate limit, after which it shrinks how many children may attempt
    // at once and recovers capacity after a quiet window.
    let governor = RateLimitGovernor::new(&config);

    // Launch credits gate how many children may *start* (the ramp). The initial
    // burst is available immediately; a pacer drips one more per interval.
    let initial = config.initial_launch_limit.min(total).max(1);
    let launch_gate = Arc::new(Semaphore::new(initial));
    let extra_needed = total.saturating_sub(initial);
    let interval = Duration::from_millis(config.launch_interval_ms);

    let pacer = if extra_needed > 0 {
        let gate = launch_gate.clone();
        Some(tokio::spawn(async move {
            for _ in 0..extra_needed {
                if interval.is_zero() {
                    tokio::task::yield_now().await;
                } else {
                    tokio::time::sleep(interval).await;
                }
                gate.add_permits(1);
            }
        }))
    } else {
        None
    };

    // On cancel, release every remaining launch credit at once so queued
    // children unblock immediately instead of waiting on the pacer.
    let watcher = {
        let gate = launch_gate.clone();
        let cancel = cancel.clone();
        tokio::spawn(async move {
            cancel.cancelled().await;
            gate.add_permits(total);
        })
    };

    let max_retries = config.rate_limit_max_retries;
    let base_backoff_ms = config.rate_limit_base_backoff_ms;
    let mut set: JoinSet<(usize, ChildRunOrAbort)> = JoinSet::new();
    for (pos, spec) in specs.iter().cloned().enumerate() {
        let launcher = launcher.clone();
        let launch_gate = launch_gate.clone();
        let concurrency = concurrency.clone();
        let governor = governor.clone();
        let cancel = cancel.clone();
        set.spawn(async move {
            // Consume exactly one launch credit (permanently) to pace starts.
            match launch_gate.acquire().await {
                Ok(permit) => permit.forget(),
                Err(_) => return (pos, ChildRunOrAbort::NotStarted),
            }
            if cancel.is_cancelled() {
                return (pos, ChildRunOrAbort::NotStarted);
            }
            let _conc = match concurrency.acquire().await {
                Ok(permit) => permit,
                Err(_) => return (pos, ChildRunOrAbort::NotStarted),
            };
            if cancel.is_cancelled() {
                return (pos, ChildRunOrAbort::NotStarted);
            }
            // Launch the child, retrying when the provider rate-limits it. Every
            // attempt first acquires a governor slot: a no-op in the normal
            // phase, but once the provider throttles us it gates launches behind
            // the shrinking global capacity, global pacing, and this child's own
            // exponential eligibility (3s, 6s, 12s, ...). The concurrency permit
            // is held across the whole loop so a rate-limited swarm naturally
            // backs off instead of hammering the provider. `biased` cancellation
            // wins ties so an in-flight or waiting child is reported aborted.
            let mut attempt = 0usize;
            let mut child_ready_at = Instant::now();
            let mut has_started = false;
            loop {
                let slot = match governor.acquire(child_ready_at, &cancel).await {
                    Some(slot) => slot,
                    None => {
                        return (
                            pos,
                            if has_started {
                                ChildRunOrAbort::Started
                            } else {
                                ChildRunOrAbort::NotStarted
                            },
                        );
                    }
                };
                has_started = true;
                let run = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return (pos, ChildRunOrAbort::Started),
                    run = launcher.launch(spec.clone()) => run,
                };
                if !run.rate_limited || attempt >= max_retries {
                    return (pos, ChildRunOrAbort::Run(run));
                }
                // Tell the global governor about the rate limit (shrink capacity)
                // before releasing the slot, then schedule this child's own
                // exponential eligibility: 3s, 6s, 12s, ... capped shift.
                governor.on_rate_limit();
                drop(slot);
                attempt += 1;
                let backoff = Duration::from_millis(
                    base_backoff_ms.saturating_mul(1u64 << (attempt - 1).min(20)),
                );
                child_ready_at = Instant::now() + backoff;
            }
        });
    }

    let mut slots: Vec<Option<AgentSwarmChildResult>> = (0..total).map(|_| None).collect();
    let mut snapshot = AgentSwarmProgressSnapshot {
        total,
        ..AgentSwarmProgressSnapshot::default()
    };
    while let Some(joined) = set.join_next().await {
        if let Ok((pos, outcome)) = joined {
            let spec = &specs[pos];
            let child = match outcome {
                ChildRunOrAbort::Run(run) => child_result_from_run(spec, run),
                ChildRunOrAbort::Started => aborted_child(spec, AgentSwarmChildState::Started),
                ChildRunOrAbort::NotStarted => {
                    aborted_child(spec, AgentSwarmChildState::NotStarted)
                }
            };
            match child.outcome {
                AgentSwarmChildOutcome::Completed => snapshot.completed += 1,
                AgentSwarmChildOutcome::Failed => snapshot.failed += 1,
                AgentSwarmChildOutcome::Aborted => snapshot.aborted += 1,
            }
            slots[pos] = Some(child);
            if let Some(observer) = &observer {
                observer.on_progress(snapshot).await;
            }
        }
    }

    if let Some(pacer) = pacer {
        pacer.abort();
    }
    watcher.abort();

    let children = slots
        .into_iter()
        .map(|slot| slot.expect("every swarm child slot is filled"))
        .collect();
    AgentSwarmResult::from_children(children)
}

fn child_result_from_run(
    spec: &AgentSwarmChildSpec,
    run: AgentSwarmChildRun,
) -> AgentSwarmChildResult {
    AgentSwarmChildResult {
        index: spec.index,
        kind: spec.kind,
        item: spec.item.clone(),
        agent_id: run.agent_id,
        outcome: run.outcome,
        state: None,
        body: run.body,
        usage: run.usage,
    }
}

fn aborted_child(spec: &AgentSwarmChildSpec, state: AgentSwarmChildState) -> AgentSwarmChildResult {
    AgentSwarmChildResult {
        index: spec.index,
        kind: spec.kind,
        item: spec.item.clone(),
        agent_id: None,
        outcome: AgentSwarmChildOutcome::Aborted,
        state: Some(state),
        body: "aborted before completion".to_string(),
        usage: None,
    }
}
