"""Exercise a packaged Flash project manager with a scripted loopback model."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import sqlite3
import subprocess
import tempfile
import threading

from gpui_color_labels import snapshot
from gpui_long_history import tree
from gpui_resume import act, call, key, until


class Model(BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        messages = request["messages"]
        tools = {tool["function"]["name"] for tool in request.get("tools", [])}
        manager = "project_create" in tools
        text = json.dumps(messages)
        if manager:
            self.server.prompt_seen |= "Maintain a working queue" in text
        results = [m["content"] for m in messages if m["role"] == "tool"]
        review = "Automatic project review" in text
        if not manager:
            delta = {"content": "Worker verified the release fixture."}
        elif not review and not results:
            delta = tool("project_create", message="Verify the release fixture.")
        elif not review and len(results) == 1:
            self.server.worker = json.loads(results[0])["thread"]
            delta = tool("project_issue", title="Verify release", detail="Check worker result",
                         status="doing", thread=self.server.worker)
        elif review and "project_inspect" not in text[text.rfind("Automatic project review"):]:
            delta = tool("project_inspect", thread=self.server.worker)
        elif review and "project_issue" not in text[text.rfind("Automatic project review"):]:
            self.server.inspected = "Worker verified the release fixture" in results[-1]
            delta = tool("project_issue", id=1, revision=1, title="Verify release",
                         detail="Worker verified the release fixture.", status="done",
                         thread=self.server.worker)
        else:
            delta = {"content": "Release verified." if review else "Worker assigned."}
        print("model", request.get("model"), "manager" if manager else "worker",
              "review" if review else "initial", flush=True)
        self.respond(delta)

    def respond(self, delta):
        reason = "tool_calls" if "tool_calls" in delta else "stop"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for part, finish in [({"role": "assistant", **delta}, None), ({}, reason)]:
            chunk = {"id": "chatcmpl-local", "object": "chat.completion.chunk",
                     "model": "fixture", "created": 1,
                     "choices": [{"index": 0, "delta": part, "finish_reason": finish}]}
            self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
        self.wfile.write(b"data: [DONE]\n\n")


def tool(name, **args):
    return {"tool_calls": [{"index": 0, "id": f"call_{name}_{len(args)}", "type": "function",
                            "function": {"name": name, "arguments": json.dumps(args)}}]}


@contextmanager
def client(binary, project, config, evidence):
    env = dict(os.environ, RODER_DATA_DIR=str(config), FLASH_FIXTURE_KEY="local-test")
    proc = subprocess.Popen([binary, "--config-dir", config, "--model", "roder/fixture/fixture"],
                            cwd=project, env=env)
    win = None
    try:
        window = until(lambda: call("list_windows", pid=proc.pid)["windows"], "Flash window")[0]
        win = dict(pid=proc.pid, window_id=window["window_id"], session=f"project-{proc.pid}")
        until(lambda: "AXWindow" in tree(win), "accessibility tree")
        call("set_window_frame", **win, x=20, y=45, width=1230, height=820)
        until(lambda: 'AXTextField "Message"' in tree(win), "composer")
        if 'AXGroup "Project threads"' not in tree(win):
            key(win, "super+b")
        act(win, "Open project canvas", "click")
        until(lambda: 'AXButton "Add issue"' in tree(win), "project controls")
        assert 'AXButton "6/day"' not in tree(win), "Settings should start collapsed"
        yield win
    except Exception:
        if win and proc.poll() is None:
            (evidence / "failure.txt").write_text(tree(win))
            snapshot(win, evidence, "failure")
        raise
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        if win:
            call("end_session", session=win["session"])


def run(binary, root, evidence, server):
    config = root / "config"
    project = root / "release-fixture"
    config.mkdir()
    project.mkdir()
    (config / "config.toml").write_text(f"""
[providers.fixture]
base_url = "http://127.0.0.1:{server.server_port}/v1"
api_key_env = "FLASH_FIXTURE_KEY"
protocol = "chat_completions"
models = ["fixture"]
context_window = 65536
""")
    folder = project / ".roder/project"
    try:
        with client(binary, project, config, evidence) as win:
            snapshot(win, evidence, "project")
            assert (folder / "canvas.json").exists()
            with sqlite3.connect(folder / "project.sqlite3") as db:
                def query(sql):
                    return db.execute(sql).fetchone()

                manager = query("SELECT value FROM metadata WHERE key='manager'")
                assert manager
                act(win, "Project settings", "click")
                snapshot(win, evidence, "settings")
                act(win, "Pause", "click")
                until(lambda: query("SELECT value FROM metadata WHERE key='review_limit'") == ("0",),
                      "pause persisted")
                act(win, "Project settings", "click")
                act(win, "Edit Project brief", "click")
                act(win, "Canvas block", "type_text", text="Verify the signed Flash build before shipping.")
                key(win, "Return")
                until(lambda: "Verify the signed Flash build" in (folder / "canvas.json").read_text(),
                      "edited project brief")
                act(win, "Message", "type_text", text="Verify the release fixture and track it.")
                act(win, "Send", "click")
                until(lambda: query("SELECT status FROM issues") == ("doing",), "tool-created issue")
                assert server.prompt_seen and query("SELECT thread FROM issues") == (server.worker,)
                assert query("SELECT count(*) FROM reviews") == (0,)
                until(lambda: "Edit issue Verify release" in tree(win), "active issue")
                snapshot(win, evidence, "assigned")
        with client(binary, project, config, evidence) as win:
            with sqlite3.connect(folder / "project.sqlite3") as db:
                assert query("SELECT value FROM metadata WHERE key='manager'") == manager
                assert query("SELECT value FROM metadata WHERE key='review_limit'") == ("0",)
                act(win, "Project settings", "click")
                act(win, "6/day", "click")
                act(win, "Project settings", "click")
                until(lambda: query("SELECT status FROM issues") == ("done",), "automatic review")
                assert server.inspected and query("SELECT count(*) FROM reviews") == (1,)
                until(lambda: "Edit issue Verify release" in tree(win), "linked issue")
                act(win, "Add issue", "click")
                act(win, "Issue title", "type_text", text="Check release notes")
                key(win, "Return")
                until(lambda: query("SELECT title FROM issues WHERE id=2") == ("Check release notes",),
                      "manual issue")
                act(win, "Issue 2 status", "click")
                act(win, "Doing", "click")
                until(lambda: query("SELECT status FROM issues WHERE id=2") == ("doing",),
                      "status selection")
                act(win, "Project settings", "click")
                act(win, "Workers only", "click")
                until(lambda: query("SELECT value FROM metadata WHERE key='persistent'") == ("off",),
                      "workers only")
                act(win, "Project settings", "click")
                until(lambda: 'AXButton "6/day"' not in tree(win), "settings closed")
                snapshot(win, evidence, "verified")
                print("PASS: project, prompt, delegation, restart, review, worker evidence, issue closure")
    finally:
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--evidence", type=Path, required=True)
    args = parser.parse_args()
    args.evidence.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="flash-project-") as tmp, \
            ThreadingHTTPServer(("127.0.0.1", 0), Model) as server:
        server.prompt_seen = server.inspected = False
        threading.Thread(target=server.serve_forever, daemon=True).start()
        run(args.binary.resolve(), Path(tmp).resolve(), args.evidence.resolve(), server)
