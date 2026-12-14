# PostgreSQL vs S3 payloads

**Keep active windows in PostgreSQL for this workload.** For closed runs,
see the [single-object archive comparison](#single-object-archive).

## Reproduce

Use an empty, disposable PostgreSQL database and private, disposable bucket.
The benchmark runs migrations, claims globally and leaves rows and objects
behind. It uploads repeated excerpts from this crate's Rust source. Set
`RODER_DURABLE_LOAD_POSTGRES_URL`, `RODER_DURABLE_LOAD_BUCKET` and the
`AmazonS3Builder::from_env()` client settings. For local MinIO use a loopback
`AWS_ENDPOINT`, `AWS_ALLOW_HTTP=true`, a region and test credentials.

```sh
cargo run --release --locked -p roder-durable --features s3 --example storage -- 100 > storage.csv
python3 crates/roder-durable/examples/storage_cost.py < storage.csv
python3 crates/roder-durable/examples/storage_cost.py --months 3 < storage.csv
```

The argument is measured pairs per size. The harness alternates backend
order and excludes one warmup pair per size. Each pair uses the same seeded
text and call IDs. Half of the nominal bytes are in the initial message and
one quarter in each of two tool results. Sizes are not token counts. A
fixture-specific guard allows the expected five transcript items, bypassing
the default byte limit. No live inference or tool execution.

## Local release measurements

These measurements predate the v2 upload journal. New object writes
also register their unique keys in PostgreSQL. The measured HTTP request
pattern is unchanged, but remeasure SQL counts, pointer sizes and timings
before using these historical figures for capacity planning.

macOS arm64, PostgreSQL 17.12 and MinIO in local Docker over loopback,
one turn at a time, warm clients. 100 measured pairs per size, 1,200 timed
turns. PostgreSQL independently recorded 1,212 finished runs and 6,060
transitions including warmups. Values are **inline / S3**. Resume measures
the last inference claim including full replay, before reservation. CPU is
mean Rust process CPU from enqueue through final commit, excluding fixture
generation, verification SQL and the database and object server processes.
Wall covers that same turn. Timings are not AWS latency or a capacity test.

| Text | Resume p50 ms | Resume p95 ms | CPU ms | Wall ms |
| --- | ---: | ---: | ---: | ---: |
| 32 KiB | 0.89 / 2.33 | 1.21 / 3.31 | 1.60 / 4.17 | 14.19 / 32.61 |
| 128 KiB | 1.34 / 2.94 | 2.78 / 3.79 | 2.42 / 5.63 | 17.64 / 38.24 |
| 512 KiB | 2.32 / 3.78 | 3.73 / 5.26 | 4.54 / 9.11 | 25.21 / 44.23 |
| 1 MiB | 3.51 / 4.88 | 4.73 / 6.48 | 6.37 / 11.67 | 36.43 / 48.35 |
| 2 MiB | 6.17 / 6.70 | 9.90 / 11.73 | 7.90 / 14.52 | 68.85 / 80.01 |
| 3 MiB | 7.93 / 7.56 | 11.83 / 11.26 | 8.72 / 15.51 | 91.27 / 90.13 |

At 3 MiB the small latency difference reversed in a preliminary 50-pair
run (6.97 / 7.02 ms median). Do not infer a latency crossover. The mean
customer-metered kernel CPU across groups ranged from 7.16 to 10.15 **us**
per turn; it does not include storage or replay.

`pg_stat_statements` recorded 16 workload statements per turn in either
mode: enqueue, five claims, five reservations and five commits. HTTP
instrumentation recorded **12 PUTs and 14 GETs** per S3 turn. At 1 MiB
this sent 1,083,184 and received 2,437,049 object body bytes. These counts
exclude HTTP headers, SQL protocol traffic and verification queries.

## Storage and request model

Illustrative US East (N. Virginia) prices checked December 14, 2026 against
the AWS regional public price files for
[RDS](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonRDS/current/us-east-1/index.json)
and [S3](https://pricing.us-east-1.amazonaws.com/offers/v1.0/aws/AmazonS3/current/us-east-1/index.json).
Single-AZ PostgreSQL gp3 (`KYVYY29G957PKY3B`) $0.115 per GB-month;
S3 Standard first tier (`WP9ANXZGBYYSGJEA`) $0.023 per GB-month,
PUT (`E9YHNFENF4XQBZR6`) $0.005 and GET (`ZWQ6Q48CRJXX4FXE`) $0.0004 per
1,000. Override with `--pg`, `--s3`, `--put`, `--get`. One GB modeled as
2^30 bytes. Requests alone cost $65.60 per million turns in the S3 mode.

| Text | Inline PG bytes | S3 uploaded bytes | Inline USD / 1M turns, 1 mo | S3 + PG USD / 1M turns, 1 mo | S3 break-even months |
| --- | ---: | ---: | ---: | ---: | ---: |
| 32 KiB | 13,740 | 35,133 | 1.47 | 66.41 | 98.88 |
| 128 KiB | 48,536 | 136,434 | 5.20 | 68.58 | 29.55 |
| 512 KiB | 188,615 | 542,118 | 20.20 | 77.27 | 7.69 |
| 1 MiB | 375,791 | 1,083,184 | 40.25 | 88.86 | 3.86 |
| 2 MiB | 749,405 | 2,164,939 | 80.26 | 112.03 | 1.94 |
| 3 MiB | 1,123,128 | 3,246,774 | 120.29 | 135.20 | 1.29 |

The calculator uses `pg_column_size` for request, final checkpoint and
all transcript deltas (519 PG bytes for references in S3 mode). PostgreSQL
compresses this repetitive source well. High-entropy tool outputs may shift
break-even earlier. S3 counts all uploads as retained, without deduplication
or garbage collection. Break-even is one-time request cost divided by
monthly payload storage savings, assuming no subsequent reads.

These are marginal payload estimates, not bills. RDS charges provisioned
capacity, so offloading bytes may save nothing until a capacity change.
No compute, WAL, indexes, table overhead, replicas, backup, network, KMS,
additional fetches, failed attempts or database capacity minimums included.

## Single-object archive

Use the same disposable services and environment as above. This mode
executes the five transitions in PostgreSQL, then archives one closed run
and separately retrieves it. No object operations occur during dispatch.

```sh
cargo run --release --locked -p roder-durable --features s3 --example storage -- 30 archive > archive.csv
python3 crates/roder-durable/examples/storage_cost.py < archive.csv
python3 crates/roder-durable/examples/storage_cost.py --months 3 --fetches 0.1 < archive.csv
```

Same local release setup. Two fixtures: repeated Rust source as above,
and generated log lines with changing offsets, span IDs, timing and row
counts. Each triplet uses the same content with rotating codec order.
30 measured trials per size, fixture and codec; 1,080 timed runs plus
36 warmups. PostgreSQL confirmed 1,116 distinct references and 5,580
revisions. The HTTP counters checked one PUT and one explicit GET with
matching body lengths for each run. Retrieval checks the transcript,
tool result and terminal state. Active execution, validation SQL and
fixture generation are outside the archive and fetch timers.

**1 MiB trace text, 30 trials per codec.** CPU is mean Rust process time,
including serialization, checksumming and client I/O, not pure codec time.
Wall times are medians. CPU excludes PostgreSQL and MinIO server work.

| Postcard envelope | Mean object bytes | Archive CPU ms | Fetch CPU ms | Archive wall ms | Fetch wall ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Raw | 1,058,530 | 2.63 | 1.69 | 10.08 | 2.28 |
| Zstd 1 | 203,509 | 4.01 | 1.77 | 10.02 | 2.21 |
| Zstd 3 | 224,250 | 5.16 | 1.64 | 11.29 | 2.16 |

Level 1 cut trace uploads by 80.77% at 1 MiB for 1.37 ms more average
archive CPU than raw. On repeated source at 1 MiB, raw / level 1 / level 3
averaged 1,083,137 / 29,434 / 14,263 bytes. Do not extrapolate source
compression to unique conversations. Pick level 1 for the trace workload;
level 3 gave smaller objects on repeated source.

**Trace fixture, USD per million closed runs retained for one month**,
using the assumptions above and one lifetime fetch per run. Includes
remaining PostgreSQL payload bytes, object storage, one PUT and one GET
($5.40 per million for requests); excludes compute and capacity overhead.
`--fetches` models average lifetime reads per archive, not reads per month.

| Text | Keep inline | Raw archive | Zstd 1 | Zstd 3 |
| --- | ---: | ---: | ---: | ---: |
| 32 KiB | 1.36 | 6.15 | 5.57 | 5.57 |
| 128 KiB | 4.95 | 8.27 | 5.99 | 6.06 |
| 512 KiB | 19.24 | 16.76 | 7.62 | 7.81 |
| 1 MiB | 38.23 | 28.09 | 9.77 | 10.22 |
| 2 MiB | 76.18 | 50.73 | 14.07 | 15.06 |
| 3 MiB | 113.97 | 73.38 | 18.34 | 19.89 |

At one month, level 1 beat inline storage at 512 KiB and above, not at
128 KiB or below. The actual crossover depends on data, reads, retained
checkpoint size and whether PostgreSQL capacity can be reduced. No fixed
threshold is enforced.
