"""Exercise background thread naming against a local scripted model on macOS."""
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import threading

from gpui_long_history import tree
from gpui_project import Model
from gpui_resume import act, call, key, until


PROMPT = "in a new worktree I want you to fix the UI flash when opening a split"
TITLE = "Fix split pane flash"


class Titles(Model):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if "Name the task in the user's language" in json.dumps(request["messages"]):
            self.server.names += 1
            assert not request.get("tools")
            assert PROMPT in json.dumps(request["messages"])
            if not self.server.release.wait(timeout=15):
                self.respond({"content": "{}"})
                return
            self.respond({"content": json.dumps({"title": f"  `{TITLE}!` "})})
        else:
            self.respond({"content": "Fixture reply."})


def run(binary, root, server, manual=False):
    expected = "Manual UI notes" if manual else TITLE
    config = root / "config"
    config.mkdir()
    (config / "config.toml").write_text(f"""
[providers.fixture]
base_url = "http://127.0.0.1:{server.server_port}/v1"
api_key_env = "FLASH_FIXTURE_KEY"
protocol = "chat_completions"
models = ["fixture"]
context_window = 65536
""")
    server.names = 0
    server.release = threading.Event()
    for restart in (False, True):
        proc = subprocess.Popen([binary, "--config-dir", config, "--model", "roder/fixture/fixture"],
                                cwd=root, env=dict(os.environ, FLASH_FIXTURE_KEY="local-test"))
        try:
            window = until(lambda: call("list_windows", pid=proc.pid)["windows"], "Flash window")[0]
            win = dict(pid=proc.pid, window_id=window["window_id"], session=f"titles-{proc.pid}")
            until(lambda: 'AXTextField "Message"' in tree(win), "composer")
            call("set_window_frame", **win, x=35, y=65, width=1100, height=720)
            if 'AXGroup "Project threads"' not in tree(win):
                key(win, "super+b")
            until(lambda: 'AXGroup "Project threads"' in tree(win), "sidebar")

            def replies():
                return sum(f.read_text().count("Fixture reply.")
                           for f in config.glob("threads/*/item_events.jsonl"))

            if not restart:
                act(win, "Message", "type_text", text=PROMPT)
                act(win, "Send", "click")
                until(lambda: replies() >= 1 and server.names == 1, "reply while title still pending")
                key(win, "super+alt+b")
                until(lambda: 'AXButton "Remove thread bookmark"' in tree(win), "bookmark fallback")
                if manual:
                    key(win, "super+r")
                    until(lambda: 'AXTextField "Thread name"' in tree(win), "rename field")
                    act(win, "Thread name", "click")
                    key(win, "super+a")
                    act(win, "Thread name", "type_text", text=expected)
                    act(win, "Save", "click")
                    until(lambda: f'AXButton "{expected}"' in tree(win), "saved manual name")
                server.release.set()
            until(lambda: expected in tree(win), "sidebar title")
            until(lambda: any(expected in file.read_text()
                              for file in config.glob("desktop/*/thread-layouts.json")),
                  "bookmark title")
            if restart:
                act(win, "Message", "type_text", text="Also check the keyboard shortcut")
                act(win, "Send", "click")
                until(lambda: replies() >= 2, "second reply")
            assert server.names == 1
            metadata, = config.glob("threads/*/metadata.json")
            assert json.loads(metadata.read_text())["title"] == expected
            print("PASS:", expected, "restart and second turn" if restart else "live title", flush=True)
        finally:
            proc.terminate()
            proc.wait(timeout=15)
            for endpoint in config.glob("desktop/*/*/endpoint.json"):
                os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
                until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    for manual in (False, True):
        with tempfile.TemporaryDirectory(prefix="flash-title-") as tmp, \
                ThreadingHTTPServer(("127.0.0.1", 0), Titles) as server:
            threading.Thread(target=server.serve_forever, daemon=True).start()
            run(Path(sys.argv[1]).resolve(), Path(tmp).resolve(), server, manual)
