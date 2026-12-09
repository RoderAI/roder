# Live paired A/B harness

A small harness for comparing two `roder` binaries against a live model on
five throwaway coding tasks, paired by (task, rep). It was built to test the
FreeHand changes (see `docs/freehand-learnings.md`) with real model calls: the
offline evals use a fake provider and cannot measure tokens, polling or
cache behaviour.

Stdlib Python only. Always run the scripts with `python3 -I`.

## Tasks

Each task is a directory under `tasks/` with `task.json` (prompts, per-turn
wall-clock cap, check settings), `repo/` (the fixture, copied and committed
as a fresh git repo per trial), `check/` (hidden unit tests run against the
result) and `solution/` (a reference fix, used only by `selftest.py`).

| Task | Exercises | Turn cap |
| --- | --- | ---: |
| `bugfix` | ordinary bug fix guided by failing unit tests (cheapest; smoke test) | 480 s |
| `slow-ci` | `./ci.sh` runs about 45 s before reporting: command early return, yield and polling | 720 s |
| `noisy-log` | suite prints ~3,000 lines (~170 KB); the failure details are only at the end: truncation, spill, tail | 480 s |
| `two-turn` | `roder exec`, then `roder exec resume THREAD_ID`: cross-turn prompt-cache prefix | 420 s per turn |
| `refactor` | extract a duplicated helper into a new module across four files | 480 s |

The harder round-3 set lives under `tasks/hard/` (task names `hard/<name>`).
These are longer single turns with more tokens per run, and two of them are
built to produce tool-failure streaks:

| Task | Exercises | Turn cap |
| --- | --- | ---: |
| `hard/settle-logs` | a ~5,000-line (~290 KB) replay log plus a 29,000-line debug log; two independent root causes, one decisive line buried mid-log | 600 s |
| `hard/broken-toolchain` | every documented command fails (pinned interpreter, unreachable vendor mirror, missing vendored module and formatter); the generator has to be made to work without them, plus two package bugs | 600 s |
| `hard/cascade-ci` | a staged fail-fast CI (~55 s and ~1,500 lines of build noise when it passes) hiding three bugs in different stages | 900 s |
| `hard/wide-migration` | migrate 120 collectors in 40 generated modules (five call shapes, a legacy unit table) to a new decorator API | 900 s |
| `hard/three-turn` | three turns with requirements that build on each other (plan, then cycles and critical path, then a CLI); checked after every turn | 480 s per turn |

Hard tasks may use a deterministic `generator` (writes the bulk of the
fixture), a `solution_script` (reference fix, self-test only),
`hidden_pattern` and, for multi-turn tasks, `hidden_pattern_by_turn` (the
hidden tests run after turn k).

The round-4 set lives under `tasks/r4/` (task names `r4/<name>`). Rounds 2
and 3 passed every run in every arm and never compacted, so these tasks are
built to fail some of the time and to outgrow a reduced context window
(see "Reduced window" below):

| Task | Exercises | Turn cap |
| --- | --- | ---: |
| `r4/stage-recall` | six pipeline stages each hide a bug; a slow fail-fast verifier reveals them one at a time, and the final report needs the record and incident code printed when each stage first failed, which is gone once the stage is fixed. Four documented rules are not covered by the sample data | 900 s |
| `r4/spec-edge` | implement a version/constraint dialect from a spec that deviates from semver and npm in documented ways; the hidden suite has 123 constraint cases plus ordering and error cases, the visible tests only the basics | 600 s |
| `r4/tight-migration` | 270 collectors in 90 modules, eight call shapes, under a cap that only a codemod written without detours meets (the smoke run took 122 s) | 210 s |
| `r4/opaque-tool` | a packed vendor tool that has to be used (its output is sealed) and fails six times in a row along the obvious path, each error naming the next option; meant to reach the five-consecutive-failure limit | 600 s |
| `r4/spec-recall` | three turns: design notes in the turn-1 prompt, an unrelated 90-module migration in turn 2 (enough to cross the reduced window), and a limiter in turn 3 that needs about twenty details from the turn-1 notes | 600 s per turn |

`r4/spec-recall` generates its metrics package with `r4/tight-migration`'s
generator, so the two task directories belong together.

A trial passes when the visible tests pass, the hidden tests pass, files the
prompt says not to touch are unchanged against the fixture commit, and (for
`refactor`) the structural check passes.

## Isolation and auth

Each trial gets its own folder under `--work-root` (default
`$TMPDIR/roder-live-ab/<arm>/<task>/rep<N>-<UTC stamp>/`) with `ws/` (the
fixture repo, used as cwd), `home/` (the trial's `HOME`), and `data/` (both
`RODER_CONFIG_DIR` and `RODER_DATA_DIR`: config, threads, events). Only a
fixed allowlist of environment variables is passed through, so the user's
`RODER_*` variables, API keys and `~/.roder` threads are untouched.

Auth uses the user's existing Codex sign-in: for the duration of a trial,
`data/auth` is a symlink to `~/.roder/auth`, which is where Roder's Codex
token store lives. Token refreshes therefore land in the real store, as in
normal use. The script never reads or copies the tokens, and removes the
symlink when the trial ends. Run trials one at a time.

The trial's `config.toml` is generated: `provider = "codex"`, `model =
"gpt-6.2-sol"`, `reasoning = "high"` (the user's defaults), analytics off,
bypass mode. `--config-head FILE` adds top-level keys (written before the
first table) and `--extra-config FILE` appends tables; both can be repeated.
Arms otherwise get identical config.

## Reduced window (round 4)

`configs/r4-head.toml` and `configs/r4-tables.toml` are given to every arm:

```toml
model_context_window = 24000
auto_compact_token_limit = 8000

[reliability]
continue_on_failure_limit = true
```

- Both window keys are read by the base binary (master `3c59f003`) and by
  later builds for the Codex provider with `gpt-*` models
  (`roder-core/src/context_window.rs`, `model_context_budgets`; the base
  commit has unit tests for exactly this). Compaction on Codex is the
  provider's native compaction in every build, so the local-compaction
  changes of round 3 are not what these runs exercise.
- The threshold is compared with Roder's chars/4 estimate of the transcript.
  The system prompt and tool schemas (about 9.2K provider tokens) are not
  counted, so 8000 corresponds to a provider-reported prompt of about 18K to
  19K tokens. A build that calibrates the estimate will compact earlier at
  the same setting; that is a treatment effect, not a config difference.
- The round-4 build does calibrate (docs/freehand-learnings.md, item 19): it
  compares the threshold with the provider-reported size of the whole
  request. 8000 is below the fixed 9.2K of instructions and tools, so a
  round-4 arm is expected to compact after its first response and then every
  5K tokens of growth, while base and round-3 arms first compact at a prompt
  of about 18K to 19K. A loopback capture shows this pattern (threshold
  4,500, first request 5,456: a compaction after request 1, then every four
  rounds). To compare builds at the same real prompt size, give round-4 arms
  a limit of about 18000 instead; to measure the default behaviour of each
  build, keep one setting and read the result as trigger timing.
- The values are small because the model is economical: the one live smoke
  run (`r4/tight-migration`, round-3 build, with 64000 / 32000) migrated all
  90 modules with one codemod in 122 s, peaked at a 21.6K-token prompt and a
  10.5K-token transcript estimate, and never compacted. 8000 is the highest
  setting that run would have crossed with work left to do.
- Observed in the round-4 A/B (45 runs, `results/live-ab-2026-12-09-r4-*`):
  every run compacted. Base first compacted at a prompt of 14K to 19K
  (median 17K) and 2.6 times per run; the round-4 arms compacted after their
  first response in all 30 runs, then at a median prompt of 14.4K, 4.8 times
  per run. All 45 runs passed. Compaction requests are not in the thread
  events: `exec_json.usage` in a record includes them, `input_tokens` and
  `calls[]` do not.
- A plain `roder exec` turn stops at five consecutive tool failures in every
  build. `continue_on_failure_limit = true` makes it continue, which is what
  lets the base continuation prompt and the round-2 failure notice fire.
- `configs/meter.toml` (`[context] meter = true`) is the extra config of the
  meter arm.

## Running

Self-test (offline, no model calls): every fixture must fail its check and
every reference solution must pass; for multi-turn tasks the solution state
after each turn must pass that turn's check and fail the next one.

```sh
python3 -I evals/live-ab/selftest.py          # all tasks; or: default | hard | r4
```

One trial:

```sh
python3 -I evals/live-ab/run.py --binary /path/to/roder --arm base --task bugfix --rep 1
```

Appends one JSON line to `evals/live-ab/results/results.jsonl` (gitignored;
change with `--results`) and prints a one-line summary. `--dry-run` builds the
fixture and runs the check without calling the model.

Raw records hold absolute paths and the host name. Only sanitized copies named
`results/live-ab-*` are committed: binary paths cut to `bin/<name>`, `run_dir`
made relative, `host` dropped. The 2026-12-08 run (`docs/freehand-learnings.md`,
"Live A/B") has a run file, a per-call usage file and the `analyze.py` report.

The full counterbalanced plan (5 tasks x 3 reps x 2 arms = 30 trials):

```sh
python3 -I evals/live-ab/schedule.py --arm base=/path/roder-base --arm new=/path/roder-new --reps 3 > plan.sh
sh -e plan.sh   # sequential; or run the lines one at a time
```

Three arms (round 3): with more than two arms, the arms of one (task, rep)
run back to back in a rotated order, a Latin square per task, so over three
reps each arm goes first once per task. `--arm-args` adds run.py arguments
for one arm:

```sh
printf '[context]\nmeter = true\n' > meter.toml
python3 -I evals/live-ab/schedule.py --set hard --reps 3 \
  --arm base=/path/roder-base --arm new=/path/roder-new --arm meter=/path/roder-new \
  --arm-args "meter=--extra-config meter.toml" > plan.sh
```

The round-4 plan (5 tasks x 3 reps x 3 arms = 45 trials, every arm with the
reduced window):

```sh
L=evals/live-ab
python3 -I $L/schedule.py --set r4 --reps 3 \
  --arm base=/path/roder-base --arm new=/path/roder-r4 --arm meter=/path/roder-r4 \
  --arm-args "meter=--extra-config $L/configs/meter.toml" \
  --extra "--config-head $L/configs/r4-head.toml --extra-config $L/configs/r4-tables.toml" > plan.sh
python3 -I $L/analyze_r4.py --arms base new meter --out report.md
```

`analyze_r4.py` takes any number of arms. For each pair it reports the pass
counts with Fisher's exact test and the exact sign test on discordant
(task, rep) pairs, then the numeric metrics with the paired permutation test,
passes per task, the pass rate split by whether the run compacted, and one
line per run (compactions and their turn, provider-reported prompt before
and after the first compaction, tool errors after it, longest failure
streak, failure notices).

Analysis (pairwise; run it once per comparison):

```sh
python3 -I evals/live-ab/analyze.py --baseline base --treatment new --out report.md
```

Per metric it prints per-arm mean +- SD, the mean paired difference
(treatment minus baseline) +- SD, the relative change of means, and a
two-sided paired sign-flip permutation p-value (exact for up to 16 pairs,
else 10,000 resamples with a fixed seed). It also prints per-task means, the
tool mix per run, and the trials that timed out or failed to exec. When a
(arm, task, rep) was run more than once the latest record wins.

## Cache diagnostics

`run.py --wire-log` writes the Responses traffic of a trial to
`<run_dir>/wire.jsonl`. `wire_lag.py` reads those logs and prints, per
consecutive pair of requests on a thread, how much of the previous request the
provider did not serve from its prompt cache:

```sh
python3 -I evals/live-ab/wire_lag.py [-v] RUNS/new/bugfix/*/wire.jsonl
```

`fake_codex_backend.py` records the shape of what a Codex client sends
(header names, body fields, `client_metadata` keys; no credential values)
without a model call. It is how the Codex CLI's requests were compared with
Roder's:

```sh
python3 -I evals/live-ab/fake_codex_backend.py 18431 capture.jsonl &
codex exec --ephemeral --skip-git-repo-check \
  -c openai_base_url='"http://127.0.0.1:18431/backend-api/codex"' "say hi" </dev/null
```

## What a record holds

Extracted from `data/threads/*/events.jsonl` (all threads, so subagents count)
and cross-checked against the `turn.completed` usage in `roder exec --json`
output (`exec_json`):

- `pass`, `check` (per part), `turn_checks` (check after each non-final turn)
- `wall_s` and per-turn `turns[]` (exit code, timed out, wall time)
- `model_calls` (one per `InferenceStarted`; usage is the last `Usage` event
  of each call, since streams repeat it)
- `input_tokens`, `cached_input_tokens`, `uncached_input_tokens`,
  `cache_share`, `output_tokens`, `peak_prompt_tokens`
- `tool_calls`, `tool_calls_by_name`, `exec_command_calls`, `shell_calls`,
  `write_stdin_calls`, `poll_calls` (empty-input `write_stdin` /
  `unified_exec`), `results_still_running` (results reporting
  `Status: running`), `results_timeout`, `yield_time_ms_median`,
  `tool_reported_wall_s`, `tool_result_chars_total` / `_max`
- `compactions`, `retries`, `threads`
- `compaction_events[]` (turn, strategy, estimated tokens and items before
  and after, model calls before it, and the provider-reported prompt of the
  calls on either side), `compaction_skips` and `compaction_thresholds_seen`
  (from skip events, when the build records them),
  `post_compaction_tool_results` / `post_compaction_tool_errors`,
  `max_consecutive_tool_errors`
- `config_overrides`: the names of the `--config-head` / `--extra-config` files
- `tool_errors` (tool results with `is_error`), `reliability_limits`,
  `failure_continuations` (`ReliabilityLimitRecorded` events that continued
  the turn), `failure_notice_messages` (the round-2 `[tool failures]` notice,
  or base's prescriptive continuation prompt)
- `calls[]`: per-call prompt, cached and completion tokens, with turn and
  whether the call was on the main thread (for the cache-lag analysis)
- `per_turn[]` for the main thread: calls, tokens, and the first call's
  cached share (the cross-turn cache metric for `two-turn`)
- `diff` (files and lines changed), binary path, sha256 and version, model,
  reasoning, config hash

## Caveats

- Both arms must use the same cargo profile. The base binary for the FreeHand
  comparison was built with `--release`.
- Live runs are noisy: 3 reps per task gives 15 pairs per comparison, enough
  for large effects on tokens and polling, not for small pass-rate changes.
- Reasoning tokens are not reported separately by the Codex backend
  (`reasoning_output_tokens` was 0 in the smoke run); `output_tokens` is what
  the provider reported as completion tokens.
- The `slow-ci` check runs the tests directly rather than `./ci.sh`, so
  checking takes seconds; the agent is asked to run `./ci.sh` itself.
