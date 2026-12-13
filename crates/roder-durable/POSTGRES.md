# Distributed durable turns

Use `roder_durable::postgres::PostgresStore::connect(url).await?` once per
worker process. Clone the store to share its connection pool. Point all workers
at the same writable database and schema. Startup creates tables and indexes
under a transaction-scoped advisory lock. Use a dedicated database role and
schema; the database contains prompts, transcripts, tool outputs and usage.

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

PostgreSQL time determines expiry. A crash leaves the same revision eligible
after its deadline. Old tokens cannot complete a reclaimed revision. Delivery
is **at least once**: pass `lease.operation_id()` to a deduplicating runner
or reconcile ambiguous outcomes before replaying external operations.
Accounting covers committed transitions, not abandoned computation or waits.

## Upgrading checkpoint storage

Stop old workers and back up the database first. On first connect to an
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
