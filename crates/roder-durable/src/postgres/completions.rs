//! Coalesce already prepared completions without deferring billing or external effects.
use anyhow::{Context, Result, anyhow};
use tokio::sync::{mpsc, oneshot};

use super::{Lease, Metered, PostgresStore};

const BATCH: usize = 64;

#[derive(Clone)]
pub(super) struct Queue(mpsc::Sender<Completion>);

struct Completion {
    lease: Lease,
    delta: Metered,
    reply: oneshot::Sender<Result<()>>,
}

#[derive(Debug)]
pub(super) struct StaleBatch;

impl std::fmt::Display for StaleBatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("stale or duplicate batch lease")
    }
}
impl std::error::Error for StaleBatch {}

impl PostgresStore {
    /// Enable a bounded process-local writer shared by clones. Requires a Tokio
    /// runtime. `complete` still waits for commit; `complete_batch` stays atomic.
    pub fn with_completion_queue(mut self) -> Self {
        if self.completions.is_none() {
            let (tx, rx) = mpsc::channel(BATCH * 2);
            // Clone before installing the sender so the writer can shut down.
            tokio::spawn(self.clone().drain_completions(rx));
            self.completions = Some(Queue(tx));
        }
        self
    }

    async fn drain_completions(self, mut rx: mpsc::Receiver<Completion>) {
        let mut batch = Vec::with_capacity(BATCH);
        // Take only what's already ready. A quiet tenant never waits for a timer.
        while rx.recv_many(&mut batch, BATCH).await != 0 {
            if batch.len() > 1 {
                match self
                    .commit_batch(batch.iter().map(|item| (&item.lease, &item.delta)))
                    .await
                {
                    Ok(()) => {
                        for item in batch.drain(..) {
                            let _ = item.reply.send(Ok(()));
                        }
                        continue;
                    }
                    // A failed lease check rolls back the entire transaction.
                    // Retry prepared bytes individually, never the remote action.
                    Err(error) if error.is::<StaleBatch>() => {}
                    Err(error) => {
                        for item in batch.drain(..) {
                            let _ = item.reply.send(Err(anyhow!(
                                "completion batch failed; reconcile: {error:#}"
                            )));
                        }
                        continue;
                    }
                }
            }
            for item in batch.drain(..) {
                let result = self.commit_one(&item.lease, &item.delta).await;
                let _ = item.reply.send(result);
            }
        }
    }
}

impl Queue {
    pub(super) async fn submit(&self, lease: &Lease, delta: Metered) -> Result<()> {
        let (reply, result) = oneshot::channel();
        let lease = Lease {
            run: lease.run.clone(),
            revision: lease.revision,
            token: lease.token.clone(),
            checkpoint: None,
        };
        self.0
            .send(Completion {
                lease,
                delta,
                reply,
            })
            .await
            .map_err(|_| anyhow!("completion writer unavailable; reconcile"))?;
        result
            .await
            .context("completion not acknowledged; reconcile")?
    }
}
