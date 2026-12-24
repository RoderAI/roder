# roder-durable

For Cloudflare Workers, see the [WebAssembly distribution and Durable Object backend](../../deploy/roder-worker/README.md).

Native Rust execution of a single [Roder](https://roder.sh) turn across process restarts on Unix.
Use SQLite on one host or [PostgreSQL with inline or S3 payloads](POSTGRES.md)
for distributed workers.
Each run has one ready or leased effect (inference or tool), or a
terminal outcome. No worker needs to stay alive between transitions. This is
an opt-in library and SQLite worker CLI, not the default Roder CLI/TUI turn driver.
For runtime-backed dispatch, see [roder-durable-worker](../roder-durable-worker/README.md).
See [load results](BENCHMARK.md) for measured CPU and throughput.
See [background maintenance](MAINTENANCE.md) for size-based retention,
automatic archival and orphan cleanup.

## Checkpoint storage

Only the internal `State` uses versioned Postcard bytes. The CLI, inference
requests, transcript deltas, token usage and billing receipts remain JSON.
The first byte is `0x10` for ordinary state or `0x11` for pending tools.
Decoding validates the flag and rejects unknown versions and trailing bytes.
Postcard fields are positional; bump the version when the stored layout
changes. Fixed fixtures in `src/codec_bench.rs` guard the current layout.

Keep each run within the active model context window (up to 1M tokens for
the target deployment). The host budgets the initial request and subsequent
tool results; the runtime replays the run's deltas without counting tokens
or automatically compacting them. Fetch older windows through a separate
host action rather than loading them on every resume.

Stop old workers before upgrading. SQLite schema 5 stores BLOBs, including
in older non-strict tables. See [PostgreSQL upgrade notes](POSTGRES.md) for
the table lock. Existing JSON checkpoints remain readable and convert on
the next successful transition. Do not downgrade after writing binary state.

## Try it

From the workspace root, with `jq`:

```sh
cargo build --locked -p roder-durable
bin=target/debug/roder-durable
db=$(mktemp -d)/turns.db
echo '{"model":{"provider":"mock","model":"test"},"prompt":"Say hello"}' |
  "$bin" "$db" start demo
"$bin" "$db" claim 300 | jq '{lease, event: {inference: [
  {MessageDelta:{text:"Hello!"}}, {Completed:{stop_reason:"stop"}}
]}}' | "$bin" "$db" complete
"$bin" "$db" status demo
```

The example supplies a mock completion. `claim` returns `null` when idle or
`{lease,effect}`. `effect.Infer` contains an `AgentInferenceRequest`;
`effect.Tool` is a `ToolCallCompleted`. Submit the unchanged lease and either
`{"inference":[...]}`, `{"tool":{"id":"...","result":"...","is_error":false}}`
or `{"failed":"reason"}` as the event. To extend a lease before expiry, pipe
the lease object alone to `renew SECONDS`. Use a dedicated private database
on local disk; transcripts, requests, tool arguments and results are plaintext.
Never persist credentials in request metadata.

## Embedding

1. `Store::start` saves the immutable request under a unique run ID. Use
   separate stores for separate trust domains. No authentication is provided.
2. `Store::claim` atomically leases work. Before any external action call
   `Store::reserve(&job.lease)` (CLI `reserve` with lease JSON on stdin).
   If rejected, do not dispatch. Otherwise dispatch `job.effect.execute` with
   a matching `InferenceEngine`, an `InferenceTurnContext` without in-stream
   tools and a policy-enforcing `TurnToolExecutor`. The host chooses providers,
   validates tool arguments, enforces approvals and manages timeouts. Store
   operations are synchronous; use a blocking pool outside async I/O tasks.
3. Call `Store::complete` with the lease and returned event. The transaction
   checks lease ownership, appends transcript deltas and usage, and advances
   the checkpoint. No database transaction spans a network wait. A new worker
   can reconstruct the next request from the initial request and ordered deltas.
   See `tests/adapter.rs` and `tests/recovery.rs`.

Queue delivery is **at least once**. A reclaimed job has the same
`lease.operation_id()` (`run:revision`) and a new lease token. Deduplicate
external actions by operation ID or reconcile their status before repeating
them. Reservations survive lease expiry, so a crashed worker may leave an
operation requiring manual reconciliation even if it never reached the provider.
A lease fences database commits, not external writes or provider charges.
Use `renew` during long operations. Failed dispatches do not implicitly commit;
resolve ambiguous effects before retrying or returning `Event::Failed`.

## Scope and accounting

The runtime handles text, completed tool calls (sequentially), provider
metadata and final per-round usage. It limits turns to 32 inference rounds and
32 tools per round. The adapter buffers one stream (4 MiB, 65,536 events);
partial rounds are not checkpoints. Completed raw items are replayed through
provider metadata at the round boundary. Hosted tools, mid-stream recovery,
compaction, multi-agent routing and the full `roder-core` policy loop are not
implemented. Use providers compatible with this event subset.

For new turns `status.cpu_ns` sums OS thread CPU spent in committed
`State::advance` calls. The host reads `CLOCK_THREAD_CPUTIME_ID` at entry
and exit, with no polling, per-token clocks, or wall-time estimates.
This includes user and system CPU attributed to the thread during the call,
not just user-mode instructions. Clock resolution and read overhead matter
for very short transitions; no estimated overhead is subtracted.

Checkpoint decoding, replay duplication, encoding, database work, provider
stream handling, tool execution, waits and settlement run outside the interval.
Uncommitted attempts have no ledger entry. The OS maintains CPU counters;
the Rust host still owns attribution and persistence. The process-wide
benchmark counters are diagnostic and are never used for settlement.
The `transitions` table stores the last reported token snapshot per round
separately. SQLite WAL serializes writes.

## CPU settlement

`start_for(tenant, run_id, request)` assigns usage to a trusted tenant.
IDs must be globally unique. CLI: `start RUN_ID [TENANT]` defaults to `default`.
Both stores implement `settle_cpu(tenant, batch_id, micro_usd_per_cpu_second)`
(async on PostgreSQL). Use a new stable batch ID at each settlement cutoff:

```sh
"$bin" "$db" settle-cpu default example-batch-1 100
```

Each call tags all unbilled committed transitions for the tenant, including
those from unfinished runs, and records a receipt in the same transaction.
The rate is a positive integer in millionths of a US dollar per CPU second;
the example is illustrative. Ledger rows use `meter_version=2` for the
transition-only scope. Older rows (`1`) retain their original measurements
including checkpoint codecs. `cpu_ns` includes both; `transition_only_ns`
is the version 2 subtotal, **not** an additional charge. Settle outstanding
work before switching scopes if separate pricing is required.
Arithmetic uses integer nanoseconds and carries
fractional micro-USD to the next batch. Repeating a tenant/batch returns the
original receipt even after more work arrives; a different rate is rejected.
Empty batches are final too. Retry uncertain commits with the same ID. Settle
outstanding work before changing prices. Treat `(tenant, batch_id)` as the
downstream idempotency key. No payment, tax or external invoicing is performed.
Only trusted administrators should have database or worker CLI access.
