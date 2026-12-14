use std::time::Duration;

use anyhow::Result;
use object_store::path::Path;
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_durable::Event;
use roder_durable::maintenance::{Maintenance, RetentionPolicy};
use roder_durable::payload::{AmazonS3Builder, PayloadStorage};
use roder_durable::postgres::PostgresStore;
use sqlx_core::{query::query, row::Row};
use sqlx_postgres::PgPoolOptions;
use uuid::Uuid;

#[tokio::test]
#[ignore = "needs disposable RODER_DURABLE_TEST_MAINTENANCE_URL and test bucket"]
async fn scheduled_archival_and_orphan_collection() -> Result<()> {
    let url = std::env::var("RODER_DURABLE_TEST_MAINTENANCE_URL")?;
    let objects = PayloadStorage::s3(
        AmazonS3Builder::from_env().with_bucket_name(std::env::var("RODER_DURABLE_TEST_BUCKET")?),
    )?;
    let PayloadStorage::Objects(bucket) = &objects else {
        unreachable!()
    };
    PostgresStore::migrate(&url).await?;
    let db = PgPoolOptions::new().connect(&url).await?;
    let pg = PostgresStore::connect(&url).await?;
    let tenant = Uuid::new_v4().to_string();
    let [tiny, medium, large, recent, expired, active, remote] = [
        "tiny", "medium", "large", "recent", "expired", "active", "remote",
    ]
    .map(|s| format!("{tenant}-{s}"));
    let policy = RetentionPolicy {
        min_bytes: 4096,
        large_bytes: 16384,
        ..Default::default()
    };
    let preview = Maintenance::new(pg.clone(), objects.clone(), policy)?;
    let delete = RetentionPolicy {
        delete_orphans: true,
        ..policy
    };
    let cleaner = Maintenance::new(pg.clone(), objects.clone(), delete)?;
    assert!(
        Maintenance::new(
            pg.clone(),
            objects.clone(),
            RetentionPolicy {
                orphan_grace: Duration::ZERO,
                ..delete
            }
        )
        .is_err()
    );

    for (run, size) in [
        (&tiny, 5),
        (&medium, 8192),
        (&large, 32768),
        (&recent, 32768),
        (&expired, 32768),
    ] {
        let mut input = super::request();
        input.transcript = vec![TranscriptItem::UserMessage(UserMessage::text(
            "x".repeat(size),
        ))];
        pg.start_for(&tenant, run, input).await?;
        let job = pg.claim(30).await?.unwrap();
        pg.complete(&job.lease, Event::Failed("closed".into()))
            .await?;
    }
    let external = pg.clone().with_payloads(objects.clone());
    external
        .start_for(&tenant, &remote, super::request())
        .await?;
    let job = external.claim(30).await?.unwrap();
    let reference: String = query(
        "SELECT convert_from(substring(state FROM 2),'UTF8') AS ref
                                   FROM roder_durable_runs WHERE id=$1",
    )
    .bind(&remote)
    .fetch_one(&db)
    .await?
    .try_get("ref")?;
    let path = Path::from(reference.replace("@blob/", "roder/"));
    external
        .complete(&job.lease, Event::Failed("finished".into()))
        .await?;
    pg.start_for(&tenant, &active, super::request()).await?;
    query(
        "UPDATE roder_durable_runs SET closed_at=clock_timestamp()-interval '2 days'
           WHERE tenant=$1 AND id<>$2 AND closed_at IS NOT NULL",
    )
    .bind(&tenant)
    .bind(&recent)
    .execute(&db)
    .await?;
    query(
        "UPDATE roder_durable_runs SET archive_after=clock_timestamp()+interval '1 day',
           archive_ticket='crashed' WHERE id=$1",
    )
    .bind(&expired)
    .execute(&db)
    .await?;
    let (first, second) = tokio::try_join!(preview.tick(), preview.tick())?;
    assert!(first.errors.is_empty() && second.errors.is_empty());
    assert_eq!(first.archived + second.archived, 1);
    assert_eq!(first.orphan_candidates + second.orphan_candidates, 0);
    assert!(pg.fetch_archive(&tenant, &large, &objects).await.is_ok());
    for id in [&medium, &recent, &tiny, &expired, &active, &remote] {
        assert!(pg.fetch_archive(&tenant, id, &objects).await.is_err());
    }
    query(
        "UPDATE roder_durable_runs SET archive_after=clock_timestamp()-interval '1 hour',
           closed_at=clock_timestamp()-interval '91 days' WHERE id IN ($1,$2,$3)",
    )
    .bind(&medium)
    .bind(&expired)
    .bind(&tiny)
    .execute(&db)
    .await?;
    let pass = preview.tick().await?;
    assert_eq!(pass.archived, 2);
    assert!(pg.fetch_archive(&tenant, &medium, &objects).await.is_ok());
    assert!(pg.fetch_archive(&tenant, &expired, &objects).await.is_ok());
    assert!(pg.fetch_archive(&tenant, &tiny, &objects).await.is_err());

    query(
        "UPDATE roder_durable_objects SET unlinked_at=clock_timestamp()-interval '31 days'
           WHERE ref=$1 AND unlinked_at IS NOT NULL",
    )
    .bind(&reference)
    .execute(&db)
    .await?;
    let report = preview.tick().await?;
    assert_eq!((report.orphan_candidates, report.deleted), (1, 0));
    bucket.head(&path).await?;
    // Simulate a collector crashing after marking an object but before DELETE.
    query("UPDATE roder_durable_objects SET deleting_at=clock_timestamp() WHERE ref=$1")
        .bind(&reference)
        .execute(&db)
        .await?;
    assert_eq!(cleaner.tick().await?.deleted, 0);
    let late = || {
        query("UPDATE roder_durable_runs SET archive_ref=$1 WHERE id=$2")
            .bind(&reference)
            .bind(&tiny)
    };
    assert!(late().execute(&db).await.is_err());
    query(
        "UPDATE roder_durable_objects SET deleting_at=clock_timestamp()-interval '11 minutes'
           WHERE ref=$1",
    )
    .bind(&reference)
    .execute(&db)
    .await?;
    let (a, b) = tokio::try_join!(cleaner.tick(), cleaner.tick())?;
    assert_eq!(a.deleted + b.deleted, 1);
    assert!(matches!(
        bucket.head(&path).await,
        Err(object_store::Error::NotFound { .. })
    ));
    assert!(late().execute(&db).await.is_err());
    assert_eq!(external.status(&remote).await?.revision, 1);
    assert_eq!(
        pg.fetch_archive(&tenant, &large, &objects)
            .await?
            .request
            .transcript
            .len(),
        1
    );
    assert_eq!(pg.settle_cpu(&tenant, "final", 1).await?.transitions, 6);
    let job = pg.claim(30).await?.unwrap();
    assert_eq!(job.lease.run, active);
    pg.complete(&job.lease, Event::Failed("done".into()))
        .await?;
    Ok(())
}
