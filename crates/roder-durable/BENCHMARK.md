# Concurrent durable waits

Run on Unix with a **dedicated disposable PostgreSQL database** and no other
workers. The example checks for unfinished runs before starting, but claims
are global. Each invocation creates a unique synthetic tenant and leaves the
completed rows in place. Use a fresh database for comparisons.

```sh
RODER_DURABLE_LOAD_POSTGRES_URL=postgres://localhost/roder_load \
  cargo run -p roder-durable --example load
```

The benchmark enqueues 2,048 turns, then processes three waves: simulated
inference requesting a tool (1 s), tool result (100 ms), and final inference
(1 s). Each wave claims all turns with 120-second leases, discards the
requests, and synchronizes **2,048 async timer futures** at a barrier. Only
lease metadata is needed to resume. The program submits completions after
all timers finish. It limits database operations to 16 in flight through
one five-connection pool. There are no live provider or tool calls.

The measured interval runs from enqueue through the last durable completion.
It includes real PostgreSQL claims, transcript replay, state transitions,
checkpoints and ledger writes. The example checks unique leases per wave,
tool dispatch and replay, then independently reads every status outside the
timed interval to verify revision 3, two inference rounds and final text.

## One measured run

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
