use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use roder_api::inference::AgentInferenceRequest;
use roder_durable::postgres::PostgresStore;
use roder_durable::{Event, Lease, Store};

use crate::Pending;

pub(crate) const LEASE: Duration = Duration::from_secs(60);
const SECONDS: u32 = LEASE.as_secs() as u32;

pub enum Queue {
    Sqlite(PathBuf),
    Postgres(PostgresStore),
}

impl Queue {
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
        let job = match self {
            Self::Sqlite(path) => sqlite(path.clone(), |db| db.claim(SECONDS)).await?,
            Self::Postgres(db) => db.claim(SECONDS).await?,
        };
        Ok(job.map(|job| Pending { queue: self, job }))
    }

    pub(crate) async fn reserve(&self, lease: Lease) -> Result<Lease> {
        match self {
            Self::Sqlite(path) => {
                sqlite(path.clone(), move |db| {
                    db.reserve(&lease)?;
                    Ok(lease)
                })
                .await
            }
            Self::Postgres(db) => {
                db.reserve(&lease).await?;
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
