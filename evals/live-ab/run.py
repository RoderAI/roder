"""Run ONE live A/B trial: build the task's fixture repo, drive `roder exec`
(plus `roder exec resume` for multi-turn tasks) against the Codex backend in an
isolated HOME / config / data dir, run the task's check, extract metrics, and
append one JSON line to the results file.

    python3 -I evals/live-ab/run.py --binary BIN --arm base --task bugfix --rep 1

Auth: the run's data dir gets `auth -> ~/.roder/auth` (a symlink), so Roder
reads and refreshes the user's existing Codex OAuth tokens in place. Tokens
are never read, copied or logged by this script. Run trials one at a time:
concurrent runs could race on a token refresh.
"""

import argparse
import datetime
import hashlib
import json
import os
import pathlib
import platform
import signal
import subprocess
import sys
import tempfile
import time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import extract  # noqa: E402
import fixtures  # noqa: E402

DEFAULT_RESULTS = HERE / "results" / "results.jsonl"
DEFAULT_WORK_ROOT = pathlib.Path(tempfile.gettempdir()) / "roder-live-ab"
DEFAULT_AUTH_DIR = pathlib.Path.home() / ".roder" / "auth"
# Inherited from the caller's environment; everything else is dropped so
# RODER_*, provider API keys and the user's HOME never leak into a trial.
_PASS_ENV = ("PATH", "USER", "LOGNAME", "SHELL", "LANG", "LC_ALL", "TMPDIR")


def parse_args():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--binary", required=True, type=pathlib.Path)
    p.add_argument("--arm", required=True, help="arm label, e.g. base or new")
    p.add_argument("--task", required=True, choices=fixtures.task_names("all"))
    p.add_argument("--rep", required=True, type=int)
    p.add_argument("--results", type=pathlib.Path, default=DEFAULT_RESULTS)
    p.add_argument("--work-root", type=pathlib.Path, default=DEFAULT_WORK_ROOT)
    p.add_argument("--auth-dir", type=pathlib.Path, default=DEFAULT_AUTH_DIR)
    p.add_argument("--provider", default="codex")
    p.add_argument("--model", default="gpt-6.2-sol")
    p.add_argument("--reasoning", default="high", help="matches the user's default config")
    p.add_argument("--profile", default=None, help="optional runtime profile (e.g. eval); default none")
    p.add_argument("--config-head", type=pathlib.Path, action="append", default=[],
                   help="TOML of top-level keys written before the first table (e.g. configs/r4-head.toml: "
                        "model_context_window, auto_compact_token_limit); repeatable")
    p.add_argument("--extra-config", type=pathlib.Path, action="append", default=[],
                   help="TOML tables appended to the run's config.toml (e.g. [context] meter = true); repeatable")
    p.add_argument("--timeout-scale", type=float, default=1.0, help="multiplies each turn's wall-clock cap")
    p.add_argument("--dry-run", action="store_true", help="fixture + check only; no model call")
    p.add_argument("--wire-log", action="store_true", help="dump Responses wire traffic to <run_dir>/wire.jsonl (RODER_RESPONSES_WIRE_LOG)")
    return p.parse_args()


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def write_config(data_dir, args):
    lines = [
        f'provider = "{args.provider}"',
        f'model = "{args.model}"',
        f'reasoning = "{args.reasoning}"',
        "process_extensions = []",
        *[path.read_text().strip() for path in args.config_head],
        "",
        "[analytics]",
        "enabled = false",
        "",
        "[policy_modes]",
        'default = "bypass"',
        "warn_on_bypass = false",
        "",
    ]
    text = "\n".join(lines)
    for path in args.extra_config:
        text += "\n" + path.read_text()
    (data_dir / "config.toml").write_text(text)
    return text


def run_turn(cmd, prompt, env, cwd, timeout, stdout_path, stderr_path):
    started = time.monotonic()
    with open(stdout_path, "wb") as out, open(stderr_path, "wb") as err:
        proc = subprocess.Popen(
            cmd, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=out, stderr=err, start_new_session=True
        )
        timed_out = False
        try:
            proc.communicate(prompt.encode(), timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            for sig, grace in ((signal.SIGTERM, 10), (signal.SIGKILL, 10)):
                try:
                    os.killpg(proc.pid, sig)
                except ProcessLookupError:
                    break
                try:
                    proc.wait(timeout=grace)
                    break
                except subprocess.TimeoutExpired:
                    continue
    return {
        "exit_code": proc.returncode,
        "timed_out": timed_out,
        "wall_s": round(time.monotonic() - started, 2),
    }


def thread_id_from(stdout_path):
    for line in pathlib.Path(stdout_path).read_text(errors="replace").splitlines():
        try:
            ev = json.loads(line)
        except ValueError:
            continue
        if ev.get("type") == "thread.started":
            return ev.get("thread_id")
    return None


def run_turns(args, binary, task, run_dir, workspace, base_sha, env):
    """Drive every turn of the task; stop early on a timeout or exec failure."""
    if args.dry_run:
        return [], None, [], []
    turns, thread_id, turn_checks = [], None, []
    stdout_files = []
    for index, prompt in enumerate(task["turns"], start=1):
        cmd = [str(binary), "exec"]
        if index > 1:
            if not thread_id:
                turns.append({"turn": index, "skipped": "no thread id from turn 1"})
                break
            cmd += ["resume", thread_id]
        cmd += ["--json", "--mode", "bypass", "--skip-git-repo-check",
                "--output-last-message", str(run_dir / f"turn{index}.last.txt")]
        if args.profile:
            cmd += ["--profile", args.profile]
        cmd.append("-")
        stdout_path = run_dir / f"turn{index}.stdout.jsonl"
        stdout_files.append(stdout_path)
        timeout = task.get("turn_timeout_s", 600) * args.timeout_scale
        result = run_turn(cmd, prompt, env, workspace, timeout, stdout_path, run_dir / f"turn{index}.stderr.txt")
        result["turn"] = index
        turns.append(result)
        thread_id = thread_id or thread_id_from(stdout_path)
        if index < len(task["turns"]):
            mid = fixtures.run_check(task, workspace, base_sha, turn=index)
            turn_checks.append({"turn": index, "pass": mid["pass"],
                                "parts": {k: v["pass"] for k, v in mid["parts"].items()}})
        if result["timed_out"] or result["exit_code"] != 0:
            break

    return turns, thread_id, turn_checks, stdout_files


def main():
    args = parse_args()
    binary = args.binary.resolve()
    if not args.dry_run and not binary.is_file():
        sys.exit(f"binary not found: {binary}")
    if not args.dry_run and not (args.auth_dir / "codex.json").is_file():
        sys.exit(f"no Codex sign-in found under {args.auth_dir}; run `roder auth login codex` first")

    task = fixtures.load_task(args.task)
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    run_dir = args.work_root / args.arm / args.task / f"rep{args.rep}-{stamp}"
    workspace, home, data = run_dir / "ws", run_dir / "home", run_dir / "data"
    run_dir.mkdir(parents=True)
    home.mkdir()
    data.mkdir()
    base_sha = fixtures.make_workspace(task, workspace)
    if not args.dry_run:
        os.symlink(args.auth_dir.resolve(), data / "auth")
    config_text = write_config(data, args)

    env = {k: os.environ[k] for k in _PASS_ENV if k in os.environ}
    env.update({
        "HOME": str(home),
        "RODER_CONFIG_DIR": str(data),
        "RODER_DATA_DIR": str(data),
        "TERM": "dumb",
        "NO_COLOR": "1",
        "PYTHONDONTWRITEBYTECODE": "1",
    })
    if args.wire_log:
        env["RODER_RESPONSES_WIRE_LOG"] = str(run_dir / "wire.jsonl")

    version = None
    if binary.is_file():
        version = subprocess.run([str(binary), "--version"], capture_output=True, text=True, env=env).stdout.strip()

    try:
        turns, thread_id, turn_checks, stdout_files = run_turns(args, binary, task, run_dir, workspace, base_sha, env)
    finally:
        # Never leave a link to the real token store in an artifact folder.
        if (data / "auth").is_symlink():
            (data / "auth").unlink()

    check = fixtures.run_check(task, workspace, base_sha)
    metrics = extract.extract(data, thread_id)
    exec_json = extract.exec_json_usage(stdout_files)

    record = {
        "schema": 1,
        "arm": args.arm,
        "task": args.task,
        "rep": args.rep,
        "dry_run": args.dry_run,
        "started_at": stamp,
        "binary": str(binary),
        "binary_sha256": sha256(binary) if binary.is_file() else None,
        "binary_version": version,
        "model": f"{args.provider}/{args.model}",
        "reasoning": args.reasoning,
        "profile": args.profile,
        "config_sha256": hashlib.sha256(config_text.encode()).hexdigest()[:16],
        "config_overrides": [p.name for p in args.config_head + args.extra_config],
        "host": platform.node(),
        "run_dir": str(run_dir),
        "thread_id": thread_id,
        "turns": turns,
        "wall_s": round(sum(t.get("wall_s", 0) for t in turns), 2),
        "timed_out": any(t.get("timed_out") for t in turns),
        "exec_failed": any(t.get("exit_code") not in (0, None) for t in turns) or len(turns) < len(task["turns"]),
        "pass": check["pass"],
        "check": check,
        "turn_checks": turn_checks,
        "diff": fixtures.changed_files(workspace, base_sha),
        **metrics,
        "exec_json": exec_json,
    }
    (run_dir / "result.json").write_text(json.dumps(record, indent=1))
    if not args.dry_run:
        args.results.parent.mkdir(parents=True, exist_ok=True)
        with open(args.results, "a") as fh:
            fh.write(json.dumps(record) + "\n")

    summary = {k: record[k] for k in (
        "arm", "task", "rep", "pass", "wall_s", "timed_out", "exec_failed", "model_calls", "tool_calls",
        "input_tokens", "cached_input_tokens", "output_tokens", "poll_calls", "compactions")}
    print(json.dumps(summary))
    print(f"run dir: {run_dir}", file=sys.stderr)


if __name__ == "__main__":
    main()
