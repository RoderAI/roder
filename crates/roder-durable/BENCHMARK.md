# Concurrent durable waits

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

Postcard decoded fastest of these three and uses the existing Rust types. Protobuf
gave the smallest idle checkpoint and faster completed-state encoding.
The larger fixtures contain many escaped quotes and newlines, so they favor
binary formats. Completed checkpoints are read for status, not on every claim.

### Checked rkyv reads

Separate macOS arm64 session, same command and fixtures, median of five
invocations of the seven-loop benchmark above. All timings in ns. rkyv
0.8.18 uses unaligned archives for database buffers, with validation on
every read. It shares the Protobuf wire structs and conversion costs, not
the Protobuf encoding. Only Postcard includes the production routing byte.

| State | Bytes Postcard / rkyv | Encode Postcard / rkyv | Owned decode Postcard / rkyv | rkyv checked peek |
| --- | ---: | ---: | ---: | ---: |
| Idle | 12 / 46 | 21 / 67 | 67 / 70 | 7 |
| 8 calls, 32 tools | 6,171 / 6,540 | 609 / 1,282 | 1,698 / 1,495 | 230 |
| Completed | 13,332 / 13,358 | 438 / 578 | 450 / 350 | 87 |
| Failed | 21 / 46 | 23 / 79 | 81 / 97 | 10 |

Peek validates the archive and borrows the first call's ID, name and
arguments (or returns None). It does **not** rebuild mutable `State`,
check tool permissions or read the completed text for display. For routing
alone Postcard already exposes the pending flag in byte zero.

Keep Postcard for mutable checkpoints: even on the tool fixture, saving
203 ns on owned decode costs 673 ns more on encode. The promising case
for rkyv is repeated read-only access to immutable data, not a format swap
on every transition. This test measures neither transcript replay nor
end-to-end service CPU, and codecs are outside the current customer meter.

### PostgreSQL: JSON vs Postcard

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
