//! Optional worker diagnostics. Only the committed ledger is billable.
use std::cell::Cell;
use std::future::poll_fn;
use std::time::{Duration, Instant};

use crate::cpu_ns;

tokio::task_local! {
    static TRANSITION_NS: Cell<u64>;
}

pub(crate) fn record_transition(ns: u64) {
    let _ = TRANSITION_NS.try_with(|sum| sum.set(sum.get().saturating_add(ns)));
}

#[derive(Debug, Clone, Copy)]
pub struct Profile {
    /// Successful advances, including attempts subsequently rolled back.
    pub transition_cpu: Duration,
    /// Remaining on-thread CPU within the profiled future.
    pub platform_cpu: Duration,
    /// Wall time between returning Pending and the next poll, including scheduling.
    pub suspended: Duration,
    pub wall: Duration,
}

/// Sample each poll separately so a Tokio task can migrate between threads.
/// Excludes spawned tasks, blocking pools and external services. A clock failure
/// must never turn a completed effect into a retry.
pub async fn measure<F: Future>(future: F) -> (F::Output, Option<Profile>) {
    TRANSITION_NS
        .scope(Cell::new(0), async move {
            tokio::pin!(future);
            let start = Instant::now();
            let mut pending = None;
            let mut suspended = Duration::ZERO;
            let mut total = Some(0_u64);
            let output = poll_fn(|cx| {
                if let Some(at) = pending.take() {
                    suspended += Instant::now().duration_since(at);
                }
                let before = cpu_ns().ok();
                let result = future.as_mut().poll(cx);
                let after = cpu_ns().ok();
                total = total.and_then(|sum| sum.checked_add(after?.checked_sub(before?)?));
                if result.is_pending() {
                    pending = Some(Instant::now());
                }
                result
            })
            .await;
            let ns = TRANSITION_NS.with(Cell::get);
            let profile = total.and_then(|total| {
                Some(Profile {
                    transition_cpu: Duration::from_nanos(ns),
                    platform_cpu: Duration::from_nanos(total.checked_sub(ns)?),
                    suspended,
                    wall: start.elapsed(),
                })
            });
            (output, profile)
        })
        .await
}
