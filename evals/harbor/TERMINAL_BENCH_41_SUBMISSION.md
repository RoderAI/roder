# Terminal-Bench 4.1 (`4.1.0`) Auto Mode & Official Leaderboard Guide

This guide covers reproducing Roder CLI's Terminal-Bench 4.1 (`4.1.0`) runs in task-aware `--model auto` mode (`Claude Fable 5.2` + `GPT-6.2 Astra`, `xhigh`) and submitting CI-compliant runs to the official `harbor-framework/terminal-bench` (`--leaderboard 4-1-0`) leaderboard.

## 1. Build the Portable Linux Binary (`GLIBC <= 2.31`)

Build `evals/harbor/artifacts/roder-linux-amd64` inside the `ubuntu:20.04` builder container so it runs cleanly on older task images without falling back to in-sandbox compilation:

```sh
RODER_HARBOR_BUILDER_PLATFORMS=linux/amd64 ./evals/harbor/build-prebuilt-roder.sh
./evals/harbor/artifacts/roder-linux-amd64 --version
```

## 2. Prepare Parallel-Safe Credentials

Generate an access-only Codex auth file (`refresh: ""`) so parallel sandboxes never rotate the shared refresh token:

```sh
./evals/harbor/make-codex-access-only.sh
```

The checked-in configs resolve `"auth_file": "evals/harbor/artifacts/codex-access-only.json"` relative to the repository root so no machine-specific home paths leak into public Harbor Hub job configs. Ensure `~/.claude/.credentials.json` (or `ANTHROPIC_API_KEY` / `CLAUDE_CODE_OAUTH_TOKEN`) is fresh before launching multi-hour jobs.

## 3. Run CPU-Only Terminal-Bench 4.1 Locally or on Blaxel

```sh
# Blaxel Cloud (non-compose CPU tasks)
PYTHONPATH="$(pwd)/evals/harbor" harbor run -c evals/harbor/tbench-41-cpu-blaxel-auto-xhigh.json

# Local Docker (multi-container Docker Compose + oversized single-container tasks)
PYTHONPATH="$(pwd)/evals/harbor" harbor run -c evals/harbor/tbench-41-cpu-docker-auto-xhigh.json
```

Each completed trial exports an ATIF-v1.8 `agent/trajectory.json` validated against Harbor's `Trajectory` schema and populates `AgentContext` token and model-usage totals.

## 4. Official `harbor-framework/terminal-bench` (`4-1-0`) Leaderboard Submission

The official CI validator (`leaderboard/src/leaderboard/ci/static_analysis.py`) requires:

- `terminal-bench/terminal-bench@4.1.0` (all 66 tasks including the 3 GPU tasks) with `n_samples >= 5` (`330` trials)
- `timeout_multiplier: 1.0` and zero timeout/setup/build/resource overrides or multipliers
- `agents[0].name == "roder-cli"`, `agents[0].model_name == "auto"`, and `agents[0].kwargs.reasoning_effort == "xhigh"`
- ATIF-v1.8 `trajectory.json` on every rewarded trial (automatically written by `RoderCli.populate_context_post_run`)
- Public Harbor Hub job upload (`--upload`)

Run and submit:

```sh
# 1. Authenticate Harbor Hub (interactive browser OAuth)
harbor auth login

# 2. Launch the 66-task × 5-sample zero-multiplier official job on Modal (GPU-capable)
PYTHONPATH="$(pwd)/evals/harbor" harbor run \
  -c evals/harbor/tbench-41-official-leaderboard-auto-xhigh.json \
  --upload

# 3. From a clone/fork of harbor-framework/terminal-bench/leaderboard/
uv run lb submit --leaderboard 4-1-0 https://hub.harborframework.com/jobs/<job-uuid>
```
