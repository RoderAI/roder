"""Exercise update checks on a current Flash.app in an isolated macOS home.

Run python3 e2e/gpui_updates.py "bin/Roder Flash.app" with cua-driver and
access to the public GitHub API. The test never runs the source app in place.
"""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

from gpui_resume import act, call, until


def run(source, root):
    home = root / "home"
    app = home / "Applications/Roder Flash.app"
    app.parent.mkdir(parents=True)
    subprocess.run(["ditto", source, app], check=True)
    config = root / "config"
    prefs = home / "Library/Application Support/sh.roder.workspace/updates"
    disabled = prefs / "disabled"
    checked = prefs / "last-check"
    project = root / "Project"
    project.mkdir()
    processes = []

    def launch():
        proc = subprocess.Popen(
            [app / "Contents/MacOS/roder-gpui", "--config-dir", config, "--model", "roder/mock/mock"],
            env=dict(os.environ, HOME=str(home)), cwd=project,
        )
        processes.append(proc)
        window = until(lambda: call("list_windows", pid=proc.pid)["windows"], "Flash window")[0]
        target = dict(pid=proc.pid, window_id=window["window_id"])
        until(lambda: 'AXTextField "Message"' in tree(target), "composer")
        return target

    def tree(target):
        return call("get_window_state", **target, include_screenshot=False)["tree_markdown"]

    def menu(target, label):
        call("invoke_menu", **target, path=["Roder Flash", label])

    try:
        first = launch()
        until(checked.exists, "automatic launch check")
        menu(first, "Automatic Updates")
        until(disabled.exists, "automatic checks disabled")
        checked.unlink()
        menu(first, "Check for Updates…")
        until(lambda: "AXSheet" in tree(first), "update status")
        state = tree(first)
        assert "Roder Flash is up to date" in state and checked.exists(), state
        act(first, "OK", "click")
        until(lambda: "AXSheet" not in tree(first), "status dismissed")
        processes[0].terminate()
        processes[0].wait(timeout=15)
        second = launch()
        assert disabled.exists()
        menu(second, "Automatic Updates")
        until(lambda: not disabled.exists(), "automatic checks enabled")
        print("Verified startup check, manual check and persistence across relaunch.")
    finally:
        for proc in processes:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=15)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            try:
                os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            except (ProcessLookupError, FileNotFoundError):
                continue
            until(lambda: not endpoint.exists(), "test daemon shutdown")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        run(Path(sys.argv[1]).resolve(), Path(directory).resolve())
