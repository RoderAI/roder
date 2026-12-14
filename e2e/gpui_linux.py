"""Run on an isolated X11 display with Openbox, xdotool, xclip and ImageMagick."""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time

from gpui_resume import check_delivery, until


def run(binary, output, root):
    config = root / "config"
    env = dict(os.environ, RODER_DATA_DIR=str(config), RODER_MOCK_RESPONSE_DELAY_MS="2500")
    env.pop("WAYLAND_DISPLAY", None)
    output.mkdir(parents=True, exist_ok=True)
    clients = []
    headless = env.copy()
    headless.pop("DISPLAY", None)
    result = subprocess.run([binary, "--config-dir", config], cwd=root, env=headless,
                            timeout=10, capture_output=True, text=True)
    assert result.returncode > 0 and "X11 or Wayland" in result.stderr, result

    def xdo(*args):
        return subprocess.check_output(["xdotool", *args], text=True).strip()

    def launch():
        client = subprocess.Popen([binary, "--config-dir", config, "--model", "roder/mock/mock"],
                                  cwd=root, env=env)
        clients.append(client)

        def find():
            if client.poll() is not None:
                raise RuntimeError(f"Flash exited with status {client.returncode}")
            try:
                return xdo("search", "--onlyvisible", "--pid", str(client.pid), "--name", "Roder Flash")
            except subprocess.CalledProcessError:
                return None

        window = until(find, "Flash window").splitlines()[0]
        xdo("windowactivate", "--sync", window)
        return window

    def key(keys):
        xdo("key", "--clearmodifiers", keys)

    def paste(text):
        subprocess.run(["xclip", "-selection", "clipboard"], input=text, text=True, check=True)
        key("ctrl+v")

    def capture(name):
        time.sleep(0.7)
        subprocess.run(["import", "-window", window, output / f"{name}.png"], check=True)

    def quit_app():
        key("ctrl+q")
        assert clients[-1].wait(timeout=15) == 0

    try:
        window = launch()
        session = until(lambda: next(config.glob("desktop/*/tabs.json"), None), "saved session")

        def state():
            return json.loads(session.read_text())

        def active():
            data = state()
            return data["tabs"][data["active"]]

        until(lambda: state()["tabs"], "first thread")
        thread = config / "threads" / active()["thread"]
        capture("workspace")
        key("ctrl+k")
        capture("switcher")
        key("Escape")
        xdo("type", "--delay", "45", "replace me")
        until(lambda: active().get("draft") == "replace me", "typed draft")
        key("ctrl+a")
        messages = ["Linux desktop test", "Queued follow-up"]
        for message in messages:
            paste(message)
            until(lambda: active().get("draft") == message, message)
            key("Return")
            until(lambda: not active().get("draft"), "submitted draft")
        capture("queue")
        events = thread / "events.jsonl"
        until(lambda: events.exists() and events.read_text().count('"turn.completed"') == 2,
              "completed mock turns")
        check_delivery(thread, messages)
        capture("conversation")
        key("ctrl+b")
        until(lambda: state()["open_sidebars"], "open sidebar")
        key("ctrl+t")
        until(lambda: len(state()["tabs"]) == 2, "new thread")
        key("ctrl+w")
        until(lambda: len(state()["tabs"]) == 1, "close thread")
        xdo("windowsize", window, "480", "620")
        capture("compact")
        xdo("windowsize", window, "1080", "720")
        time.sleep(0.6)
        draft = "Saved draft — café"
        paste(draft)
        until(lambda: active().get("draft") == draft, "Unicode draft")
        quit_app()
        window = launch()
        capture("restored")
        subprocess.run(["xclip", "-selection", "clipboard"], input=b"sentinel", check=True)
        key("ctrl+a")
        time.sleep(0.3)
        key("ctrl+c")
        until(lambda: subprocess.check_output(["xclip", "-selection", "clipboard", "-o"],
                                              text=True) == draft, "restored composer")
        key("Right")
        key("ctrl+shift+k")
        capture("commands")
        key("Escape")
        second = root / "Project Two"
        second.mkdir()
        key("ctrl+k")
        paste(str(second))
        key("Return")
        until(lambda: active().get("folder") == str(second), "second project")
        key("ctrl+d")
        key("ctrl+shift+f")
        capture("projects")
        key("ctrl+1")
        until(lambda: active().get("draft") == draft, "project switch")
        key("ctrl+2")
        until(lambda: active().get("folder") == str(second), "return to second project")
        key("ctrl+shift+w")
        until(lambda: len(state()["tabs"]) == 1, "close project")
        subprocess.run(["xclip", "-selection", "clipboard", "-t", "image/png", "-i",
                        output / "compact.png"], check=True)
        key("ctrl+v")
        until(lambda: active().get("images"), "pasted image")
        capture("attachment")
        quit_app()
    finally:
        for client in clients:
            if client.poll() is None:
                client.terminate()
                client.wait(timeout=15)
        for path in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(path.read_text())["pid"], signal.SIGINT)
            until(lambda: not path.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("screenshots", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="flash-linux-") as tmp:
        run(args.binary.resolve(), args.screenshots, Path(tmp))
