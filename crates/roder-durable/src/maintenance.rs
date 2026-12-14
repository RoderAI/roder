//! Off-path archival and garbage collection for a dedicated database/bucket pair.
use std::time::Duration;

use anyhow::{Result, ensure};
use sqlx_core::{query::query, row::Row};
use tokio::time::MissedTickBehavior;

use crate::{archive::ArchiveCodec, payload::PayloadStorage, postgres::PostgresStore};

#[derive(Clone, Copy, Debug)]
pub struct RetentionPolicy {
    pub min_bytes: u64,
    pub large_bytes: u64,
    pub archive_after: Duration,
    pub large_after: Duration,
    pub codec: ArchiveCodec,
    pub orphan_grace: Duration,
    pub delete_orphans: bool,
    pub batch_size: usize,
    pub interval: Duration,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        const DAY: Duration = Duration::from_secs(86400);
        Self {
            min_bytes: 128 * 1024,
            large_bytes: 512 * 1024,
            archive_after: DAY * 90,
            large_after: DAY,
            codec: ArchiveCodec::Zstd1,
            orphan_grace: DAY * 30,
            delete_orphans: false,
            batch_size: 16,
            interval: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub examined: usize,
    pub archived: usize,
    pub orphan_candidates: usize,
    pub deleted: usize,
    pub errors: Vec<anyhow::Error>,
}

pub struct Maintenance {
    db: PostgresStore,
    storage: PayloadStorage,
    policy: RetentionPolicy,
}

impl Maintenance {
    pub fn new(
        db: PostgresStore,
        storage: PayloadStorage,
        policy: RetentionPolicy,
    ) -> Result<Self> {
        ensure!(
            matches!(storage, PayloadStorage::Objects(_)),
            "object storage required"
        );
        ensure!(
            policy.large_bytes >= policy.min_bytes,
            "invalid size thresholds"
        );
        ensure!(
            policy.large_after <= policy.archive_after,
            "invalid age thresholds"
        );
        ensure!(
            policy.orphan_grace >= Duration::from_secs(3600),
            "orphan grace below one hour"
        );
        ensure!((1..=64).contains(&policy.batch_size), "invalid batch size");
        ensure!(
            policy.interval >= Duration::from_secs(1),
            "invalid interval"
        );
        Ok(Self {
            db,
            storage,
            policy,
        })
    }

    /// First pass is immediate. A slow pass never overlaps the next one.
    pub async fn run(&self, mut report: impl FnMut(Result<Report>)) {
        let mut timer = tokio::time::interval(self.policy.interval);
        timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            timer.tick().await;
            report(self.tick().await);
        }
    }

    pub async fn tick(&self) -> Result<Report> {
        let mut report = Report::default();
        for _ in 0..self.policy.batch_size {
            // Claim one at a time; a crash or failed upload becomes retryable
            // after ten minutes. Never hold row locks across compression or PUT.
            let ticket = uuid::Uuid::new_v4().to_string();
            let row = query(
                "WITH candidate AS (
                   SELECT id FROM roder_durable_runs
                   WHERE closed_at <= statement_timestamp() - $1 * interval '1 second'
                     AND ready_at IS NULL AND token IS NULL AND quarantine IS NULL
                     AND archive_ref IS NULL
                     AND coalesce(archive_after,closed_at) <= statement_timestamp()
                     AND get_byte(NULLIF(state,''::bytea),0) NOT IN (32,33)
                   ORDER BY coalesce(archive_after,closed_at),id LIMIT 1 FOR UPDATE SKIP LOCKED
                 )
                 UPDATE roder_durable_runs r SET archive_ticket=$2,
                     archive_after=clock_timestamp()+interval '10 minutes'
                 FROM candidate c WHERE r.id=c.id
                 RETURNING r.id,r.tenant,
                   (r.closed_at <= statement_timestamp() - $3 * interval '1 second') AS old,
                   octet_length(r.request) + coalesce((SELECT sum(octet_length(items))
                     FROM roder_durable_transitions WHERE run=r.id),0) AS bytes",
            )
            .bind(self.policy.large_after.as_secs_f64())
            .bind(&ticket)
            .bind(self.policy.archive_after.as_secs_f64())
            .fetch_optional(&self.db.pool)
            .await?;
            let Some(row) = row else { break };
            report.examined += 1;
            let id: &str = row.try_get("id")?;
            let size = u64::try_from(row.try_get::<i64, _>("bytes")?)?;
            if size < self.policy.min_bytes
                || (size < self.policy.large_bytes && !row.try_get::<bool, _>("old")?)
            {
                // Revisit small windows daily so a policy change can pick them up.
                query(
                    "UPDATE roder_durable_runs SET archive_ticket=NULL,
                       archive_after=CASE WHEN $3 THEN clock_timestamp()+interval '1 day'
                       ELSE closed_at+$4*interval '1 second' END
                       WHERE id=$1 AND archive_ticket=$2",
                )
                .bind(id)
                .bind(&ticket)
                .bind(size < self.policy.min_bytes)
                .bind(self.policy.archive_after.as_secs_f64())
                .execute(&self.db.pool)
                .await?;
                continue;
            }
            match self
                .db
                .publish_archive(
                    row.try_get("tenant")?,
                    id,
                    &self.storage,
                    self.policy.codec,
                    Some(&ticket),
                )
                .await
            {
                Ok(true) => report.archived += 1,
                Ok(false) => (),
                Err(error) => report.errors.push(error.context(format!("archive {id}"))),
            }
        }
        self.collect(&mut report).await?;
        Ok(report)
    }

    async fn collect(&self, report: &mut Report) -> Result<()> {
        let PayloadStorage::Objects(objects) = &self.storage else {
            unreachable!()
        };
        let rows = query(
            "WITH candidates AS (
                SELECT ref FROM roder_durable_objects
                WHERE unlinked_at <= statement_timestamp()-$1*interval '1 second'
                  AND (deleting_at IS NULL OR deleting_at < statement_timestamp()-interval '10 minutes')
                ORDER BY unlinked_at,ref LIMIT $2 FOR UPDATE SKIP LOCKED
             ), claimed AS (
                UPDATE roder_durable_objects o SET deleting_at=clock_timestamp()
                FROM candidates c WHERE o.ref=c.ref AND $3 AND o.unlinked_at IS NOT NULL
                RETURNING o.ref
             )
             SELECT ref FROM claimed UNION ALL SELECT ref FROM candidates WHERE NOT $3"
        ).bind(self.policy.orphan_grace.as_secs_f64()).bind(self.policy.batch_size as i64)
            .bind(self.policy.delete_orphans).fetch_all(&self.db.pool).await?;
        report.orphan_candidates = rows.len();
        if !self.policy.delete_orphans {
            return Ok(());
        }
        for row in rows {
            let reference: &str = row.try_get("ref")?;
            let path = PayloadStorage::managed_path(reference)?;
            match objects.delete(&path).await {
                Ok(()) | Err(object_store::Error::NotFound { .. }) => {
                    query("DELETE FROM roder_durable_objects WHERE ref=$1 AND deleting_at IS NOT NULL")
                        .bind(reference).execute(&self.db.pool).await?;
                    report.deleted += 1;
                }
                Err(error) => report.errors.push(error.into()),
            }
        }
        Ok(())
    }
}
