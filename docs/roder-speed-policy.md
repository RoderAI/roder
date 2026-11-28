# Roder Speed Policy

Roder's speed policy reduces wall-clock time in eval runs without hiding verification quality. It applies only under the `eval` runtime profile. It records the current turn phase, applies the lowest useful reasoning budget for that phase, and carries turn deadline information into eval traces and reports.

The orientation phase ends at the first assistant reply or tool call; later phases are execution, verification, and recovery.

## Running Speed Evals

Run the canonical offline speed suite with speed policy enabled:

```sh
RODER_EVAL_OUTPUT_DIR=/tmp/roder-evals cargo run -p roder -- eval run evals/fixtures/speed --offline --speed-policy on
```

Run baseline and speed policy in one report:

```sh
RODER_EVAL_OUTPUT_DIR=/tmp/roder-evals-speed-both cargo run -p roder -- eval run evals/fixtures/speed --offline --speed-policy both
```

The generated `eval-report.md` includes:

- wall time
- model-call count
- tool-call count
- child-task count
- remaining turn deadline
- pass/fail outcome
- baseline-vs-speed comparison rows when `--speed-policy both` is used

## Tuning Thresholds

Tune speed policy in config and eval inputs before changing defaults in code:

```toml
[speed_policy]
enabled = true
orientation_reasoning = "high"
execution_reasoning = "low"
verification_reasoning = "high"
recovery_reasoning = "medium"
eval_deadline_seconds = 600
```

These are the only `[speed_policy]` keys. Each `*_reasoning` value is optional; an unset phase keeps the turn's configured reasoning effort.

Use lower execution reasoning only after the orientation call has enough context to choose the right path. Raise `orientation_reasoning` when eval reports show early wrong-file reads or verifier regressions. Subagent fanout is bounded by the agent and swarm settings, not by the speed policy.

Use `--speed-policy both` after every threshold change. A candidate threshold is not ready to become a default unless speed rows improve or match wall time and the comparison quality column still matches the baseline outcome for every required fixture.
