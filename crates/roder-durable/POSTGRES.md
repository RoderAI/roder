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
2. Dispatch the returned effect outside the store. While waiting, renew the
   lease before expiry with `renew(&lease, lease_seconds)`. No database lock
   or connection is held across external execution.
3. Submit the result with `complete(&lease, event)`. One SQL statement
   advances the checkpoint and records the transcript delta, CPU and token
   usage. Terminal runs have no next claim. `status(run_id)` reads the
   committed revision, checkpoint and accumulated kernel CPU.

PostgreSQL time determines expiry. A crash leaves the same revision eligible
after its deadline. Old tokens cannot complete a reclaimed revision. Delivery
is **at least once**: pass `lease.operation_id()` to a deduplicating runner
or reconcile ambiguous outcomes before replaying external operations.
Accounting covers committed transitions, not abandoned computation or waits.

## Integration test

Use an **empty disposable** PostgreSQL database with no other workers. The
test claims queued work and intentionally inserts a conflicting ledger entry.

```sh
RODER_DURABLE_TEST_POSTGRES_URL=postgres://localhost/roder_durable_test \
  cargo test -p roder-durable --test postgres -- --ignored
```
