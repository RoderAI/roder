"""Run with python3 e2e/gpui_resume.py PATH_TO_RODER_GPUI on a macOS desktop."""
import json
import os
import re
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import time


def call(method, **params):
    result = subprocess.run(["cua-driver", "call", method, json.dumps(params)],
                            text=True, capture_output=True, timeout=30)
    if result.returncode:
        raise RuntimeError(f"{method}: {result.stdout} {result.stderr}")
    return json.loads(result.stdout)


def until(predicate, description):
    deadline = time.monotonic() + 45
    while time.monotonic() < deadline:
        if result := predicate():
            return result
        time.sleep(0.15)
    raise AssertionError(f"Timed out waiting for {description}")


def wait_label(window, label):
    def observe():
        state = call("get_window_state", **window, max_elements=120)
        return label in state["tree_markdown"]
    until(observe, label)

def act(window, label, action, **params):
    window = dict(window, session=f"flash-act-{window['pid']}")
    def find():
        state = call("get_window_state", **window, include_screenshot=False, max_elements=700)
        match = re.search(r'\[(\d+)\] AX\w+ "' + re.escape(label) + r'"', state["tree_markdown"])
        return f"{state['snapshot_id']}:{match[1]}" if match else None
    token = until(find, label)
    result = call("run_steps", **window, steps=[{action: dict(element_token=token, **params)}], observe={})
    assert result["steps"][0]["ok"], result["steps"][0]

def key(window, text):
    call("press_key", **window, key=text)


def run(binary, root, pi=False):
    config = root / "config"
    processes = []
    env = dict(os.environ, RODER_MOCK_RESPONSE_DELAY_MS="8500")

    options = ["--model", "roder/mock/mock"]
    if pi:
        options = ["--backend", "pi", "--mode", "bypass"]
        fixture = Path(__file__).resolve().parents[1] / "crates/roder-cli/tests/pi_backend_process/fake_pi.py"
        shutil.copyfile(fixture, root / "pi")
        (root / "pi").chmod(0o700)
        (root / "workspace-marker").touch()
        env.update(PATH=str(root)+os.pathsep+env["PATH"], PI_CODING_AGENT_DIR=str(root/"pi-agent"),
                   PI_CODING_AGENT_SESSION_DIR=str(root/"pi-sessions"), RODER_DATA_DIR=str(root/"data"))

    def open_client():
        trace = root / f"client-{len(processes)}.jsonl"
        proc = subprocess.Popen([binary, "--config-dir", str(config), "--record-api-transcript", str(trace), "--record-ui-frames",
                                 *options], cwd=root, env=env)
        processes.append(proc)
        window = until(lambda: call("list_windows", pid=proc.pid)["windows"], "window")[0]
        return proc, {"pid": proc.pid, "window_id": window["window_id"]}

    endpoint = None
    try:
        proc, window = open_client()
        wait_label(window, 'AXTextField "Message"')
        if pi:
            snapshot = call("get_window_state", **window, include_screenshot=False)["tree_markdown"]
            model = next(label for label in re.findall(r'AXButton "([^"]+)"', snapshot) if label in ("initial","example/initial","pi/example/initial"))
            act(window, model, "click")
            act(window, "Change model", "click")
            act(window, "Search models", "type_text", text="xhigh")
            act(window, "Reasoning", "click")
            wait_label(window, 'AXSlider "Reasoning effort"')
            # Pi advertises max immediately after xhigh.
            key(window, "End")
            key(window, "Left")
            key(window, "Return")
            wait_label(window, 'AXButton "reasoning"')
            act(window, "reasoning", "click")
            wait_label(window, 'AXStaticText "Extra high"')
            key(window, "End")
            wait_label(window, 'AXStaticText "Max"')
            key(window, "Escape")
            act(window, "reasoning", "click")
            wait_label(window, 'AXStaticText "Extra high"')
            key(window, "Escape")
            print("Switched the running Pi thread to its reasoning model with xhigh effort.", flush=True)
            for current, target in [("Bypass", "Approve"), ("Approve", "Accept All"),
                                    ("Accept All", "Plan"), ("Plan", "Bypass")]:
                act(window, current, "click")
                wait_label(window, 'AXTextField "Search permissions"')
                act(window, target, "click")
                wait_label(window, 'AXTextField "Message"')
            wait_label(window, 'AXButton "Bypass"')
            act(window, "Message", "type_text", text="/dialogs", delay_ms=10)
            key(window, "Return")
            wait_label(window, 'AXButton "B"')
            endpoint = next(config.glob("desktop/*/*/endpoint.json"))
            original = json.loads(endpoint.read_text())
            proc.terminate()
            proc.wait(timeout=15)
            proc, window = open_client()
            act(window, "B", "click")
            wait_label(window, "Are you sure?")
            act(window, "No", "click")
            wait_label(window, 'AXTextField "name"')
            key(window, "Escape")
            wait_label(window, "Submit answer")
            key(window, "End")
            key(window, "Backspace")
            key(window, "shift+b")
            act(window, "Submit answer", "click")
            wait_label(window, 'AXTextField "Message"')
            assert json.loads(endpoint.read_text()) == original
            print("Passed. Restored an external Pi session and answered its native dialogs.")
            return
        act(window, "mock", "click")
        act(window, "Change model", "click")
        wait_label(window, 'AXTextField "Search models"')
        act(window, "Close models", "click")
        key(window, "super+t")
        wait_label(window, 'AXTextField "Message"')
        session = until(lambda: next(config.glob("desktop/*/tabs.json"), None), "saved session")
        until(lambda: len(json.loads(session.read_text())["tabs"]) == 2, "second thread")
        key(window, "super+w")
        until(lambda: len(json.loads(session.read_text())["tabs"]) == 1, "first thread")
        act(window, "Commands", "click")
        wait_label(window, "Close commands")
        act(window, "Search commands and threads", "type_text", text="theme")
        wait_label(window, "theme")
        act(window, "Close commands", "click")
        act(window, "Threads", "click")
        wait_label(window, "Close commands")
        key(window, "Escape")
        act(window, "Message", "type_text", text="/workflows", delay_ms=10)
        key(window, "Return")
        wait_label(window, 'AXButton "Refresh"')
        act(window, "Refresh", "click")
        act(window, "Back", "click")
        act(window, "Message", "type_text", text="discard this draft")
        key(window, "super+a")
        act(window, "Message", "type_text", text="/roadmap", delay_ms=10)
        key(window, "Return")
        wait_label(window, "Roadmap ·")
        proc.terminate()
        proc.wait(timeout=15)
        proc, window = open_client()
        wait_label(window, "Roadmap ·")
        act(window, "Next pane", "click")
        wait_label(window, "Roadmap ·")
        key(window, "Escape")
        act(window, "Message", "type_text", text="/chrome", delay_ms=10)
        key(window, "Return")
        wait_label(window, 'AXButton "List tabs"')
        act(window, "List tabs", "click")
        key(window, "Escape")
        act(window, "Message", "type_text", text="FAKE_REQUEST_USER_INPUT", delay_ms=10)
        key(window, "Return")
        wait_label(window, 'AXButton "fix-first"')
        # The new tab shares the daemon but must have its own composer.
        key(window, "super+t")
        wait_label(window, 'AXTextField "Message"')
        act(window, "Message", "type_text", text="Second thread", delay_ms=10)
        key(window, "Return")
        wait_label(window, 'AXStaticText "hello from roder"')
        key(window, "super+w")
        wait_label(window, 'AXButton "fix-first"')
        saved = json.loads(session.read_text())
        thread = saved["tabs"][0]["thread"]
        endpoint = next(session.parent.glob("*/endpoint.json"))
        original = json.loads(endpoint.read_text())
        key(window, "super+w")
        proc.wait(timeout=15)
        os.kill(original["pid"], 0)
        assert json.loads(session.read_text()) == saved, "closing the last tab erased the saved session"
        proc, window = open_client()
        wait_label(window, 'AXButton "fix-first"')
        assert json.loads(endpoint.read_text()) == original
        assert json.loads(session.read_text()) == saved
        act(window, "fix-first", "click")
        wait_label(window, 'AXStaticText "hello from roder"')
        events = [json.loads(line) for line in
                  (config/"threads"/thread/"events.jsonl").read_text().splitlines()]
        started = [event["turn_id"] for event in events if event["kind"] == "turn.started"]
        completed = [event["turn_id"] for event in events if event["kind"] == "turn.completed"]
        assert len(started) == 1 and started == completed, (started, completed)
        key(window, "super+t")
        wait_label(window, 'AXTextField "Message"')
        act(window, "Message", "type_text", text="First background turn")
        key(window, "Return")
        wait_label(window, 'AXButton "Queue"')
        act(window, "Message", "type_text", text="Queued follow-up")
        act(window, "Queue", "click")
        wait_label(window, 'AXStaticText "Queued · Queued follow-up"')
        act(window, "Message", "type_text", text="Unsent local draft")
        until(lambda: any(t.get("draft") == "Unsent local draft" for t in json.loads(session.read_text())["tabs"]), "saved native draft")
        newest = json.loads(session.read_text())
        queued_thread = newest["tabs"][newest["active"]]["thread"]
        proc.terminate()
        proc.wait(timeout=15)
        def finished_offline():
            records = (config/"threads"/queued_thread/"events.jsonl").read_text().splitlines()
            return sum(json.loads(line)["kind"] == "turn.completed" for line in records) == 2
        until(finished_offline, "two completed turns with client offline")
        proc, window = open_client()
        wait_label(window, 'AXStaticText "Queued follow-up"')
        assert json.loads(endpoint.read_text()) == original
        trace = [json.loads(line) for path in root.glob("client-*.jsonl") for line in path.read_text().splitlines()]
        assert any("gpui" in r.get("features", []) for r in trace), "native recording header"
        assert any(r.get("request", {}).get("method") == "turn/start" for r in trace), "recorded RPC"
        assert any(r.get("artifact", {}).get("mediaType") == "application/json" for r in trace), "recorded view"
        wait_label(window, "Unsent local draft")
        key(window, "super+a")
        act(window, "Message", "type_text", text="Continue while attaching")
        key(window, "Return")
        wait_label(window, 'AXButton "Queue"')
        act(window, "Message", "type_text", text="Live follow-up")
        act(window, "Queue", "click")
        wait_label(window, 'AXStaticText "Queued · Live follow-up"')
        proc.terminate()
        proc.wait(timeout=15)
        proc, window = open_client()
        wait_label(window, 'AXButton "Queue"')
        assert json.loads(endpoint.read_text()) == original
        wait_label(window, 'AXStaticText "Live follow-up"')
        wait_label(window, 'AXButton "Send')
        print(f"Passed. Daemon {original['pid']} completed turn {started[0]} on thread {thread}.")
    finally:
        for proc in processes:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=15)
        for path in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(path.read_text())["pid"], signal.SIGINT)
            until(lambda: not path.exists(), "daemon shutdown")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="roder-gpui-cua-") as tmp:
        run(Path(sys.argv[1]).resolve(), Path(tmp), pi="--pi" in sys.argv[2:])
