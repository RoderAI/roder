"""Run on an isolated X11 display with Openbox, xdotool, xclip and ImageMagick."""
import argparse
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time

from gpui_long_history import seed, solid_png
from gpui_resume import check_delivery, until


def check_openbox_controls(window, output, xdo):
    def info():
        return subprocess.check_output(["xwininfo", "-id", window], text=True,
                                       env=dict(os.environ, LC_ALL="C"))

    def bounds():
        fields = dict(re.findall(r"^\s*([^:\n]+):\s*(-?\d+)$", info(), re.MULTILINE))
        return tuple(int(fields[name]) for name in (
            "Absolute upper-left X", "Absolute upper-left Y", "Relative upper-left Y",
            "Width", "Height"))

    def click(frame, index):
        # The default Openbox theme places 16px buttons at the right edge.
        x, y, title_height, width, _ = frame
        assert title_height > 0, "missing native title bar"
        xdo("mousemove", str(x + width - 10 - index * 16),
            str(y - title_height // 2), "click", "1")

    normal = bounds()
    subprocess.run(["import", "-window", "root", output / "x11-window.png"], check=True)
    click(normal, 1)
    screen = tuple(map(int, xdo("getdisplaygeometry").split()))
    until(lambda: bounds()[3] == screen[0], "native maximize")
    click(bounds(), 1)
    until(lambda: bounds() == normal, "native restore")
    click(normal, 2)
    until(lambda: "Map State: IsUnMapped" in info(), "native minimize")
    xdo("windowactivate", "--sync", window)
    until(lambda: "Map State: IsViewable" in info(), "reactivated window")
    # Openbox maps the window before its iconify animation ends.
    time.sleep(0.5)
    until(lambda: bounds() == normal, "restored window position")
    click(normal, 0)


def check_history(window, output, key, client):
    # Count solid pixels from the fixture in the actual X11 surface. Session
    # state alone cannot tell us whether the image decoder or viewport stalled.
    def rendered(name, colors):
        if client.poll() is not None:
            raise RuntimeError(f"Flash exited with status {client.returncode}")
        path = output / f"{name}.png"
        subprocess.run(["import", "-window", window, path], check=True)
        pixels = subprocess.check_output(["convert", path, "-depth", "8", "rgb:-"])
        return all(pixels.count(bytes(color)) >= 3000 for color in colors)

    until(lambda: rendered("history", GALLERY), "all twelve images on the latest turn")
    key("ctrl+Home")
    until(lambda: rendered("oldest", [(30, 197, 103)]), "first image after paging backward")
    key("ctrl+End")
    until(lambda: rendered("latest", GALLERY), "gallery after returning to the latest turn")


GALLERY = [(210 + index, 197, 103) for index in range(12)]


def run(binary, output, root, history_cli=None):
    config = root / "config"
    env = dict(os.environ, RODER_DATA_DIR=str(config), RODER_MOCK_RESPONSE_DELAY_MS="2500")
    env.pop("WAYLAND_DISPLAY", None)
    output.mkdir(parents=True, exist_ok=True)
    clients = []
    if not history_cli:
        headless = env.copy()
        headless.pop("DISPLAY", None)
        for display, message in [
            ({}, "X11 or Wayland"),
            ({"DISPLAY": ":8675"}, "Could not connect Roder Flash"),
            ({"WAYLAND_DISPLAY": str(root / "absent")}, "Could not connect Roder Flash"),
        ]:
            result = subprocess.run([binary, "--config-dir", config], cwd=root,
                                    env=headless | display, timeout=15, capture_output=True, text=True)
            assert result.returncode == 1 and message in result.stderr, result

    def xdo(*args):
        return subprocess.check_output(["xdotool", *args], text=True).strip()

    def launch(*args):
        with (root / "client.log").open("w") as log:
            client = subprocess.Popen(
                [binary, "--config-dir", config, "--model", "roder/mock/mock", *args],
                cwd=root, env=env, stderr=log,
            )
        clients.append(client)

        def find():
            if client.poll() is not None:
                log = (root / "client.log").read_text()
                raise RuntimeError(log or f"Flash exited with status {client.returncode}")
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

    def quit_app(shortcut="ctrl+q"):
        if shortcut:
            key(shortcut)
        else:
            check_openbox_controls(window, output, xdo)
        status = clients[-1].wait(timeout=15)
        log = (root / "client.log").read_text()
        assert status == 0 and "Timed out waiting for Flash controllers" not in log, log

    try:
        if history_cli:
            pictures = [solid_png(color) for color in GALLERY]
            thread = seed(root, history_cli, 1200, len(pictures), pictures)
            window = launch("resume", thread.name)
            xdo("windowsize", window, "1120", "880")
            check_history(window, output, key, clients[-1])
            quit_app()
            return

        window = launch()
        session = until(lambda: next(config.glob("desktop/*/tabs.json"), None), "saved session")

        def state():
            return json.loads(session.read_text())

        def active():
            data = state()
            return data["tabs"][data["active"]]

        until(lambda: state()["tabs"], "first thread")
        thread = config / "threads" / active()["thread"]
        endpoint = next(session.parent.glob("*/endpoint.json"))
        daemon = json.loads(endpoint.read_text())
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
        # Exercise the window manager close path as well as Ctrl+Q.
        quit_app("alt+F4")
        window = launch()
        capture("restored")
        subprocess.run(["xclip", "-selection", "clipboard"], input=b"sentinel", check=True)
        key("ctrl+a")
        time.sleep(0.3)
        key("ctrl+c")
        until(lambda: subprocess.check_output(["xclip", "-selection", "clipboard", "-o"],
                                              text=True) == draft, "restored composer")
        # A restored draft alone does not prove that the new client reattached.
        assert active()["thread"] == thread.name
        assert json.loads(endpoint.read_text()) == daemon
        messages.append("After client restart")
        paste(messages[-1])
        until(lambda: active().get("draft") == messages[-1], "resumed draft")
        key("Return")
        until(lambda: events.read_text().count('"turn.completed"') == len(messages),
              "completed turn on the original thread")
        check_delivery(thread, messages)
        assert json.loads(endpoint.read_text()) == daemon
        paste(draft)
        until(lambda: active().get("draft") == draft, "project draft")
        key("ctrl+shift+k")
        capture("commands")
        key("Escape")
        second = root / "Project Two"
        second.mkdir()
        key("ctrl+k")
        paste(str(second))
        key("Return")
        until(lambda: active().get("folder") == str(second), "second project")
        key("ctrl+shift+b")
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
        quit_app(None)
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
    parser.add_argument("--cli", type=Path, help="Also test 1,200 turns of paged history using this CLI")
    parser.add_argument("--wayland", action="store_true", help="Run a native client inside Weston")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="flash-linux-") as tmp:
        run(args.binary.resolve(), args.screenshots, Path(tmp))
    if args.cli:
        with tempfile.TemporaryDirectory(prefix="flash-history-") as tmp:
            run(args.binary.resolve(), args.screenshots, Path(tmp), args.cli.resolve())
    if args.wayland:
        import gpui_linux_wayland
        gpui_linux_wayland.run(args.binary.resolve(), args.screenshots)
