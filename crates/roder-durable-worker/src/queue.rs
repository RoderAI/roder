use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use roder_api::inference::AgentInferenceRequest;
use roder_durable::postgres::{PostgresStore, ReadyQueue};
use roder_durable::{Event, Lease, Store};

use crate::Pending;

pub(crate) const LEASE: Duration = Duration::from_secs(60);
const SECONDS: u32 = LEASE.as_secs() as u32;

pub enum Queue {
    Sqlite(PathBuf),
    Postgres(PostgresStore),
}

pub struct Dispatcher<'q> {
    queue: &'q Queue,
    ready: ReadyQueue,
}

impl<'q> Dispatcher<'q> {
    pub async fn claim_when_ready(&mut self, free_slots: usize) -> Result<Vec<Pending<'q>>> {
        Ok(self
            .ready
            .claim_when_ready(SECONDS, free_slots)
            .await?
            .into_iter()
            .map(|job| Pending {
                queue: self.queue,
                job,
            })
            .collect())
    }
}

impl Queue {
    pub async fn listen(&self) -> Result<Dispatcher<'_>> {
        let Self::Postgres(db) = self else {
            anyhow::bail!("event-driven dispatch requires PostgreSQL");
        };
        Ok(Dispatcher {
            queue: self,
            ready: db.listen().await?,
        })
    }

    pub(crate) async fn start(
        &self,
        tenant: String,
        run: String,
        request: AgentInferenceRequest,
    ) -> Result<()> {
        match self {
            Self::Sqlite(path) => {
                sqlite(path.clone(), move |db| db.start_for(&tenant, &run, request)).await
            }
            Self::Postgres(db) => db.start_for(&tenant, &run, request).await,
        }
    }

    pub async fn claim(&self) -> Result<Option<Pending<'_>>> {
        Ok(self.claim_batch(1).await?.pop())
    }

    /// PostgreSQL keeps expired reservations out of ordinary dispatch.
    pub async fn claim_reconciliation(&self) -> Result<Option<Pending<'_>>> {
        let Self::Postgres(db) = self else {
            anyhow::bail!("SQLite reclaims reservations through claim()");
        };
        Ok(db
            .claim_reconciliation(SECONDS)
            .await?
            .map(|job| Pending { queue: self, job }))
    }

    /// Claim only as many jobs as the host can immediately dispatch.
    pub async fn claim_batch(&self, limit: usize) -> Result<Vec<Pending<'_>>> {
        anyhow::ensure!((1..=64).contains(&limit), "invalid batch size");
        let jobs = match self {
            Self::Sqlite(path) => {
                sqlite(path.clone(), move |db| {
                    let mut jobs = Vec::with_capacity(limit);
                    for _ in 0..limit {
                        let Some(job) = db.claim(SECONDS)? else { break };
                        jobs.push(job);
                    }
                    Ok(jobs)
                })
                .await?
            }
            Self::Postgres(db) => db.claim_batch(SECONDS, limit).await?,
        };
        Ok(jobs
            .into_iter()
            .map(|job| Pending { queue: self, job })
            .collect())
    }

    pub(crate) async fn reserve_and_renew(&self, lease: Lease) -> Result<Lease> {
        match self {
            Self::Sqlite(path) => {
                sqlite(path.clone(), move |db| {
                    db.renew(&lease, SECONDS)?;
                    db.reserve(&lease)?;
                    Ok(lease)
                })
                .await
            }
            Self::Postgres(db) => {
                db.reserve_and_renew(&lease, SECONDS).await?;
                Ok(lease)
            }
        }
    }

    pub(crate) async fn renew(&self, lease: Lease) -> Result<Lease> {
        match self {
            Self::Sqlite(path) => {
                sqlite(path.clone(), move |db| {
                    db.renew(&lease, SECONDS)?;
                    Ok(lease)
                })
                .await
            }
            Self::Postgres(db) => {
                db.renew(&lease, SECONDS).await?;
                Ok(lease)
            }
        }
    }

    pub(crate) async fn complete(&self, lease: Lease, event: Event) -> Result<()> {
        match self {
            Self::Sqlite(path) => sqlite(path.clone(), move |db| db.complete(&lease, event)).await,
            Self::Postgres(db) => db.complete(&lease, event).await,
        }
    }
}

async fn sqlite<T: Send + 'static>(
    path: PathBuf,
    f: impl FnOnce(&mut Store) -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(move || f(&mut Store::open(path)?)).await?
}
