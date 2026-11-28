#!/usr/bin/env python3
"""Drive the Claude terminal backend through app-server and Roder's tmux TUI."""
import argparse
import json
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parent.parent


def until(check, description, timeout=35):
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

    def close(self):
        self.process.stdin.close()
        try:
            assert self.process.wait(timeout=10) == 0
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


def save(artifacts, name, text):
    if artifacts:
        (artifacts / name).write_text(text + "\n")


def pane_sockets(scratch):
    return set(scratch.glob("roder-claude-*/s"))


def pane_pid(scratch):
    [socket] = pane_sockets(scratch)
    return int(subprocess.check_output(
        ["tmux", "-S", socket, "display-message", "-p", "-t", "%0", "#{pane_pid}"],
        text=True,
    ))


def process_exited(pid):
    result = subprocess.run(["ps", "-p", str(pid), "-o", "stat="], text=True, capture_output=True)
    return result.returncode != 0 or result.stdout.lstrip().startswith("Z")


def screen_lines(frame):
    return "\n".join(frame["lines"])


def trust_if_requested(read, key):
    screen = read()
    if "Yes, I trust this folder" in screen:
        if re.search(r"^\s*❯\s+Yes, I trust this folder", screen, re.MULTILINE):
            key("Enter")
        elif re.search(r"^\s*❯\s+No, exit", screen, re.MULTILINE):
            key("Down")
    elif "Bypass Permissions" in screen and "I accept" in screen:
        if re.search(r"^\s*❯.*I accept", screen, re.MULTILINE):
            key("Enter")
        else:
            key("Down")


def owner_exit_scenario(binary, work, config, scratch, env):
    rpc = Rpc(binary, work, config, env)
    try:
        rpc.call("thread/start", {"workspaceId": "smoke", "cwd": str(work), "model": "haiku"})
        claude_pid = pane_pid(scratch)
    finally:
        rpc.process.kill()
        rpc.process.wait(timeout=10)
        rpc.process.stdin.close()
        rpc.reader.join(timeout=5)
        rpc.process.stdout.close()
    until(lambda: not pane_sockets(scratch) and process_exited(claude_pid), "cleanup after app-server kill")


def api_scenario(binary, work, config, scratch, env, live, artifacts):
    with Rpc(binary, work, config, env) as rpc:
        init = rpc.call("initialize")
        assert init["provider"] == "claude-code" and init["backendCapabilities"]["terminal"]
        assert "haiku" in [model["id"] for model in rpc.call("model/list")["models"]]
        thread = rpc.call("thread/start", {"workspaceId": "smoke", "cwd": str(work), "model": "haiku"})["thread"]
        thread_id = thread["id"]
        params = {"threadId": thread_id}

        def frame():
            return rpc.call("thread/terminal/read", params)

        def key(name):
            rpc.call("thread/terminal/input", {**params, "input": {"kind": "key", "key": name}})

        def paste(text, kind="paste"):
            rpc.call("thread/terminal/input", {**params, "input": {"kind": kind, "text": text}})

        def ready():
            view = frame()
            assert not view["closed"], screen_lines(view)
            trust_if_requested(lambda: screen_lines(view), key)
            return view if view["readyForTurn"] else None

        rpc.call("thread/terminal/resize", {**params, "columns": 92, "rows": 27})
        view = until(ready, "Claude composer")
        assert (view["columns"], view["rows"], len(view["lines"])) == (92, 27, 27)
        claude_pid = pane_pid(scratch)
        assert "bypass" in screen_lines(view).lower(), screen_lines(view)
        if not live:
            assert f"WORKSPACE {work.resolve()}" in screen_lines(view)
        rpc.call("thread/terminal/input", {**params, "input": {"kind": "key", "key": "Enter ; kill-server"}}, error="unsupported terminal key")
        rpc.call("thread/terminal/resize", {**params, "columns": 5, "rows": 27}, error="terminal size")

        if not live:
            paste("literal;", "text")
            paste("\nsecond")
            key("Enter")
            until(lambda: "LITERAL literal;↵second" in screen_lines(frame()), "literal multiline paste")
        paste("/help", "text")
        key("Enter")
        marker = "native_help_picker" if not live else "esc to close"
        until(lambda: marker in screen_lines(frame()).lower(), "native /help")
        save(artifacts, "api-native-help.txt", screen_lines(frame()))
        key("Escape")
        until(ready, "composer after /help")

        prompt = "Reply with exactly RODER_NATIVE_API_OK. Do not use tools." if live else "fixture response"
        turn_id = rpc.call("turn/start", {**params, "prompt": prompt})["turnId"]
        marker = "RODER_NATIVE_API_OK" if live else "FIXTURE_REPLY"

        def completed():
            view = frame()
            for event in rpc.events:
                if event.get("method") == "turn/completed" and event.get("params", {}).get("turn", {}).get("id") == turn_id:
                    assert event["params"]["turn"]["status"] == "completed", event
                    return view
            return None

        until(completed, "structured turn completion", timeout=60)
        until(lambda: f"● {marker}" in screen_lines(frame()) if live else marker in screen_lines(frame()), "response on terminal")
        save(artifacts, "api-turn.txt", screen_lines(frame()))

        if not live:
            active = rpc.call("turn/start", {**params, "prompt": "scenario cancel"})["turnId"]
            until(lambda: "esc to interrupt" in screen_lines(frame()), "running terminal")
            rpc.call("turn/interrupt", {**params, "turnId": "different"}, error="active backend turn changed")
            rpc.call("turn/interrupt", {**params, "turnId": active})
            until(lambda: "FIXTURE_INTERRUPTED" in screen_lines(frame()), "native interruption")

        rpc.call("thread/unload", params)
        rpc.call("thread/unload", params)
        assert not pane_sockets(scratch)
        until(lambda: process_exited(claude_pid), "Claude exit on thread unload")
        assert any(thread["id"] == thread_id for thread in rpc.call("thread/list", {})["data"])

    with Rpc(binary, work, config, env) as rpc:
        assert rpc.call("thread/resume", params)["thread"]["id"] == thread_id
        view = until(ready, "resumed composer")
        assert marker in screen_lines(view), screen_lines(view)
        save(artifacts, "api-resumed.txt", screen_lines(view))
        claude_pid = pane_pid(scratch)
        if not live:
            paste("/exit", "text")
            key("Enter")
            exited = until(lambda: view if (view := frame())["closed"] else None, "native CLI exit")
            assert exited["exitCode"] == 0 and exited["cursor"] is None
            rpc.call("thread/terminal/input", {**params, "input": {"kind": "key", "key": "Enter"}}, error="Claude Code has exited")
    assert not pane_sockets(scratch), "stdio EOF left a private tmux socket"
    until(lambda: process_exited(claude_pid), "Claude exit on app-server EOF")


def tui_scenario(binary, work, config, scratch, env, live, artifacts):
    outer = ["tmux", "-S", str(work.parent / "outer.sock"), "-f", "/dev/null"]

    def tmux(*args, **kwargs):
        return subprocess.run([*outer, *args], cwd=work, env=env, text=True, capture_output=True, **kwargs)

    def read():
        return tmux("capture-pane", "-p", "-t", "roder", check=True).stdout

    def key(name):
        tmux("send-keys", "-t", "roder", name, check=True)

    def text(value):
        tmux("send-keys", "-t", "roder", "-l", value, check=True)
        key("Enter")

    tmux("new-session", "-d", "-s", "roder", "-x", "100", "-y", "32",
         binary, "--backend", "claude-code", "--yolo", "--model", "haiku", "--config-dir", str(config), check=True)
    try:
        def started():
            trust_if_requested(read, key)
            return "Roder · Claude Code" in read() and "❯" in read() and "bypass" in read().lower()

        until(started, "Roder terminal view in bypass mode")
        claude_pid = pane_pid(scratch)
        key("F10")
        until(lambda: "interactive Claude CLI via tmux" in read(), "Roder backend picker")
        key("Escape")
        until(lambda: "interactive Claude CLI via tmux" not in read(), "Roder backend picker closed")
        text("/help")
        marker = "esc to close" if live else "native_help_picker"
        until(lambda: marker in read().lower(), "native /help through Roder")
        save(artifacts, "tui-native-help.txt", read())
        def dismiss_help():
            screen = read()
            if marker in screen.lower():
                key("Escape")
                return False
            return re.search(r"^❯", screen, re.MULTILINE)

        until(dismiss_help, "composer after native help")
        prompt = "Reply with exactly RODER_NATIVE_TUI_OK. Do not use tools." if live else "fixture response"
        text(prompt)
        reply = "● RODER_NATIVE_TUI_OK" if live else "FIXTURE_REPLY"
        until(lambda: reply in read(), "Claude response rendered by Roder", timeout=60)
        save(artifacts, "tui-turn.txt", read())
        key("F12")
        until(lambda: not pane_sockets(scratch) and process_exited(claude_pid), "TUI shutdown cleanup")
        until(lambda: tmux("has-session", "-t", "roder").returncode != 0, "TUI process exit")
    finally:
        tmux("kill-server")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--live", action="store_true", help="use the installed authenticated Claude Code CLI")
    parser.add_argument("--artifacts", type=Path)
    args = parser.parse_args()
    if not shutil.which("tmux"):
        parser.error("tmux is required")
    binary = str(args.binary.resolve(strict=True))
    artifacts = args.artifacts.resolve() if args.artifacts else None
    if artifacts:
        artifacts.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="roder-cc-") as temp:
        root = Path(temp)
        work = root / "workspace"
        scratch = root / "scratch"
        work.mkdir()
        scratch.mkdir()
        env = dict(os.environ, TMPDIR=str(scratch))
        if not args.live:
            env["RODER_CLAUDE_CODE_CLI_PATH"] = str(ROOT / "tests/fixtures/claude_terminal.py")
        api_scenario(binary, work, root / "api", scratch, env, args.live, artifacts)
        print("Claude terminal app-server scenario passed", flush=True)
        if not args.live:
            owner_exit_scenario(binary, work, root / "api", scratch, env)
            print("Claude terminal abrupt-owner cleanup passed", flush=True)
        tui_scenario(binary, work, root / "tui", scratch, env, args.live, artifacts)
        print("Claude terminal TUI tmux scenario passed")


if __name__ == "__main__":
    main()
