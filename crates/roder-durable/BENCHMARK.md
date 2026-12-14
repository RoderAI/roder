# Concurrent durable waits

For the separate paired PostgreSQL vs S3 measurements, request counts and
retention cost model, see [Storage comparison](STORAGE_BENCHMARK.md).

## 100,000 suspended turns, multiple processes

Use an empty, disposable PostgreSQL database named `rd_scale_*`, with no
other clients. The coordinator changes deadlines for **every** queued turn.
Recreate the database between runs. Unix only; the second argument is an
illustrative USD per CPU-hour, not a provider quote.

```sh
RODER_DURABLE_LOAD_POSTGRES_URL=postgres://localhost/rd_scale_test \
  cargo run --locked --release -p roder-durable --example scale -- 100000 0.05
```

The coordinator seeds eight tenants equally, postpones the initial claims by
a day and starts five independent listening processes. Each measures four
seconds of idle time before the coordinator wakes all rows in one transaction.
These are suspended database records, **not** 100,000 live HTTP connections.
Workers claim and commit up to 32 synthetic inference/tool/inference steps at
a time. No live API is called. One worker reserves one of its first 32 jobs
and is killed by the coordinator. The 31 unreserved leases expire back into
normal dispatch. The coordinator verifies that the reserved operation keeps
its identity, rejects another reservation and rejects the dead worker's stale
completion before committing the known mock result through reconciliation.
This does not establish exactly-once execution of real external effects.

Three release runs on a single macOS arm64 host, each with a new PostgreSQL
17.12 Docker container. Wall time starts before the mass wakeup and ends at
the first observation of no open runs (100 ms sampling); excludes seeding,
idle time, worker shutdown and final verification.

| Metric | Run 1 | Run 2 | Run 3 |
|---|---:|---:|---:|
| Wake to drain (s) | 31.079 | 33.004 | 35.890 |
| Transitions/s | 9,653 | 9,090 | 8,359 |
| Kill to reconciliation (s), 2 s lease | 2.081 | 2.108 | 2.128 |
| First to last tenant finish (s) | 0.948 | 0.631 | 0.699 |
| Five workers' idle CPU over 4 s (ms) | 2.877 | 3.197 | 2.675 |
| All worker processes CPU (s) | 6.348 | 6.169 | 6.246 |
| Committed transition CPU (ms) | 98.575 | 91.475 | 91.603 |
| Coordinator CPU (s) | 0.454 | 0.350 | 0.468 |
| PostgreSQL container CPU (s) | 53.788 | 56.691 | 53.402 |
| CPU-only USD per million transitions | 0.002805 | 0.002926 | 0.002783 |

Every tenant finished 12,500 runs, each with three ledger entries. All
tenant CPU counters matched ledger sums. Peak **sampled** leases per tenant
were 64 (configured cap 64); sampling cannot rule out brief spikes. Per-process
RSS high-water marks were 4.02–4.06 MiB during suspension and 5.30–5.38 MiB
at survivor shutdown. PostgreSQL container peak memory was 1.99–2.01 GiB
including cache, not directly comparable to process RSS.

Worker CPU uses `getrusage(RUSAGE_CHILDREN)` after reaping all five children.
The example prints worker-only cost. For the combined estimates above, take
the delta of `/sys/fs/cgroup/cpu.stat` `usage_usec` inside the dedicated
container immediately before and after the compiled binary, and read
`/sys/fs/cgroup/memory.peak` afterward. Compute
`(worker_s + coordinator_s + container_s) * 0.05 / 3600 * 1e6 / 300000`.
This includes setup and verification CPU. Do not add the transition ledger
again. It excludes provisioned idle capacity, storage, I/O, networking,
replication, VM overhead, inference and tools. It is not a hosting bill.

The initial diagnostic run exposed a global ready-time index scan filtering
about 29,000 rows per tenant lookup after a bulk wake invalidated planner
estimates. Migration now retires that index in favor of the tenant-first
index. The diagnostic run included manual `ANALYZE` and is excluded above.

## Independent completions versus explicit batches

Set `RODER_DURABLE_LOAD_COMPLETION` on the `scale` command above. `batch`
(default) submits a whole claim group atomically. `direct` and `queued`
submit up to 32 independent `complete` futures concurrently per worker;
only `queued` enables `with_completion_queue()`. These synthetic responses
arrive together. Sparse live traffic may see very little batching.

After changing the scheduler to skip busy tenants when alternatives exist,
one local release run per case with fresh PostgreSQL 17 containers and no
statement profiler produced the following. These are not repeated medians.

| Agents | Mode | Drain (s) | Transitions/s | Commit IDs | Worker CPU (s) | DB CPU (s) |
|---:|---|---:|---:|---:|---:|---:|
| 10,000 | direct | 22.288 | 1,346 | 30,000 | 4.909 | 12.888 |
| 10,000 | queued | 2.480 | 12,095 | 1,880 | 0.827 | 2.682 |
| 100,000 | queued | 26.433 | 11,350 | 18,265 | 8.056 | 40.398 |
| 100,000 | batch | 20.040 | 14,970 | 9,377 | 5.814 | 36.373 |

Count distinct `commit_id` in `roder_durable_transitions` to measure actual
grouping, including the coordinator's reconciled result. All four runs passed
the crash, lease and ledger checks. At the illustrative CPU rate above, the
100K queued and explicit batch cases cost $0.00227 and $0.00197 per million
transitions respectively, including coordinator CPU. Use explicit batches
when results are already grouped and should succeed or fail together. Use
the local queue for independent, concurrent callers that need separate replies.
These are not live provider costs or predictions of production latency.

## Tenant scheduler smoke run

At `07307ac6`, one local release run (`--example load -- 32`, PostgreSQL 17
in Docker, single unlimited tenant, 16 in-flight batches) finished 2,048 runs
and 6,144 transitions in 2.887 s: 2,128 transitions/s including simulated
waits and 7,903/s excluding the wait waves. Rust process CPU was 116.671 ms;
the committed transition ledger and tenant counter both totaled 2,090,751 ns.
Timer waves consumed 5.715 ms process CPU over 2.110 s wall time.

This exercises batch claims and accounting, not listener throughput, tenant
contention or live network calls. Process CPU excludes PostgreSQL and is not
the billable amount. This is a single smoke measurement, not a capacity target.

## Running the benchmark

Run on Unix with a **dedicated disposable PostgreSQL database** and no other
workers. The example checks for unfinished runs before starting, but claims
are global. Each invocation creates a unique synthetic tenant and leaves the
completed rows in place. Use a fresh database for comparisons.

```sh
RODER_DURABLE_LOAD_POSTGRES_URL=postgres://localhost/roder_load \
  cargo run -p roder-durable --example load -- 32
```

The optional batch size defaults to 1; use powers of two up to 64. The
example groups enqueue, claim and completion separately. Batches don't change
the agent count, the timer workload or the number of ledger entries.

The benchmark enqueues 2,048 turns, then processes three waves: simulated
inference requesting a tool (1 s), tool result (100 ms), and final inference
(1 s). Each wave claims all turns with 120-second leases, discards the
requests, and synchronizes **2,048 async timer futures** at a barrier. Only
leases (including decoded state for small checkpoints) are needed to resume.
The program submits completions after
all timers finish. It limits database operations to 16 in flight through
one five-connection pool. There are no live provider or tool calls.

The measured interval runs from enqueue through the last durable completion.
It includes real PostgreSQL claims, transcript replay, state transitions,
checkpoints and ledger writes. The example checks unique leases per wave,
tool dispatch and replay, then independently reads every status outside the
timed interval to verify revision 3, two inference rounds and final text.

## Checkpoint codec evaluation

```sh
cargo test --release -p roder-durable --lib codec_bench::compare_codecs -- --ignored --nocapture
```

Release build, macOS arm64, median of seven loops (50,000 idle iterations,
2,000 otherwise). Times are ns per operation including allocations and drop.
The test compares JSON strings, a typed Protobuf schema using `prost` with
conversion to/from `State`, and the stored Postcard format including its
version/routing byte. Each case verifies equality. Protobuf is test-only;
the measured conversion cost is specific to this implementation.

| State | Codec | Bytes | Encode ns | Decode ns |
| --- | --- | ---: | ---: | ---: |
| Idle | JSON | 60 | 43 | 117 |
| | Protobuf | 8 | 34 | 69 |
| | Postcard | 12 | 19 | 61 |
| 8 calls, 32 tools | JSON | 7,872 | 4,760 | 12,093 |
| | Protobuf | 6,248 | 1,026 | 2,050 |
| | Postcard | 6,171 | 475 | 1,520 |
| Completed | JSON | 16,481 | 8,902 | 22,201 |
| | Protobuf | 13,334 | 362 | 453 |
| | Postcard | 13,332 | 452 | 430 |
| Failed | JSON | 76 | 56 | 145 |
| | Protobuf | 17 | 49 | 100 |
| | Postcard | 21 | 21 | 72 |

Postcard decoded fastest here and uses the existing Rust types. Protobuf
gave the smallest idle checkpoint and faster completed-state encoding.
The larger fixtures contain many escaped quotes and newlines, so they favor
binary formats. Completed checkpoints are read for status, not on every claim.

Five alternating PostgreSQL release runs per build (JSON `70998af7` vs
binary, batch 32, fresh database per run) each finished 2,048 agents with
6,144 ledger rows. Final checkpoint bytes alone fell from 208,896 to 49,152;
this excludes requests, transcripts, index and database overhead. Median
Rust process CPU was 95.53 vs 91.10 ms, with overlapping ranges (90.96-100.41
vs 82.04-122.89 ms). Throughput was essentially unchanged at 2,426
transitions/s for both. These small mock turns do not establish an end-to-end
speedup. Checkpoint codecs remain outside customer CPU accounting.

## Transition-only meter: release comparison

Run `cargo run --release -p roder-durable --example load -- 32` with the
database variable above. Medians of three alternating before/after runs on
macOS arm64, local PostgreSQL 17 in Docker, fresh database per run. Each
run completed 6,144 transitions. The baseline is PR commit `5eada4e5`.

| Metric | Before | After |
| --- | ---: | ---: |
| Rust process CPU | 103.624 ms | 94.326 ms |
| Ledger CPU | 7.646 ms | 2.567 ms |
| Wall time | 2.541 s | 2.520 s |

The ledger **changes scope**: the earlier meter included decoding, encoding
and replay bookkeeping; the new one times only the synchronous state change.
The ledger decrease is not a measure of work eliminated. The Rust process
CPU medians were about 9% lower, but the ranges overlap (94.0-106.6 ms vs
93.6-98.9 ms). Do not extrapolate this small sample to production costs.

`process_user` and `process_system` come from two process-wide `getrusage`
snapshots for the benchmark only. Their sum approximates `process_cpu`,
not `customer_cpu`. Customer time includes both CPU modes inside the
transition and is a subset of total process CPU. Neither measure includes
the separate PostgreSQL server. Previous dev results below predate the scope
change; "kernel" there means the Rust execution kernel, not OS system time.

## PostgreSQL round-trip comparison

Medians of three alternating baseline, single-job and batch-32 dev runs
on macOS arm64 with PostgreSQL 17 in Docker and `pg_stat_statements` enabled.
Each run used a fresh database in the same container. Baseline was `cabd4305`
with phase timers. The time interval includes enqueue and simulated waits,
but not the final verification queries.

| Metric | Baseline | Single job | Batch of 32 |
| --- | ---: | ---: | ---: |
| Wall time | 7.329 s | 6.168 s | 2.726 s |
| Transitions/s | 838 | 996 | 2,254 |
| Rust process CPU | 3,241 ms | 2,449 ms | 392 ms |
| Metered kernel CPU | 51.4 ms | 80.6 ms | 74.1 ms |
| Process CPU minus kernel CPU | 3,190 ms | 2,366 ms | 318 ms |
| Store data statements | 28,672 | 14,336 | 448 |

Statement counts exclude health checks, initialization, verification and
transaction control. The batched run also has 192 BEGIN/COMMIT pairs.
Independent SQL checks found 2,048 completed runs and 6,144 ledger rows
per run. Kernel CPU increased despite lower overall CPU. The meter still
covers the same transition code; these results do not show a reduction in
customer-metered CPU. Measure optimized builds and real transcripts before
using the figures for pricing.

These are store measurements, not end-to-end worker measurements. No real
inference, remote execution, reservation or heartbeat is simulated. The
worker supports batched claims but commits external results individually.
The burst case uses the store's atomic batch completion API directly.

## Earlier single run (different session)

Dev profile, Rust 1.100.0, macOS arm64, PostgreSQL 17.12 in local Docker.

| Metric | Result |
| --- | ---: |
| Durable transitions | 6,144 |
| Wall time including enqueue | 14.627 s |
| Enqueue alone | 1.213 s |
| Throughput including waits | 420.0 transitions/s |
| Throughput excluding timer waves | 491.1 transitions/s |
| Combined timer waves, wall | 2.116 s |
| Combined timer waves, process CPU | 14.583 ms |
| Total Rust process CPU | 4.599 s |
| Committed kernel CPU | 87.347 ms |

PostgreSQL independently reported 2,048 distinct completed runs, 6,144
ledger rows and 87,346,918 kernel CPU nanoseconds for this tenant. Timer
waves overlap across agents; their process CPU includes timer setup and
wakeups. Kernel CPU covers only synchronous checkpoint decoding, advancing
and encoding. It is **not** total service CPU: the process also handles
SQL, replay, scheduling and synthetic events, and PostgreSQL runs separately.
This synchronized burst is not a steady-state throughput or cost estimate.
