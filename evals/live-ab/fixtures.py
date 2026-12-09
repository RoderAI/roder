"""Task fixtures for the live A/B harness: load a task, materialise its
throwaway git repository, and run its pass/fail check.

Stdlib only. Run the scripts that import this with `python3 -I`.
"""

import importlib.util
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
TASKS_DIR = HERE / "tasks"

# Fixed identity and dates so every fixture commit has the same hash.
_GIT_ENV = {
    "GIT_AUTHOR_NAME": "live-ab",
    "GIT_AUTHOR_EMAIL": "live-ab@example.invalid",
    "GIT_COMMITTER_NAME": "live-ab",
    "GIT_COMMITTER_EMAIL": "live-ab@example.invalid",
    "GIT_AUTHOR_DATE": "2026-01-01T00:00:00Z",
    "GIT_COMMITTER_DATE": "2026-01-01T00:00:00Z",
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_CONFIG_GLOBAL": os.devnull,
}


# Task sets: "default" is the round-2 set (tasks/<name>), "hard" the round-3
# set (tasks/hard/<name>, named "hard/<name>"), "r4" the round-4 set
# (tasks/r4/<name>): tasks meant to fail some of the time and to need
# compaction under the reduced window (configs/r4-head.toml).
TASK_SETS = {"default": TASKS_DIR, "hard": TASKS_DIR / "hard", "r4": TASKS_DIR / "r4"}


def task_names(task_set="default"):
    if task_set == "all":
        return task_names("default") + task_names("hard") + task_names("r4")
    root = TASK_SETS[task_set]
    prefix = "" if task_set == "default" else f"{task_set}/"
    return sorted(prefix + p.name for p in root.iterdir() if (p / "task.json").is_file())


def load_task(name):
    task_dir = TASKS_DIR / name
    spec = json.loads((task_dir / "task.json").read_text())
    spec["dir"] = task_dir
    spec["name"] = name
    return spec


def _load_module(path, label):
    spec = importlib.util.spec_from_file_location(label, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def _git(workspace, *args):
    env = {**os.environ, **_GIT_ENV}
    return subprocess.run(
        ["git", "-C", str(workspace), *args],
        check=True,
        capture_output=True,
        text=True,
        env=env,
    ).stdout.strip()


def make_workspace(task, dest):
    """Copy the task's repo template to ``dest`` and commit it. Returns the
    base commit hash the check diffs against."""
    dest = pathlib.Path(dest)
    if (task["dir"] / "repo").is_dir():
        shutil.copytree(
            task["dir"] / "repo",
            dest,
            ignore=shutil.ignore_patterns("__pycache__", "*.pyc", ".DS_Store"),
        )
    else:
        dest.mkdir(parents=True)
    if task.get("generator"):
        # Deterministic generator: writes the bulk of the fixture (large
        # codebases, logs, data) so the task directory stays small.
        _load_module(task["dir"] / task["generator"], "fixture_generator").generate(dest)
    _git(dest, "init", "-q", "-b", "main")
    _git(dest, "add", "-A")
    _git(dest, "commit", "-q", "-m", f"fixture: {task['id']}")
    return _git(dest, "rev-parse", "HEAD")


def apply_solution(task, workspace, turn=None):
    """Apply the reference solution (self-test only): overlay ``solution/``
    and/or call ``apply(workspace, turn)`` from the task's ``solution_script``.
    ``turn`` (1-based) asks for the solution state after that turn; None
    means the final state."""
    if (task["dir"] / "solution").is_dir():
        shutil.copytree(task["dir"] / "solution", workspace, dirs_exist_ok=True)
    if task.get("solution_script"):
        module = _load_module(task["dir"] / task["solution_script"], "fixture_solution")
        module.apply(pathlib.Path(workspace), turn)


def _run(cmd, cwd, env, timeout):
    try:
        proc = subprocess.run(
            cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout
        )
        return proc.returncode, (proc.stdout + proc.stderr)
    except subprocess.TimeoutExpired as err:
        out = (err.stdout or b"") + (err.stderr or b"")
        if isinstance(out, bytes):
            out = out.decode(errors="replace")
        return 124, out + f"\n[check timed out after {timeout}s]"


def _tail(text, lines=15):
    return "\n".join(text.strip().splitlines()[-lines:])


def run_check(task, workspace, base_sha, timeout=300, turn=None):
    """Run every part of the task's check. Returns a dict with ``pass`` and
    per-part results; never raises for a failing workspace. ``turn`` selects
    the hidden-test pattern for a mid-run check of a multi-turn task
    (``hidden_pattern_by_turn``); None means the final check."""
    workspace = pathlib.Path(workspace)
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": os.environ.get("HOME", "/tmp"),
        "PYTHONDONTWRITEBYTECODE": "1",
        "PYTHONPATH": str(workspace),
        "LANG": "C.UTF-8",
    }
    parts = {}

    code, out = _run(task["visible_test_cmd"], workspace, env, timeout)
    parts["visible"] = {"pass": code == 0, "tail": _tail(out)}

    with tempfile.TemporaryDirectory(prefix="live-ab-check-") as tmp:
        hidden = pathlib.Path(tmp) / "hidden"
        shutil.copytree(task["dir"] / "check", hidden)
        code, out = _run(
            [sys.executable, "-m", "unittest", "discover", "-s", str(hidden), "-t", str(hidden),
             "-p", _hidden_pattern(task, turn)],
            workspace,
            env,
            timeout,
        )
    parts["hidden"] = {"pass": code == 0, "tail": _tail(out)}

    paths = task.get("unchanged_paths") or []
    if paths:
        diff = subprocess.run(
            ["git", "-C", str(workspace), "diff", "--name-only", base_sha, "--", *paths],
            capture_output=True,
            text=True,
        )
        untracked = subprocess.run(
            ["git", "-C", str(workspace), "ls-files", "--others", "--exclude-standard", "--", *paths],
            capture_output=True,
            text=True,
        )
        changed = sorted(set(diff.stdout.split()) | set(untracked.stdout.split()))
        changed = [p for p in changed if "__pycache__" not in p]
        parts["unchanged"] = {"pass": diff.returncode == 0 and not changed, "changed": changed}

    extra = task.get("extra_check")
    if extra and turn is None:
        module = _load_module(task["dir"] / extra, "extra_check")
        try:
            ok, msg = module.check(workspace)
        except Exception as err:  # a broken workspace must fail, not crash
            ok, msg = False, f"extra check raised {err!r}"
        parts["extra"] = {"pass": ok, "detail": msg}

    return {"pass": all(p["pass"] for p in parts.values()), "parts": parts}


def _hidden_pattern(task, turn):
    patterns = task.get("hidden_pattern_by_turn")
    if patterns and turn is not None and turn <= len(patterns):
        return patterns[turn - 1]
    return task.get("hidden_pattern", "test*.py")


def changed_files(workspace, base_sha):
    out = subprocess.run(
        ["git", "-C", str(workspace), "diff", "--numstat", base_sha],
        capture_output=True,
        text=True,
    ).stdout
    untracked = subprocess.run(
        ["git", "-C", str(workspace), "ls-files", "--others", "--exclude-standard"],
        capture_output=True,
        text=True,
    ).stdout.split()
    added = removed = 0
    files = 0
    for line in out.splitlines():
        a, r, _ = line.split("\t", 2)
        files += 1
        added += int(a) if a.isdigit() else 0
        removed += int(r) if r.isdigit() else 0
    untracked = [u for u in untracked if "__pycache__" not in u]
    return {"files": files + len(untracked), "lines_added": added, "lines_removed": removed}
