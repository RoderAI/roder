# Background archival and orphan collection

`roder-durable-maintenance` is an opt-in service, not part of worker dispatch.
It moves completed inline PostgreSQL windows to cold storage. It **never
expires referenced history**, purges a billing row or fetches previous
windows into an active run. See [explicit retrieval](POSTGRES.md#single-object-cold-archives).

## Start

1. Use a dedicated PostgreSQL schema and one private bucket for all
   processes using it. Stop old writers and back up both stores before
   upgrading. Run `PostgresStore::migrate(url).await?` with DDL privileges
   (PostgreSQL 14+). This installs the journal, triggers and review index.
   Pre-existing terminal runs start their age at migration. Use a fixed,
   trusted schema search path. Writers need journal insert/update access.
2. Configure `RODER_DURABLE_POSTGRES_URL`, `RODER_DURABLE_BUCKET`, and the
   region and credentials used by `AmazonS3Builder::from_env()`. Use the
   same bucket mapping as the readers. Prefer a role limited to PUT on
   `roder/v2/` for archival, adding DELETE only for enabled cleanup.
3. Build and run a single pass, then supervise the process without `--once`:

```sh
cargo build --release --locked -p roder-durable --features s3 --bin roder-durable-maintenance
target/release/roder-durable-maintenance --once
target/release/roder-durable-maintenance
```

**`--once` really archives eligible runs. Only orphan deletion is preview-only
by default.** Reports show examined runs, archives, orphan candidates,
deletions and errors for that bounded pass. `--once` exits unsuccessfully
on errors. Continuous mode starts immediately, skips missed intervals,
reports errors and retries on later passes. Ctrl-C stops the loop. A
crashed job becomes eligible again after ten minutes. Multiple processes
can share a queue; use identical policies. Alternatively embed
`Maintenance::new(pg, objects, policy)` and call `tick()` or `run(callback)`.

## Retention policy

| Environment variable | Default | Meaning |
| --- | ---: | --- |
| `ARCHIVE_MIN_BYTES` | 131072 | Smaller runs stay inline |
| `ARCHIVE_LARGE_BYTES` | 524288 | Large-run cutoff, inclusive |
| `ARCHIVE_LARGE_SECONDS` | 86400 | Large runs move after one day |
| `ARCHIVE_AFTER_SECONDS` | 7776000 | Other eligible runs move after 90 days |
| `ARCHIVE_INTERVAL_SECONDS` | 60 | Seconds between passes |
| `ARCHIVE_BATCH_SIZE` | 16 | Limit per pass for reviews and separately for objects (1-64) |
| `ARCHIVE_GC_GRACE_SECONDS` | 2592000 | Minimum orphan age, 30 days by default; hard minimum one hour |

Age uses the database clock at terminal commit. Size is uncompressed JSON
bytes of the original request and transcript deltas, **not** tokens or
PostgreSQL disk bytes. Only inline completed or failed runs qualify.
Small windows are checked again after a day; medium windows at their
scheduled age. A changed policy takes effect at the next review of each
window. The service uses Postcard and Zstandard level 1. The Rust policy
also exposes codec choice. Compression and storage are not customer CPU.

## Enable orphan deletion

Inspect the preview count and `roder_durable_objects` in PostgreSQL first.
Keep the grace interval longer than your backup, point-in-time recovery,
replica lag and in-flight read horizons. If you cannot guarantee that,
leave deletion off. Do not run a collector against a restored database
sharing a bucket with its original. Test restores with an isolated bucket.

```sh
target/release/roder-durable-maintenance --once --delete-orphans
```

Use the same flag without `--once` to keep collecting. The collector does
not list the bucket. It only considers registered v2 keys. Each upload
gets a unique ID before PUT; publication links that ID transactionally
with the database pointer. Retiring an old pointer starts its grace period.
Failed uploads, rollbacks and losing archive races can also leave orphans.
The collector marks eligible rows before issuing DELETE. Publication of
a marked or deleted key fails. A missing object counts as cleaned; an
interrupted deletion can be retried after ten minutes. Do not disable the
triggers, manually copy references, truncate tables or expire live keys.
Versioned buckets may retain previous versions after DELETE. Objects
outside the journal (including legacy shared v1 keys) are not swept.

## Integration test

Set `RODER_DURABLE_TEST_MAINTENANCE_URL` to a fresh disposable database,
`RODER_DURABLE_TEST_BUCKET` to a disposable bucket and configure the S3
client as above. The test changes timestamps and deletes a test object.

```sh
cargo test -p roder-durable --features s3 --test postgres scheduled_archival -- --ignored
```
