"""Exercise Flash's embedded macOS CUA through a loopback model and owned AppKit fixture."""
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import threading

from gpui_project import Model, tool
from gpui_resume import act, call, until
from gpui_long_history import tree


class DesktopModel(Model):
    def do_POST(self):
        try:
            request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
            delta = self.step(request)
        except Exception as error:
            self.server.failure = error
            delta = {"content": "Fixture failed."}
        self.respond(delta)

    def step(self, request):
        messages = request["messages"]
        if not request.get("tools") and "Name the task in the user's language" in json.dumps(messages):
            return {"content": json.dumps({"title": "Verify fixture input"})}
        names = {t["function"]["name"] for t in request["tools"]}
        assert {"cua_list_windows", "cua_get_window_state", "cua_set_value"} <= names
        self.server.guided = "## Native UI verification" in json.dumps(messages)
        results = [m["content"] for m in messages if m["role"] == "tool"]
        target = self.server.target
        print("CUA results:", len(results), "guidance:", self.server.guided, flush=True)
        if not results:
            return tool("cua_list_windows", query="roder cua input b")
        # Chat Completions may append an image-withheld notice after the JSON.
        data, _ = json.JSONDecoder().raw_decode(results[-1])
        if len(results) == 1:
            if notice := data["observation"].get("permission_notice"):
                raise PermissionError(notice)
            assert len(data["observation"]["windows"]) == 1
            assert any(all(w[k] == v for k, v in target.items())
                       for w in data["observation"]["windows"])
            return tool("cua_get_window_state", **target)
        if len(results) == 2:
            state = data["observation"]
            assert state["capture_id"] and state["screenshot_width"] > 0
            field = next(e for e in state["elements"] if e.get("label") == "Sibling input")
            return tool("cua_set_value", **target, element_token=field["element_token"],
                        value="Flash verified")
        assert len(results) == 3 and data["after_action"]["capture_id"]
        self.server.done = True
        return {"content": "Fixture completed."}


def run(binary, root, server):
    config = root / "config"
    config.mkdir()
    (config / "config.toml").write_text(f"""
[cua]
enabled = true
backend = "local-macos"
[providers.fixture]
base_url = "http://127.0.0.1:{server.server_port}/v1"
api_key_env = "FLASH_FIXTURE_KEY"
protocol = "chat_completions"
models = ["fixture"]
context_window = 65536
""")
    build = Path(__file__).resolve().parents[1] / "examples/cua-macos/script/build_and_run.sh"
    subprocess.run(["bash", build, root], check=True)
    state = root / "state.json"
    fixture = json.loads(state.read_text())
    server.target = dict(pid=fixture["pid"], window_id=fixture["windows"][1]["number"])
    server.done = server.guided = False
    server.failure = None
    proc = None
    try:
        proc = subprocess.Popen([binary, "--config-dir", config, "--model", "roder/fixture/fixture",
                                 "--mode", "accept-all"], cwd=root,
                                env=dict(os.environ, FLASH_FIXTURE_KEY="local-test"))
        # The external driver only submits the prompt. All fixture operations
        # above go through tools advertised and executed by the Flash daemon.
        window = until(lambda: call("list_windows", pid=proc.pid)["windows"], "Flash window")[0]
        win = dict(pid=proc.pid, window_id=window["window_id"], session=f"cua-{proc.pid}")
        until(lambda: 'AXTextField "Message"' in tree(win), "composer")
        act(win, "Message", "type_text", text="Verify the disposable Roder Cua Input B field.")
        act(win, "Send", "click")
        until(lambda: server.failure or server.done, "embedded CUA round trip")
        if server.failure:
            raise server.failure
        until(lambda: json.loads(state.read_text())["fields"] == ["", "Flash verified"],
              "only the target window was edited")
        assert server.guided, "missing native UI guidance"
        print("PASS: guidance, discovery, capture, grounded input and recapture")
    finally:
        if proc:
            proc.terminate()
            proc.wait(timeout=15)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")
        pid = fixture["pid"]
        command = subprocess.run(["ps", "-p", str(pid), "-o", "command="],
                                 capture_output=True, text=True).stdout.strip()
        if command.startswith(str(root / "RoderCuaInput.app/Contents/MacOS/RoderCuaInput")):
            os.kill(pid, signal.SIGTERM)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="flash-cua-") as tmp, \
            ThreadingHTTPServer(("127.0.0.1", 0), DesktopModel) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        run(Path(sys.argv[1]).resolve(), Path(tmp).resolve(), server)
