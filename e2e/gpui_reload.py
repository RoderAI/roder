"""Exercise the Apple silicon Flash window handoff with a local mock turn."""
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile

from gpui_resume import act, call, key, until, wait_label


def run(binary, root):
    config = root / "config"
    env = dict(os.environ, RODER_MOCK_RESPONSE_DELAY_MS="12000",
               RODER_DATA_DIR=str(config), RODER_FLASH_BACKGROUND="1")
    clients = []

    def launch(channel=None):
        args = [binary]
        if channel:
            args.extend(["--flash-reload", root])
        proc = subprocess.Popen([*args, "--config-dir", config, "--model", "roder/mock/mock"],
                                cwd=root, env=env, stdin=channel)
        clients.append(proc)
        return proc

    def window(proc):
        row = until(lambda: call("list_windows", pid=proc.pid)["windows"], "window")[0]
        return dict(pid=proc.pid, window_id=row["window_id"])

    try:
        first = launch()
        old = window(first)
        wait_label(old, 'AXTextField "Message"')
        act(old, "Message", "type_text", text="Continue during reload")
        key(old, "Return")
        wait_label(old, 'AXButton "Queue"')
        act(old, "Message", "type_text", text="Keep my draft")
        session = next(config.glob("desktop/*/tabs.json"))
        endpoint = next(config.glob("desktop/*/*/endpoint.json"))
        original = endpoint.read_bytes()
        until(lambda: "Keep my draft" in session.read_text(), "draft save")
        thread = json.loads(session.read_text())["tabs"][0]["thread"]

        parent, child = socket.socketpair()
        with parent, child:
            parent.settimeout(15)
            bounds = dict(origin=dict(x=80, y=80), size=dict(width=900, height=600))
            parent.sendall(json.dumps([False, dict(Normal=bounds)]).encode())
            parent.shutdown(socket.SHUT_WR)
            second = launch(child)
            child.close()
            assert parent.recv(1) == b"1", "replacement did not open"
            assert first.poll() is None
        key(old, "super+q")
        first.wait(timeout=15)
        new = window(second)
        wait_label(new, "Keep my draft")
        assert endpoint.read_bytes() == original
        assert json.loads(session.read_text())["tabs"][0]["thread"] == thread
        key(new, "super+q")
        second.wait(timeout=15)
        events = config / "threads" / thread / "events.jsonl"
        until(lambda: "turn.completed" in events.read_text(), "detached turn completion")
        assert endpoint.read_bytes() == original
        assert events.read_text().count('"turn.started"') == 1
        print("PASS: window handoff, draft, thread, Cmd-Q and detached completion")
    finally:
        for proc in clients:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=15)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        run(Path(sys.argv[1]).resolve(), Path(tmp).resolve())
