//! Trusted operator API. A batch covers committed, previously unbilled CPU.
use anyhow::{Result, ensure};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sqlx_core::{query::query, row::Row};

use crate::Store;
use crate::postgres::PostgresStore;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS roder_cpu_accounts(
    tenant TEXT PRIMARY KEY, remainder BIGINT NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS roder_cpu_batches(
    tenant TEXT NOT NULL, id TEXT NOT NULL, receipt TEXT NOT NULL,
    PRIMARY KEY(tenant,id)
);";

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct Receipt {
    pub tenant: String,
    pub batch_id: String,
    pub transitions: i64,
    pub cpu_ns: i64,
    /// Subset of cpu_ns from the transition-only meter. Earlier rows included codecs.
    #[serde(default)]
    pub transition_only_ns: i64,
    pub micro_usd_per_cpu_second: i64,
    pub micro_usd: i64,
    pub remainder_before: i64,
    pub remainder_after: i64,
}

fn validate(tenant: &str, id: &str, rate: i64) -> Result<()> {
    ensure!(
        !tenant.trim().is_empty() && !id.trim().is_empty(),
        "tenant and batch id required"
    );
    ensure!(rate > 0, "positive CPU rate required");
    Ok(())
}

fn existing(data: &str, rate: i64) -> Result<Receipt> {
    let receipt: Receipt = serde_json::from_str(data)?;
    ensure!(
        receipt.micro_usd_per_cpu_second == rate,
        "batch already priced at a different rate"
    );
    Ok(receipt)
}

fn price(
    tenant: &str,
    id: &str,
    rate: i64,
    carry: i64,
    count: i64,
    ns: i64,
    transition_only_ns: i64,
) -> Result<Receipt> {
    const SECOND: i128 = 1_000_000_000;
    ensure!(
        (0..=ns).contains(&transition_only_ns) && (0..SECOND).contains(&i128::from(carry)),
        "invalid meter"
    );
    let total = i128::from(ns) * i128::from(rate) + i128::from(carry);
    Ok(Receipt {
        tenant: tenant.into(),
        batch_id: id.into(),
        transitions: count,
        cpu_ns: ns,
        transition_only_ns,
        micro_usd_per_cpu_second: rate,
        micro_usd: i64::try_from(total / SECOND)?,
        remainder_before: carry,
        remainder_after: i64::try_from(total % SECOND)?,
    })
}

impl Store {
    pub fn settle_cpu(&mut self, tenant: &str, id: &str, rate: i64) -> Result<Receipt> {
        validate(tenant, id, rate)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(data) = tx
            .query_row(
                "SELECT receipt FROM roder_cpu_batches WHERE tenant=? AND id=?",
                [tenant, id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        {
            return existing(&data, rate);
        }
        let carry = tx
            .query_row(
                "SELECT remainder FROM roder_cpu_accounts WHERE tenant=?",
                [tenant],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        let (count, ns, transition_only_ns) = tx.query_row(
            "SELECT count(*),coalesce(sum(cpu_ns),0),
                    coalesce(sum(cpu_ns) FILTER (WHERE meter_version=2),0) FROM transitions t
             JOIN runs r ON r.id=t.run WHERE r.tenant=? AND t.bill_id IS NULL",
            [tenant],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let bill = price(tenant, id, rate, carry, count, ns, transition_only_ns)?;
        tx.execute(
            "UPDATE transitions SET bill_id=? WHERE bill_id IS NULL
                    AND run IN (SELECT id FROM runs WHERE tenant=?)",
            [id, tenant],
        )?;
        tx.execute(
            "INSERT INTO roder_cpu_accounts(tenant,remainder) VALUES(?,?)
                    ON CONFLICT(tenant) DO UPDATE SET remainder=excluded.remainder",
            params![tenant, bill.remainder_after],
        )?;
        tx.execute(
            "INSERT INTO roder_cpu_batches(tenant,id,receipt) VALUES(?,?,?)",
            params![tenant, id, serde_json::to_string(&bill)?],
        )?;
        tx.commit()?;
        Ok(bill)
    }
}

impl PostgresStore {
    pub async fn settle_cpu(&self, tenant: &str, id: &str, rate: i64) -> Result<Receipt> {
        validate(tenant, id, rate)?;
        let mut tx = self.pool.begin().await?;
        query("INSERT INTO roder_cpu_accounts(tenant) VALUES($1) ON CONFLICT DO NOTHING")
            .bind(tenant)
            .execute(&mut *tx)
            .await?;
        // Serialize pricing per tenant, without locking execution or other customers.
        let carry = query("SELECT remainder FROM roder_cpu_accounts WHERE tenant=$1 FOR UPDATE")
            .bind(tenant)
            .fetch_one(&mut *tx)
            .await?
            .try_get("remainder")?;
        if let Some(row) = query("SELECT receipt FROM roder_cpu_batches WHERE tenant=$1 AND id=$2")
            .bind(tenant)
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?
        {
            return existing(row.try_get("receipt")?, rate);
        }
        // Tag and aggregate exactly the same committed rows, even with concurrent arrivals.
        let totals = query(
            "WITH tagged AS (
                UPDATE roder_durable_transitions t SET bill_id=$2
                FROM roder_durable_runs r
                WHERE t.run=r.id AND r.tenant=$1 AND t.bill_id IS NULL RETURNING t.cpu_ns,t.meter_version
             ) SELECT count(*) AS entries,coalesce(sum(cpu_ns),0)::bigint AS ns,
                 coalesce(sum(cpu_ns) FILTER (WHERE meter_version=2),0)::bigint AS transition_only_ns
               FROM tagged",
        )
        .bind(tenant)
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        let bill = price(
            tenant,
            id,
            rate,
            carry,
            totals.try_get("entries")?,
            totals.try_get("ns")?,
            totals.try_get("transition_only_ns")?,
        )?;
        query("UPDATE roder_cpu_accounts SET remainder=$2 WHERE tenant=$1")
            .bind(tenant)
            .bind(bill.remainder_after)
            .execute(&mut *tx)
            .await?;
        query("INSERT INTO roder_cpu_batches(tenant,id,receipt) VALUES($1,$2,$3)")
            .bind(tenant)
            .bind(id)
            .bind(serde_json::to_string(&bill)?)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(bill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subunit_charges_survive_rate_changes() {
        let a = price("a", "1", 3, 0, 1, 250_000_000, 0).unwrap();
        assert_eq!(a.micro_usd, 0);
        let b = price("a", "2", 1, a.remainder_after, 1, 250_000_000, 250_000_000).unwrap();
        assert_eq!((b.micro_usd, b.remainder_after), (1, 0));
        assert!(price("a", "3", i64::MAX, 0, 1, i64::MAX, 0).is_err());
    }
}
