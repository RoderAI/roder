#!/usr/bin/env python3
"""Verify native Roder chat and JSON-RPC over the hidden Claude Code PTY."""
import argparse
import json
import os
from pathlib import Path
import queue
import shutil
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parent.parent


def until(check, description, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if result := check():
            return result
        time.sleep(0.12)
    raise AssertionError(f"timed out waiting for {description}")


class Rpc:
    def __init__(self, binary, cwd, config, env):
        self.sequence = 0
        self.messages = queue.Queue()
        self.events = []
        self.process = subprocess.Popen(
            [binary, "app-server", "--backend", "claude-code", "--yolo", "--config-dir", config],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, cwd=cwd, env=env,
        )
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        try:
            for line in self.process.stdout:
                self.messages.put(json.loads(line))
        finally:
            self.messages.put(None)

    def call(self, method, params=None, *, error=None):
        self.sequence += 1
        request = {"jsonrpc": "2.0", "id": self.sequence, "method": method, "params": params}
        self.process.stdin.write(json.dumps(request) + "\n")
        self.process.stdin.flush()
        while True:
            result = self.messages.get(timeout=10)
            if result is None:
                raise RuntimeError(f"app-server exited during {method}")
            if result.get("id") == self.sequence:
                if error is not None:
                    assert error in result.get("error", {}).get("message", ""), result
                    return None
                assert "error" not in result, (method, result)
                return result["result"]
            self.events.append(result)

    def find(self, method, turn, test=lambda _: True):
        for event in self.events:
            value = event.get("params", {})
            if event.get("method") == method and (value.get("turnId") == turn or value.get("turn", {}).get("id") == turn) and test(value):
                return value
        return None

    def close(self, kill=False):
        if kill:
            self.process.kill()
        self.process.stdin.close()
        try:
            result = self.process.wait(timeout=10)
            assert kill or result == 0
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait(timeout=5)
            raise
        finally:
            self.reader.join(timeout=5)
            self.process.stdout.close()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def artifact(folder, name, content):
    if folder:
        (folder / name).write_text(content + "\n")


def fixture_pid(scratch):
    [pid] = list(scratch.glob("roder-claude-*/fixture.pid"))
    return int(pid.read_text())


def process_exited(pid):
    result = subprocess.run(["ps", "-p", str(pid), "-o", "stat="], text=True, capture_output=True)
    return result.returncode != 0 or result.stdout.lstrip().startswith("Z")


def api_scenario(binary, work, config, scratch, env, live, artifacts):
    params = {"workspaceId": "smoke", "cwd": str(work), "model": "haiku"}
    marker = "RODER_CLAUDE_API_OK" if live else "FIXTURE_REPLY"
    if live:
        (work / "sample.txt").write_text(marker + "\n")
        prompt = "Use the Read tool once to read sample.txt in this workspace. Then reply with exactly the line in that file. Do not modify any files."
    else:
        prompt = "fixture approval and question\nwith a multiline prompt"
    with Rpc(binary, work, config, env) as rpc:
        assert rpc.call("initialize")["provider"] == "claude-code"
        assert "haiku" in [model["id"] for model in rpc.call("model/list")["models"]]
        thread = rpc.call("thread/start", params)["thread"]["id"]
        identity = {"threadId": thread}
        turn = rpc.call("turn/start", {**identity, "input": [{"type": "text", "text": prompt}]})["turnId"]
        responses = set()

        def complete():
            snapshot = rpc.call("thread/read", {**identity, "includeTurns": True})["thread"]
            for event in list(rpc.events):
                value = event.get("params", {})
                if value.get("turnId") != turn:
                    continue
                if event["method"] == "thread/approvalRequested" and value["approvalId"] not in responses:
                    rpc.call("thread/resolve_approval", {"approvalId": value["approvalId"], "approved": True})
                    responses.add(value["approvalId"])
                if event["method"] == "thread/userInputRequested" and value["requestId"] not in responses:
                    rpc.call("thread/resolve_user_input", {"requestId": value["requestId"], "answers": {}}, error="answer every")
                    rpc.call("thread/resolve_user_input", {"requestId": value["requestId"], "answers": {"1": "Blue"}})
                    responses.add(value["requestId"])
            result = rpc.find("turn/completed", turn)
            if result:
                assert result["turn"]["status"] == "completed", (result, snapshot)
                return snapshot
            return None

        snapshot = until(complete, "structured turn and user interactions", timeout=65)
        progress = rpc.find("turn/progress", turn)
        assert progress and "…" in progress["workingStatus"], progress
        usage = rpc.find("turn/completed", turn)["turn"]["usage"]
        assert usage["prompt_tokens"] > 0 and usage["completion_tokens"] > 0, usage
        if not live:
            assert progress["workingStatus"] == "Combobulating…"
            assert (usage["prompt_tokens"], usage["completion_tokens"], usage["context_tokens"]) == (33, 8, 22)
        assert snapshot["turns"][0]["usage"] == usage
        assert any(event.get("method") == "item/agentMessage/delta" for event in rpc.events)
        assert rpc.find("item/completed", turn, lambda p: p["event"]["item"]["type"] == "userMessage")
        message = rpc.find("item/completed", turn, lambda p: p["event"]["item"]["type"] == "agentMessage")
        assert marker in message["event"]["item"]["text"], message
        assert rpc.find("thread/approvalRequested", turn, lambda p: "Trust this workspace" in p.get("reason", ""))
        assert rpc.find("item/started", turn, lambda p: p["event"]["item"].get("toolName") == "Read" and p["event"]["item"]["input"]["file_path"].endswith("sample.txt"))
        if live:
            assert rpc.find("item/completed", turn, lambda p: marker in (p["event"]["item"].get("output") or ""))
        else:
            assert rpc.find("item/completed", turn, lambda p: p["event"]["item"].get("output") == "sample file contents")
            assert rpc.find("thread/userInputResolved", turn)
            assert snapshot["turns"][0]["items"][1]["text"] == "Fixture first line.\nFIXTURE_REPLY"
            pid = until(lambda: fixture_pid(scratch), "fixture PID")
            active = rpc.call("turn/start", {**identity, "prompt": "scenario cancel"})["turnId"]
            until(lambda: "esc to interrupt" in " ".join(rpc.call("thread/terminal/read", identity)["lines"]), "running Claude")
            rpc.call("turn/interrupt", {**identity, "turnId": active})
            until(lambda: rpc.call("thread/read", {**identity, "includeTurns": True})["thread"]["turns"][-1]["status"] == "interrupted", "interrupted turn")
        for command, heading in (("workflows", "Dynamic workflows"), ("tasks", "Background")):
            rpc.call("thread/terminal/input", {**identity, "input": {"kind": "command", "command": command}})

            def native_menu():
                lines = rpc.call("thread/terminal/read", identity)["lines"]
                return "\n".join(lines) if heading in " ".join(lines) else None

            artifact(artifacts, f"api-{command}.txt", until(native_menu, heading))
            rpc.call("thread/terminal/input", {**identity, "input": {"kind": "key", "key": "Escape"}})
            until(lambda: rpc.call("thread/terminal/read", identity)["readyForTurn"], f"{heading} dismissal")
        rpc.call("thread/unload", identity)
        if not live:
            until(lambda: process_exited(pid), "Claude process after unload")
        artifact(artifacts, "api-events.json", json.dumps(rpc.events, indent=2))

    with Rpc(binary, work, config, env) as rpc:
        resumed = rpc.call("thread/resume", {**identity, "limit": 1})
        if not live:
            assert resumed["hasMore"]
            resumed = rpc.call("thread/history/read", {**identity, "before": resumed["before"]})
        previous = resumed["thread"]["turns"][0]
        assert previous["id"] == turn
        assert previous["usage"] == usage
        assert resumed["thread"]["usage"]["total_tokens"] == usage["total_tokens"]
        assert any(marker in item.get("text", "") for item in previous["items"])
        artifact(artifacts, "api-resumed.json", json.dumps(previous, indent=2))

    if not live:
        rpc = Rpc(binary, work, config, env)
        try:
            rpc.call("thread/start", params)
            pid = until(lambda: fixture_pid(scratch) if list(scratch.glob("roder-claude-*/fixture.pid")) else None, "child process")
        finally:
            rpc.close(kill=True)
        until(lambda: process_exited(pid), "Claude process after abrupt app-server exit")


def tui_scenario(binary, work, config, env, live, artifacts):
    outer = [shutil.which("tmux"), "-S", str(work.parent / "tui.sock"), "-f", "/dev/null"]

    def tmux(*args, **kwargs):
        return subprocess.run([*outer, *args], cwd=work, env=env, text=True, capture_output=True, **kwargs)

    def read():
        return tmux("capture-pane", "-p", "-t", "roder", check=True).stdout

    tmux("new-session", "-d", "-s", "roder", "-x", "120", "-y", "36",
         "env", "-u", "TMUX", "-u", "TMUX_PANE", binary, "--backend", "claude-code", "--yolo",
         "--model", "haiku", "--config-dir", str(config), check=True)
    try:
        until(lambda: "Claude Code" in read() or "haiku" in read().lower(), "Roder composer")
        if live:
            (work / "tui-sample.txt").write_text("RODERCLAUDETUIOK\n")
            prompt = "Read tui-sample.txt once with the Read tool and reply with exactly the line in the file."
        else:
            prompt = "fixture response through Roder"
        tmux("send-keys", "-t", "roder", "-l", prompt, check=True)
        tmux("send-keys", "-t", "roder", "Enter", check=True)
        replied = "RODERCLAUDETUIOK" if live else "FIXTURE_REPLY"
        approved = False
        working = None

        def reply():
            nonlocal approved, working
            view = read()
            if any("…" in line and "esc to interrupt" in line for line in view.splitlines()):
                working = view
            if "Trust this workspace" in view and not approved:
                tmux("send-keys", "-t", "roder", "y", check=True)
                approved = True
            if replied in view and "Turn completed" in view:
                return view
            return None

        view = until(reply, "assistant reply in the Roder timeline", timeout=65)
        assert "Claude Code fixture" not in view and "bypass permissions on" not in view
        assert "F10 Backends" not in view and prompt in view, view
        assert any("Read" in line and "sample.txt" in line and "❯" not in line for line in view.splitlines()), view
        assert "↑ 0  ↓ 0" not in view, view
        assert working, "the native working caption did not reach the Roder TUI"
        artifact(artifacts, "tui-working.txt", working)
        artifact(artifacts, "tui-turn.txt", view)
        for command, title, body in (
            ("/workflows", "Claude Code workflows", "Dynamic workflows"),
            ("/subagents", "Claude Code subagents", "Background"),
            ("/tasks", "Claude Code subagents", "Background"),
        ):
            tmux("send-keys", "-t", "roder", "-l", command, check=True)
            until(lambda: "Open Claude Code's" in read(), f"{command} autocomplete")
            tmux("send-keys", "-t", "roder", "Enter", check=True)
            try:
                menu = until(lambda: screen if title in (screen := read()) and body in screen else None, title)
            except AssertionError as error:
                screen = read()
                artifact(artifacts, f"tui-{command[1:]}-failure.txt", screen)
                raise AssertionError(f"{error}\n{screen}") from error
            artifact(artifacts, f"tui-{command[1:]}.txt", menu)
            if command == "/tasks" and not live:
                tmux("send-keys", "-t", "roder", "Enter", check=True)
                until(lambda: "Finished fixture subagent" in read(), "native subagent navigation")
            tmux("send-keys", "-t", "roder", "Escape", check=True)
            until(lambda: title not in read(), f"{title} dismissal")
    finally:
        tmux("kill-server")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--live", action="store_true", help="run the authenticated Claude Code CLI in bypass mode")
    parser.add_argument("--api-only", action="store_true", help="run without an outer tmux test driver")
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    if not args.api_only and not shutil.which("tmux"):
        parser.error("tmux is used by the outer TUI test driver. Use --api-only without it.")
    binary = str(args.binary.resolve(strict=True))
    artifacts = args.artifacts.resolve() if args.artifacts else None
    if artifacts:
        artifacts.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="roder-claude-smoke-") as temp:
        root = Path(temp)
        work = root / "workspace"
        scratch = root / "scratch"
        tools = root / "tools"
        for folder in (work, scratch, tools):
            folder.mkdir()
        fake_tmux = tools / "tmux"
        tmux_called = root / "tmux-called"
        fake_tmux.write_text(f"#!/bin/sh\ntouch '{tmux_called}'\nexit 123\n")
        fake_tmux.chmod(0o700)
        env = dict(os.environ, TMPDIR=str(scratch), PATH=os.pathsep.join([str(tools), os.environ["PATH"]]))
        if not args.live:
            env["RODER_CLAUDE_CODE_CLI_PATH"] = str(ROOT / "tests/fixtures/claude_terminal.py")
            env["CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION"] = "true"
        api_scenario(binary, work, root / "api", scratch, env, args.live, artifacts)
        assert not tmux_called.exists(), "app-server tried to call tmux"
        print("Structured Claude Code app-server scenario passed without tmux", flush=True)
        if not args.api_only:
            tui_scenario(binary, work, root / "tui", env, args.live, artifacts)
            assert not tmux_called.exists(), "Roder tried to call tmux inside the outer test driver"
            print("Claude Code rendered in Roder's normal TUI")


if __name__ == "__main__":
    main()
