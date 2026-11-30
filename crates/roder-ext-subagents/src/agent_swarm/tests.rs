use std::sync::{Arc, Mutex};
use std::time::Duration;

use roder_api::subagents::{
    AgentSwarmChildKind, AgentSwarmChildOutcome, AgentSwarmChildSpec, AgentSwarmConfig,
    AgentSwarmProgressSnapshot,
};

use super::{
    AgentSwarmCancel, AgentSwarmChildLauncher, AgentSwarmChildRun, AgentSwarmProgressObserver,
    run_agent_swarm, run_agent_swarm_with_observer,
};

#[derive(Default)]
struct RecordingLauncher {
    order: Mutex<Vec<usize>>,
    fail_indices: Vec<usize>,
    block_until_cancel: Option<AgentSwarmCancel>,
}

#[async_trait::async_trait]
impl AgentSwarmChildLauncher for RecordingLauncher {
    async fn launch(&self, spec: AgentSwarmChildSpec) -> AgentSwarmChildRun {
        self.order.lock().unwrap().push(spec.index);
        if let Some(cancel) = &self.block_until_cancel {
            cancel.cancelled().await;
        }
        if self.fail_indices.contains(&spec.index) {
            AgentSwarmChildRun {
                agent_id: Some(format!("agent-{}", spec.index)),
                outcome: AgentSwarmChildOutcome::Failed,
                body: format!("child {} failed", spec.index),
                usage: None,
                rate_limited: false,
            }
        } else {
            AgentSwarmChildRun {
                agent_id: Some(format!("agent-{}", spec.index)),
                outcome: AgentSwarmChildOutcome::Completed,
                body: format!("child {} done", spec.index),
                usage: None,
                rate_limited: false,
            }
        }
    }
}

fn spec(index: usize, kind: AgentSwarmChildKind) -> AgentSwarmChildSpec {
    AgentSwarmChildSpec {
        index,
        kind,
        item: Some(format!("item-{index}")),
        prompt: format!("prompt {index}"),
        resume_agent_id: None,
    }
}

fn fast_config() -> AgentSwarmConfig {
    AgentSwarmConfig {
        max_subagents: 128,
        initial_launch_limit: 5,
        launch_interval_ms: 0,
        max_concurrency: None,
        child_timeout_seconds: None,
        ..AgentSwarmConfig::default()
    }
}

#[tokio::test]
async fn returns_results_in_input_order() {
    let launcher = Arc::new(RecordingLauncher::default());
    let specs = vec![
        spec(1, AgentSwarmChildKind::Spawn),
        spec(2, AgentSwarmChildKind::Spawn),
        spec(3, AgentSwarmChildKind::Spawn),
    ];
    let result = run_agent_swarm(launcher, specs, &fast_config(), AgentSwarmCancel::new()).await;
    assert_eq!(result.completed, 3);
    let indices: Vec<usize> = result.children.iter().map(|c| c.index).collect();
    assert_eq!(indices, vec![1, 2, 3]);
}

#[derive(Default)]
struct RecordingObserver {
    snapshots: Mutex<Vec<AgentSwarmProgressSnapshot>>,
}

#[async_trait::async_trait]
impl AgentSwarmProgressObserver for RecordingObserver {
    async fn on_progress(&self, snapshot: AgentSwarmProgressSnapshot) {
        self.snapshots.lock().unwrap().push(snapshot);
    }
}

#[tokio::test]
async fn observer_receives_incremental_progress_ending_at_final_counts() {
    let launcher = Arc::new(RecordingLauncher {
        fail_indices: vec![2],
        ..RecordingLauncher::default()
    });
    let specs: Vec<_> = (1..=3)
        .map(|i| spec(i, AgentSwarmChildKind::Spawn))
        .collect();
    let observer = Arc::new(RecordingObserver::default());
    // Cap concurrency at 1 so children resolve one-at-a-time, giving a
    // deterministic monotonically-increasing resolved count.
    let config = AgentSwarmConfig {
        max_concurrency: Some(1),
        ..fast_config()
    };
    let result = run_agent_swarm_with_observer(
        launcher,
        specs,
        &config,
        AgentSwarmCancel::new(),
        Some(observer.clone() as Arc<dyn AgentSwarmProgressObserver>),
    )
    .await;

    let snapshots = observer.snapshots.lock().unwrap().clone();
    // One tick per child, each carrying the total and a growing resolved count.
    assert_eq!(snapshots.len(), 3);
    let resolved: Vec<usize> = snapshots.iter().map(|s| s.resolved()).collect();
    assert_eq!(resolved, vec![1, 2, 3]);
    assert!(snapshots.iter().all(|s| s.total == 3));
    // Final tick equals the aggregate result.
    let last = snapshots.last().unwrap();
    assert_eq!(last.completed, result.completed);
    assert_eq!(last.failed, result.failed);
    assert_eq!(last.aborted, result.aborted);
    assert_eq!((last.completed, last.failed), (2, 1));
}

#[tokio::test]
async fn reports_failures_with_agent_ids_for_resume() {
    let launcher = Arc::new(RecordingLauncher {
        fail_indices: vec![2],
        ..RecordingLauncher::default()
    });
    let specs = vec![
        spec(1, AgentSwarmChildKind::Spawn),
        spec(2, AgentSwarmChildKind::Spawn),
    ];
    let result = run_agent_swarm(launcher, specs, &fast_config(), AgentSwarmCancel::new()).await;
    assert_eq!(result.completed, 1);
    assert_eq!(result.failed, 1);
    assert!(result.needs_resume_hint());
    assert_eq!(result.children[1].agent_id.as_deref(), Some("agent-2"));
}

#[tokio::test]
async fn max_concurrency_one_serializes_launches() {
    let launcher = Arc::new(RecordingLauncher::default());
    let specs: Vec<_> = (1..=4)
        .map(|i| spec(i, AgentSwarmChildKind::Spawn))
        .collect();
    let config = AgentSwarmConfig {
        max_concurrency: Some(1),
        ..fast_config()
    };
    let result = run_agent_swarm(launcher.clone(), specs, &config, AgentSwarmCancel::new()).await;
    assert_eq!(result.completed, 4);
    // With a concurrency cap of one the children execute one at a time in
    // input order.
    assert_eq!(*launcher.order.lock().unwrap(), vec![1, 2, 3, 4]);
}

/// A launcher that proves true parallel overlap: every child must be
/// simultaneously active to clear the barrier, so the recorded peak equals
/// the expected concurrency. This is the offline evidence (roadmap 104,
/// Task 6) that the swarm scheduler runs independent children in parallel
/// rather than serially, with no flaky sleeps.
struct OverlapLauncher {
    barrier: Arc<tokio::sync::Barrier>,
}

#[async_trait::async_trait]
impl AgentSwarmChildLauncher for OverlapLauncher {
    async fn launch(&self, spec: AgentSwarmChildSpec) -> AgentSwarmChildRun {
        // Blocks until `barrier` count children are concurrently here.
        self.barrier.wait().await;
        AgentSwarmChildRun {
            agent_id: Some(format!("agent-{}", spec.index)),
            outcome: AgentSwarmChildOutcome::Completed,
            body: "done".to_string(),
            usage: None,
            rate_limited: false,
        }
    }
}

/// A launcher that rate-limits the first `rate_limit_attempts` launches of a
/// child, then completes. Records the total attempt count so a test can
/// prove the scheduler requeued rather than failing outright.
struct RateLimitLauncher {
    attempts: Mutex<usize>,
    rate_limit_attempts: usize,
}

#[async_trait::async_trait]
impl AgentSwarmChildLauncher for RateLimitLauncher {
    async fn launch(&self, spec: AgentSwarmChildSpec) -> AgentSwarmChildRun {
        let mut attempts = self.attempts.lock().unwrap();
        *attempts += 1;
        let this_attempt = *attempts;
        drop(attempts);
        if this_attempt <= self.rate_limit_attempts {
            AgentSwarmChildRun {
                agent_id: Some(format!("agent-{}", spec.index)),
                outcome: AgentSwarmChildOutcome::Failed,
                body: "provider rate limit".to_string(),
                usage: None,
                rate_limited: true,
            }
        } else {
            AgentSwarmChildRun {
                agent_id: Some(format!("agent-{}", spec.index)),
                outcome: AgentSwarmChildOutcome::Completed,
                body: "done after retry".to_string(),
                usage: None,
                rate_limited: false,
            }
        }
    }
}

#[tokio::test]
async fn rate_limited_child_is_retried_with_backoff_then_completes() {
    // Two parallel children, each rate-limited twice then succeeding. Zero
    // base backoff keeps the test instant while still exercising the retry
    // loop deterministically.
    let launcher = Arc::new(RateLimitLauncher {
        attempts: Mutex::new(0),
        rate_limit_attempts: 4, // 2 children x 2 rate limits each
    });
    let specs = vec![
        spec(1, AgentSwarmChildKind::Spawn),
        spec(2, AgentSwarmChildKind::Spawn),
    ];
    let config = AgentSwarmConfig {
        rate_limit_max_retries: 4,
        rate_limit_base_backoff_ms: 0,
        ..fast_config()
    };
    let result = run_agent_swarm(launcher.clone(), specs, &config, AgentSwarmCancel::new()).await;
    assert_eq!(result.completed, 2, "both children recover after retries");
    assert_eq!(result.failed, 0);
    // 2 children x (2 rate-limited + 1 success) = 6 launches.
    assert_eq!(*launcher.attempts.lock().unwrap(), 6);
}

#[tokio::test]
async fn rate_limited_child_fails_after_exhausting_retries() {
    // One child that always rate-limits; with max_retries = 2 it is launched
    // 3 times (initial + 2 retries) then reported failed (not aborted).
    let launcher = Arc::new(RateLimitLauncher {
        attempts: Mutex::new(0),
        rate_limit_attempts: 100,
    });
    let specs = vec![
        spec(1, AgentSwarmChildKind::Spawn),
        spec(2, AgentSwarmChildKind::Spawn),
    ];
    let config = AgentSwarmConfig {
        rate_limit_max_retries: 2,
        rate_limit_base_backoff_ms: 0,
        ..fast_config()
    };
    let result = run_agent_swarm(launcher.clone(), specs, &config, AgentSwarmCancel::new()).await;
    assert_eq!(result.failed, 2);
    assert_eq!(result.completed, 0);
    // 2 children x (1 + 2 retries) = 6 launches.
    assert_eq!(*launcher.attempts.lock().unwrap(), 6);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn independent_children_run_in_parallel() {
    // Four children, initial burst of 5, no cap: all four must be active at
    // once to pass a 4-way barrier — deterministic proof of overlap.
    let launcher = Arc::new(OverlapLauncher {
        barrier: Arc::new(tokio::sync::Barrier::new(4)),
    });
    let specs: Vec<_> = (1..=4)
        .map(|i| spec(i, AgentSwarmChildKind::Spawn))
        .collect();
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        run_agent_swarm(launcher, specs, &fast_config(), AgentSwarmCancel::new()),
    )
    .await
    .expect("parallel swarm should not deadlock");
    assert_eq!(result.completed, 4);
}

#[tokio::test]
async fn cancellation_marks_unfinished_children_aborted() {
    let cancel = AgentSwarmCancel::new();
    let launcher = Arc::new(RecordingLauncher {
        block_until_cancel: Some(cancel.clone()),
        ..RecordingLauncher::default()
    });
    let specs: Vec<_> = (1..=3)
        .map(|i| spec(i, AgentSwarmChildKind::Spawn))
        .collect();
    let config = fast_config();
    let handle = {
        let cancel = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            cancel.cancel();
        })
    };
    let result = run_agent_swarm(launcher, specs, &config, cancel).await;
    handle.await.unwrap();
    assert_eq!(result.completed, 0);
    assert_eq!(result.aborted, 3);
    assert!(
        result
            .children
            .iter()
            .all(|child| child.outcome == AgentSwarmChildOutcome::Aborted)
    );
}

/// End-to-end: with sustained provider rate limits and a real backoff, the
/// global governor paces and throttles retries (the paused clock advances
/// past the shrink interval each round), yet every child still completes in
/// input order with no deadlock.
#[tokio::test(start_paused = true)]
async fn sustained_rate_limits_throttle_without_deadlock() {
    // Global counter: the first six launches rate-limit (3 children x 2),
    // the rest succeed.
    let launcher = Arc::new(RateLimitLauncher {
        attempts: Mutex::new(0),
        rate_limit_attempts: 6,
    });
    let specs: Vec<_> = (1..=3)
        .map(|i| spec(i, AgentSwarmChildKind::Spawn))
        .collect();
    let config = AgentSwarmConfig {
        initial_launch_limit: 5,
        launch_interval_ms: 0,
        rate_limit_max_retries: 4,
        rate_limit_base_backoff_ms: 3_000,
        rate_limit_shrink_interval_ms: 2_000,
        rate_limit_recovery_interval_ms: 180_000,
        ..fast_config()
    };
    let result = tokio::time::timeout(
        Duration::from_secs(600),
        run_agent_swarm(launcher.clone(), specs, &config, AgentSwarmCancel::new()),
    )
    .await
    .expect("throttled swarm should not deadlock");
    assert_eq!(result.completed, 3);
    assert_eq!(result.failed, 0);
    // 3 children x (2 rate-limited + 1 success) = 9 launches.
    assert_eq!(*launcher.attempts.lock().unwrap(), 9);
    // Results stay in input order.
    let indices: Vec<_> = result.children.iter().map(|child| child.index).collect();
    assert_eq!(indices, vec![1, 2, 3]);
}
