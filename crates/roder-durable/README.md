# roder-durable

Native Rust execution of a single Roder turn across process restarts on Unix.
Use SQLite on one host or [PostgreSQL](POSTGRES.md) for distributed workers.
Each run has one ready or leased effect (inference or tool), or a
terminal outcome. No worker needs to stay alive between transitions. This is
an opt-in library and SQLite worker CLI, not the default Roder CLI/TUI turn driver.
For runtime-backed dispatch, see [roder-durable-worker](../roder-durable-worker/README.md).
See [load results](BENCHMARK.md) for measured CPU and throughput.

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

`status.cpu_ns` sums calling-thread CPU for committed checkpoint decoding,
transition computation and delta encoding only. It excludes request assembly,
stream handling, tool execution, external waits, database work and failed
attempts. This is a kernel metric, **not** whole-service or invoice-ready CPU.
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
the example is illustrative. Arithmetic uses integer nanoseconds and carries
fractional micro-USD to the next batch. Repeating a tenant/batch returns the
original receipt even after more work arrives; a different rate is rejected.
Empty batches are final too. Retry uncertain commits with the same ID. Settle
outstanding work before changing prices. Treat `(tenant, batch_id)` as the
downstream idempotency key. No payment, tax or external invoicing is performed.
Only trusted administrators should have database or worker CLI access.
