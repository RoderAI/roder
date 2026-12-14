use anyhow::{Result, ensure};
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgRow;

use super::PostgresStore;
use crate::{Job, payload};

#[derive(Debug)]
pub(super) struct BudgetExceeded;

impl std::fmt::Display for BudgetExceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("context budget exceeded")
    }
}
impl std::error::Error for BudgetExceeded {}

impl PostgresStore {
    pub(super) async fn decode_or_isolate(&self, row: PgRow) -> Result<Job> {
        let error = match self.decode_job(&row).await {
            Ok(job) => return Ok(job),
            Err(error) => error,
        };
        // Back off until expiry on service failures. Only isolate bad data.
        if !error.is::<payload::Unavailable>() && !error.is::<sqlx_core::error::Error>() {
            let reason = if error.is::<BudgetExceeded>() {
                "context budget exceeded"
            } else {
                "invalid durable payload"
            };
            query(
                "UPDATE roder_durable_runs SET quarantine=$3,ready_at=NULL,token=NULL
                   WHERE id=$1 AND token=$2 AND ready_at>clock_timestamp()",
            )
            .bind(row.try_get::<&str, _>("id")?)
            .bind(row.try_get::<&str, _>("token")?)
            .bind(reason)
            .execute(&self.pool)
            .await?;
        }
        Err(error)
    }

    /// Operator-only. Does not need to decode the damaged checkpoint.
    pub async fn quarantine_reason(&self, run: &str) -> Result<Option<String>> {
        Ok(
            query("SELECT quarantine FROM roder_durable_runs WHERE id=$1")
                .bind(run)
                .fetch_one(&self.pool)
                .await?
                .try_get("quarantine")?,
        )
    }

    /// Requeue after repair, retaining any prior external reservation.
    pub async fn release_quarantine(&self, run: &str, revision: i64) -> Result<()> {
        let update = query(
            "UPDATE roder_durable_runs SET quarantine=NULL,ready_at=clock_timestamp()
                            WHERE id=$1 AND revision=$2 AND quarantine IS NOT NULL",
        )
        .bind(run)
        .bind(revision)
        .execute(&self.pool)
        .await?;
        ensure!(
            update.rows_affected() == 1,
            "not quarantined at this revision"
        );
        Ok(())
    }
}
