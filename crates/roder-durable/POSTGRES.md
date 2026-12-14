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

1. Create one `let mut ready = store.listen().await?` per dispatcher and use
   `ready.claim_when_ready(lease_seconds, free_slots).await?` for a nonempty
   batch. `claim(lease_seconds)` remains available for a single nonblocking
   queue check. Use 1–86,400 seconds. Locked run rows are skipped.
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

## Scheduling and tenant limits

Use a direct or session-pooled PostgreSQL connection for LISTEN. Each dispatcher
holds one dedicated session, not one per agent. Subscribe before checking work;
committed changes send empty, coalesced wakeups. The queue uses database time
to sleep until the next eligible deadline, with a 25 ms floor for lock contention
and a 60 s safety recheck for missed notifications. Reopen the dispatcher on
listener failure. Cancellation while claiming can leave an unreserved lease
until expiry. Notifications are hints, never authorization or job payloads.

```rust,ignore
use roder_durable::postgres::TenantLimits;
let spent_ns = store.set_limits("acme", TenantLimits {
    concurrency: Some(8),
    max_open: Some(256),
    cpu_budget_ns: Some(5_000_000_000),
}).await?;
```

Each claim prefers the least recently served eligible tenant, then takes up
to one batch in deadline order. This is best-effort fairness by batch, not CPU
or token weighting. Keep batch sizes consistent. Admission and lease capacity
are serialized per tenant across workers. If several tenants are eligible,
the scheduler skips locked tenant rows rather than waiting behind the same
tenant. With only one choice, concurrent workers serialize as before.
Unset limits are unlimited. Open
runs include queued, leased and quarantined runs. An overflow rejects the
whole insertion; apply backpressure upstream before payload upload as well.
Concurrency counts unexpired leases, not remote calls that outlive a lease.

The CPU ceiling is an **admission threshold**, not preemption. Spent CPU comes
from committed ledger entries, including pre-migration usage. Settlement does
not reset it. Raise the absolute ceiling to resume dispatch. Leased jobs may
finish and exceed the threshold; reconciliation can still commit known results
but cannot reserve a second dispatch. Lowering limits does not revoke leases.
Upgrade all workers together: old claim queries do not enforce these limits.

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

For independent effects returning concurrently, enable a process-local
completion queue **once** before cloning the store in a Tokio runtime:

```rust,ignore
let store = PostgresStore::connect(url).await?.with_completion_queue();
let queue = roder_durable_worker::Queue::Postgres(store);
```

The default is still direct commit. The optional writer takes up to 64
already prepared results per transaction, without a batching timer. It has
128 waiting slots, shared by clones. A full channel backpressures callers;
also bound host concurrency and payload size, since preparing or waiting
callers retain memory, and a lease can expire while queued. The caller
meters the transition and stages any S3 objects before submission. The
writer does not repeat either operation. Worker profiles exclude writer CPU.

`complete` returns success only after durable commit, not channel submission.
If a stale or duplicate lease rolls back the group, the writer retries the
prepared updates individually under the original fences. Explicit multi-job
`complete_batch` calls keep their all-or-nothing semantics. Keep the runtime
alive and await outstanding completions during shutdown. Cancellation after
submission does not cancel a write, and a process crash can lose uncommitted
results. Reconcile ambiguous outcomes from the durable revision and downstream
operation record; never repeat an external action based on a missing reply.
The channel is not a second authoritative queue or durable result store.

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
RODER_DURABLE_TEST_SCHEDULER_URL=postgres://localhost/roder_scheduler_test \
  cargo test -p roder-durable --test postgres -- --ignored
```

For S3 set `RODER_DURABLE_TEST_S3_POSTGRES_URL` to a second disposable
database and `RODER_DURABLE_TEST_BUCKET` to a disposable bucket. Configure
the client via `AmazonS3Builder::from_env()` (for local MinIO also set
`AWS_ENDPOINT` and `AWS_ALLOW_HTTP=true`). Run
`cargo test -p roder-durable --features s3 --test postgres s3_replay -- --ignored`.
