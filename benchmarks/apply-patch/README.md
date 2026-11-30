# `apply_patch` parity and benchmark

## Disk-backed worktrees

Build the first-party Codex standalone binary from the local checkout, then
run the filesystem benchmark. Set `--work-dir` to a directory on the disk you
want to measure; the default is this workspace's `target` directory.

```sh
CODEX_TARGET="$HOME/w/codex/codex-rs/target"
(cd "$HOME/w/codex/codex-rs" && cargo build --locked --release \
  --target-dir "$CODEX_TARGET" -p codex-apply-patch --bin apply_patch)
python3 benchmarks/apply-patch/run_fs.py \
  --codex-bin "$CODEX_TARGET/release/apply_patch" --corpus-ref 63268fb9
python3 benchmarks/apply-patch/run_fs.py \
  --codex-bin "$CODEX_TARGET/release/apply_patch" --corpus-ref 63268fb9 \
  --roder-bin target/apply-patch-fs/release/roder-apply-patch-fs --evict-inputs
```

`run_fs.py` builds a small release driver that calls Roder's registered
`apply_patch` tool with a local workspace handle. The tool includes Roder's
structured review and rollback data. The driver also runs the same workspace
executor with just the summary, to show the cost without that reporting.
Codex runs its real standalone binary on the same input, not an extracted
matcher. The standalone Codex command does not produce Roder's review data;
the comparison does not measure the full Codex agent handler or either TUI.

Each sample starts a fresh subprocess, feeds the patch through stdin, and
uses a fresh disk-backed directory. Timing covers process startup, patch
application, and result construction/capture. Setup, deletion of the sample
directory, and verification of every output file and path are outside the
timer. Writes use each tool's normal buffered semantics; the timer does not
wait for durable persistence. `--evict-inputs` syncs each input before
advising the kernel to evict its cached contents. This does not evict
metadata or executable pages or clear device caches.

### Disk results

Codex `065e18b04021008e2e7d504db8dc50275f589f73` (same `apply-patch` sources as
`8cae463a69`), Rust 1.99.1, Ryzen 7 8745HS, Btrfs on NVMe with zstd
compression. Each cell is median / p90 in milliseconds over 21 samples;
all 630 timed runs produced the expected paths and bytes.

| Cache | Workload | Codex CLI | Roder tool | Roder executor only |
| --- | --- | ---: | ---: | ---: |
| Warm | 1 Rust source | 1.82 / 1.94 | 1.55 / 1.71 | 1.30 / 1.42 |
| Warm | 40 Rust sources | 10.47 / 10.98 | 10.56 / 11.04 | 8.13 / 8.54 |
| Warm | 100k LF lines | 25.01 / 26.60 | 22.30 / 23.01 | 12.98 / 13.72 |
| Warm | 100k CRLF lines | 25.15 / 25.95 | 19.36 / 20.22 | 13.90 / 14.59 |
| Warm | 10 adds, 10 moves, 10 deletes | 5.57 / 5.92 | 7.67 / 8.24 | 3.84 / 4.32 |
| Inputs evicted | 1 Rust source | 2.37 / 2.48 | 2.27 / 2.36 | 2.20 / 2.29 |
| Inputs evicted | 40 Rust sources | 15.41 / 44.06 | 15.08 / 29.32 | 12.75 / 30.23 |
| Inputs evicted | 100k LF lines | 28.50 / 31.35 | 25.99 / 28.45 | 16.86 / 19.72 |
| Inputs evicted | 100k CRLF lines | 30.30 / 37.62 | 25.03 / 29.88 | 18.40 / 22.89 |
| Inputs evicted | 10 adds, 10 moves, 10 deletes | 18.08 / 45.69 | 19.69 / 45.47 | 17.20 / 45.23 |

The full Roder tool is near parity on the 40-file patch and faster on the
large updates, but slower on the mixed patch. The executor-only run is
faster on that mixed patch too, pointing to result construction as an
optimization target rather than the matcher or filesystem executor.

### Disk tuning pass

The paired comparison below uses the same Codex binary and workload. It
rotates the pre-tuning Roder release driver, tuned tool, executor-only mode,
and Codex through the same 48 warm-cache trials per workload and variant.
Pass `--baseline-roder-bin /path/to/saved/roder-apply-patch-fs --samples 48`
to add a saved driver to the comparison.

| Workload | Before median / p90 (ms) | Tuned median / p90 (ms) | Codex median / p90 (ms) |
| --- | ---: | ---: | ---: |
| 1 Rust source | 1.57 / 1.76 | 1.59 / 1.82 | 1.92 / 2.24 |
| 40 Rust sources | 10.22 / 10.67 | 9.45 / 10.27 | 9.98 / 10.78 |
| 100k LF lines | 22.11 / 22.70 | 19.54 / 20.56 | 25.07 / 25.83 |
| 100k CRLF lines | 19.35 / 20.25 | 16.42 / 17.39 | 25.22 / 26.64 |
| 10 adds, 10 moves, 10 deletes | 7.92 / 8.49 | 7.35 / 7.96 | 5.72 / 6.16 |

The tuning pass matches only during preflight, avoids speculative copies
on successful moves, and creates only preview rows the tool will return.
It preserves the existing row cap and full rollback text. The mixed patch
still shows a gap between Roder's full local tool (7.35 ms) and its
executor-only mode (3.65 ms, both medians).

The 12-sample evicted-input rerun also improved the large updates: LF
24.35 to 22.50 ms and CRLF 22.60 to 18.76 ms. The mixed patch went from
10.58 to 10.06 ms (Codex: 8.38 ms), with noisier tails than the warm run.
All 1,200 timed runs across both cache modes verified output paths and bytes.

### Filesystem executor vs. Codex CLI

To compare the filesystem executor directly, pass `--executor-only` to
`run_fs.py`. This times Roder's actual workspace preflight, file edits, and
delta capture, plus process startup and the printed summary. It excludes
Roder's tool-level review conversion, which the Codex standalone CLI does
not perform. For a paired before/after comparison, also pass
`--baseline-roder-bin` with a saved release driver.

On the same NVMe-backed Btrfs filesystem and pinned Rust source corpus,
the final executor beat the first-party CLI on all five workloads at both
the median and p90. The warm run used 48 trials per variant and workload;
the input-evicted run used 24. All 1,080 timed runs verified output paths
and bytes, including the paired pre-path-optimization Roder baseline.

| Workload | Warm Codex (ms) | Warm Roder (ms) | Evicted Codex (ms) | Evicted Roder (ms) |
| --- | ---: | ---: | ---: | ---: |
| 1 Rust source | 1.81 / 1.99 | 1.33 / 1.44 | 2.12 / 2.27 | 1.54 / 1.70 |
| 40 Rust sources | 9.69 / 10.70 | 7.40 / 7.99 | 14.88 / 22.07 | 12.14 / 13.04 |
| 100k LF lines | 25.32 / 25.84 | 11.58 / 12.19 | 26.17 / 31.16 | 14.57 / 16.09 |
| 100k CRLF lines | 25.46 / 26.03 | 12.36 / 13.02 | 26.18 / 27.50 | 14.79 / 15.66 |
| 10 adds, 10 moves, 10 deletes | 5.68 / 6.14 | 3.67 / 4.07 | 8.72 / 13.23 | 6.31 / 6.97 |

Each cell is median / p90. Median speedups were 1.31x-2.19x warm and
1.23x-1.80x with inputs evicted. Reusing the canonical workspace root and
skipping a redundant metadata lookup for existing paths produced a small
40-file improvement (7.61 to 7.40 ms warm; 12.49 to 12.14 ms evicted).
The larger lead versus Codex comes from the combined engine and executor
optimizations. This is evidence for these local workloads and cache modes,
not a claim about every filesystem or the full Roder tool result.

```sh
python3 benchmarks/apply-patch/run_fs.py --codex-bin "$CODEX_TARGET/release/apply_patch" \
  --corpus-ref 63268fb9 --executor-only --samples 48
python3 benchmarks/apply-patch/run_fs.py --codex-bin "$CODEX_TARGET/release/apply_patch" \
  --roder-bin target/apply-patch-fs/release/roder-apply-patch-fs \
  --corpus-ref 63268fb9 --executor-only --samples 24 --evict-inputs
```

## In-memory engine and parity checks

From the Roder workspace root, using Python 3.12+ and the workspace Rust toolchain:

```sh
python3 benchmarks/apply-patch/run.py --codex ~/w/codex --codex-ref 8cae463a69
python3 benchmarks/apply-patch/run.py --codex ~/w/codex --codex-ref 8cae463a69 --check-only
```

Without `--codex-ref`, the script uses the checkout's committed `HEAD`. To
compare a different Roder checkout, pass `--roder /path/to/roder`. Set
`APPLY_PATCH_AUDIT_TARGET_DIR` to override the Cargo build directory.

### Comparison scope

- The harness archives the selected Codex commit. It compiles the Codex
  parser, streaming parser, matcher, text-file model, and replacement
  computation next to the actual `roder-edit-core` library. The adapter
  removes unrelated path/CLI dependencies and provides the same input and
  output boundary for both engines. It does not implement the reference
  matching algorithm separately.
- It compares parsed hunks, normalized text, environment IDs, and parser
  errors. It compares the bytes or error text of 3,744 combinations of
  ordered updates, EOF anchors, empty/context-only lines, punctuation,
  whitespace, and line endings.
- It runs Roder's local workspace executor against the 25 published Codex
  filesystem scenario snapshots. 24 match; the partial-success fixture
  intentionally differs. The standalone Codex implementation leaves an
  earlier add on disk when a later update fails, while Roder preflights
  the update and writes neither. Roder can still report partial changes
  on failures that occur after preflight.
- The provider Lark asset matches the pinned Codex asset. Roder retains its
  workspace path policy, duplicate-source checks, and runner routing;
  parsing an `Environment ID` does not enable selecting a different
  environment through this tool. These are not claims of standalone CLI
  or tool-protocol interchangeability.

### Example results

Codex `8cae463a69aced7705440acaaa9c9cba2d36e056`, Rust 1.99.1, Linux x86_64,
AMD Ryzen 7 8745HS. Median of seven alternating, warmed release batches;
each batch is elapsed time divided by iteration count. Update timings start
with parsed hunks and source text already in memory. Timings exclude file I/O,
workspace preflight, runner transport, result diffing, and process startup.

| Workload | Codex (us/op) | Roder (us/op) | Speedup |
| --- | ---: | ---: | ---: |
| Parse small update | 0.60 | 0.29 | 2.04x |
| Parse 10,000 added lines | 1,058.73 | 427.78 | 2.47x |
| Update 3 lines | 0.18 | 0.06 | 2.87x |
| Update 100,000 LF lines | 6,599.62 | 695.64 | 9.49x |
| Update 100,000 CRLF lines | 6,433.82 | 1,219.88 | 5.27x |
| Unicode fallback after 100,000 lines | 21,139.04 | 2,423.91 | 8.72x |
| No match after 100,000 lines | 19,112.00 | 2,339.06 | 8.17x |
| Update 1,000 ordered chunks | 514.10 | 67.25 | 7.64x |

Before the optimization, Roder was within about 10% of Codex on these
workloads. This is a local microbenchmark, not an end-to-end latency claim.
