# Distributed durable turns

Run `roder_durable::postgres::PostgresStore::migrate(url).await?` once per
schema during deployment. It takes a transaction-scoped advisory lock.
Use `PostgresStore::connect(url).await?` once per worker process; it does
not run DDL. Clone the store to share the pool. All workers must use the
same writable database, schema, storage configuration and context guard.

`start_for(tenant, run_id, request)` enqueues the first inference. `start`
uses tenant `default`. Run IDs must be globally unique. Tenant attribution
is for billing, not authorization: this is a trusted internal queue, and
`claim` can return work for any tenant. Authorize users outside this API.

1. Call `claim(lease_seconds)` with a duration of 1–86,400 seconds. If `None`,
   back off with jitter. A locked row is skipped, not waited on.
2. Use `reserve_and_renew(&lease, lease_seconds)` before dispatch. Stop on
   rejection and reconcile prior attempts. While waiting, renew the
   lease before expiry with `renew(&lease, lease_seconds)`. No database lock
   or connection is held across external execution.
3. Submit the result with `complete(&lease, event)`. One SQL statement
   advances the checkpoint and records the transcript delta, CPU and token
   usage. Terminal runs have no next claim. `status(run_id)` reads the
   committed revision, checkpoint and accumulated metered CPU.

PostgreSQL time determines expiry. An expired **unreserved** revision goes
back to normal dispatch. Expired **reserved** revisions are available only
through `claim_reconciliation(seconds)`. Run a separate reconciliation
consumer: verify the outcome using `lease.operation_id()` and submit the
known result or failure with `complete`. Never repeat ambiguous operations.
Old lease tokens cannot complete a reclaimed revision.
Accounting covers committed transitions, not abandoned computation or waits.

## Payload storage

By default all data lives in PostgreSQL. Enable `roder-durable`'s `s3`
feature to move initial requests, Postcard checkpoints and transcript
deltas to a private bucket. PostgreSQL remains authoritative for scheduling,
reservations, revision pointers, CPU, token usage and billing.

```rust,ignore
use roder_durable::payload::{AmazonS3Builder, PayloadStorage};
use roder_durable::postgres::PostgresStore;

let storage = PayloadStorage::s3(
    AmazonS3Builder::from_env().with_bucket_name(bucket)
)?;
let queue = PostgresStore::connect(url).await?.with_payloads(storage);
```

Supply region and credentials to the host, not the job. Use a dedicated
bucket per database and trust domain. `PayloadStorage::Objects(Arc<dyn ObjectStore>)`
also accepts a host-configured object client. Workers need get and put
access under `roder/v2/`. Keys contain the SHA-256 digest and a unique
upload ID, never the run ID. The reader checks each digest. The database
stores `@blob/v2/<digest>-<upload>` references; external state prefixes
this with `0x20` or `0x21` (tool). Older `roder/v1/` objects remain readable
with get access but are outside managed garbage collection.
External readers also understand inline rows. Keep the bucket available
for the lifetime of all references, including backups.

Objects are uploaded before publishing pointers. A failed upload cannot
advance the revision. A rollback, stale writer or replaced checkpoint can
leave unreferenced objects. Use [maintenance](MAINTENANCE.md) to reclaim
managed orphans. Never expire the entire prefix by age.

## Single-object cold archives

With `s3` enabled, run `PostgresStore::migrate` before using archives.
Keep the active store inline (do **not** call `with_payloads` here).
The trusted host decides when each completed or failed run is cold:

```rust,ignore
use roder_durable::{archive::ArchiveCodec, payload::{AmazonS3Builder, PayloadStorage}, postgres::PostgresStore};
let pg = PostgresStore::connect(url).await?;
let cold = PayloadStorage::s3(AmazonS3Builder::from_env().with_bucket_name(bucket))?;
let published = pg.archive_closed(tenant, run, &cold, ArchiveCodec::Zstd1).await?;

// Separate, explicit action on a later history request:
let history = pg.fetch_archive(tenant, run, &cold).await?;
```

One archive corresponds to **one terminal durable run**, not all turns in
an interactive thread. The host must authorize the tenant/run and retain
the bucket mapping. The versioned Postcard envelope preserves the initial
request and ordered transcript JSON, tenant, run and terminal checkpoint.
Zstandard levels 1 and 3 fall back to raw Postcard if compression does not
shrink it. The uncompressed envelope limit is 64 MiB. Fetch verifies the
digest, format, identity and revision count, returning the reconstructed
request with all deltas appended plus the terminal state.

Active, quarantined or object-backed runs cannot be archived. After upload,
one PostgreSQL transaction publishes the reference and clears inline
request and transcript payloads. Status, checkpoint, usage and settlement
remain local. A retry after publication returns `false`. Concurrent uploads
or a database failure may leave unused objects; the lifetime rules above
apply. Back up the bucket with the database: after publication it is the
only copy of the replay history. The optional [background scheduler](MAINTENANCE.md)
runs separately. There is no archival, deletion or history fetch in worker
dispatch. Archive CPU is outside the customer
meter. See [measurements](STORAGE_BENCHMARK.md#single-object-archive).

## Failure handling and context

PostgreSQL completion retries transient SQL failures up to three times
using the same metered result. A commit ID checks for a lost acknowledgment.
This is not atomic with the provider or S3. After retries are exhausted or
a process dies, use reconciliation; no external request is retried here.

Malformed checkpoints, missing transcript revisions and over-budget replay
are isolated without dropping other valid claims. If all claimed rows fail,
the call returns an error. Monitor `roder_durable_runs WHERE quarantine IS
NOT NULL`; inspect `quarantine_reason(run)` and call
`release_quarantine(run, revision)` only after repair. This preserves any
reservation. Object service errors instead back off until lease expiry.

The default input guard caps the stored request plus replay deltas at
1,000,000 **bytes**, not tokens. For a 1M-token model, install
`with_context_guard` with the host's model-specific tokenizer and reserve
output headroom. The guard sees the initial request and the reconstructed
request before each inference. It does not compact or fetch older windows.

## Upgrading checkpoint storage

Stop old workers and back up the database first. When migrating an
existing TEXT-based queue, the schema transaction changes `runs.state`
(`roder_durable_runs.state`) to `BYTEA` using the UTF-8 bytes of the JSON.
This takes an exclusive table lock and may rewrite the table. Schedule
downtime and allow disk headroom on large databases. Start a single upgraded
worker first. Previously committed JSON is decoded on read and replaced with
Postcard on the next transition. Rollback requires restoring the backup.
The claim query checks the binary header rather than parsing JSON twice.
Rows still holding JSON may fetch unnecessary replay data until rewritten.

## Reducing round trips

Claim returns the lease, checkpoint and, for inference only, the immutable
request and ordered transcript prefix in one statement. In-process leases
cache decoded state for checkpoints of at most 4 KiB serialized and at most
64 allowed tools, avoiding a second JSON parse. Decoded heap size may exceed
the wire size. Larger or deserialized leases read state from the database. The final SQL update
always checks the run, revision, token and expiration regardless of caching.

For bursts of independent jobs, use `start_batch_for(tenant, turns)`,
`claim_batch(seconds, limit)` and `complete_batch(results)`. Each accepts
1-64 entries. Claims may be partial, unordered or empty. Limit the count to
available dispatch slots and memory: each inference job materializes its
transcript. Use single claims for large histories. Do not wait for a full
batch on latency-sensitive paths.

Batch insertion and completion are each all-or-nothing. A duplicate, stale or
invalid completion rolls back every update and ledger entry in that batch.
On failure, check committed revisions and retry only verified results with
valid leases, individually if necessary. Never reissue remote actions just
because their completion transaction failed. Reservations and renewals remain
per-job. See [the benchmark](BENCHMARK.md) for the measured store-only path.

## Integration test

Use an **empty disposable** PostgreSQL database with no other workers. The
test claims queued work and intentionally inserts a conflicting ledger entry.

```sh
RODER_DURABLE_TEST_POSTGRES_URL=postgres://localhost/roder_durable_test \
  cargo test -p roder-durable --test postgres -- --ignored
```

For S3 set `RODER_DURABLE_TEST_S3_POSTGRES_URL` to a second disposable
database and `RODER_DURABLE_TEST_BUCKET` to a disposable bucket. Configure
the client via `AmazonS3Builder::from_env()` (for local MinIO also set
`AWS_ENDPOINT` and `AWS_ALLOW_HTTP=true`). Run
`cargo test -p roder-durable --features s3 --test postgres s3_replay -- --ignored`.
