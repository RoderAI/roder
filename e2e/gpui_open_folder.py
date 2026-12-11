"""Run with python3 e2e/gpui_open_folder.py PATH_TO_RODER_GPUI on macOS."""
import hashlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

from gpui_resume import act, call, key, until, wait_label


def windows(pid, title):
    return [
        dict(pid=pid, window_id=window["window_id"])
        for window in call("list_windows", pid=pid)["windows"]
        if window["title"] == title
    ]


def run(binary, root):
    config = root / "config"
    source = root / "source"
    target = root / "different workspace"
    source.mkdir()
    target.mkdir()
    proc = subprocess.Popen(
        [binary, "--config-dir", str(config), "--model", "roder/mock/mock"], cwd=source
    )
    child = None
    try:
        window = until(lambda: windows(proc.pid, "Roder Flash"), "Flash window")[0]
        wait_label(window, 'AXTextField "Message"')
        act(window, "Message", "type_text", text="Keep this draft")
        key(window, "super+o")
        panel = until(lambda: windows(proc.pid, "Open"), "folder picker via shortcut")[0]
        act(panel, "Cancel", "click")
        until(lambda: not windows(proc.pid, "Open"), "folder picker to close")
        wait_label(window, "Keep this draft")

        act(window, "Open Folder", "click")
        panel = until(lambda: windows(proc.pid, "Open"), "folder picker via title bar")[0]
        call("press_key", **panel, key="super+shift+g", delivery_mode="foreground")
        sheet = until(lambda: windows(proc.pid, ""), "Go to Folder sheet")[0]
        wait_label(sheet, "PathTextField")
        key(sheet, "super+a")
        call("type_text", **sheet, text=str(target.resolve()))
        call("press_key", **sheet, key="Return", delivery_mode="foreground")
        until(lambda: not windows(proc.pid, ""), "Go to Folder sheet to close")
        act(panel, "Open workspace in Roder Flash", "click")

        def new_window():
            children = subprocess.run(
                ["pgrep", "-P", str(proc.pid)], capture_output=True, text=True
            ).stdout.split()
            for pid in map(int, children):
                if opened := windows(pid, "Roder Flash"):
                    return opened[0]

        opened = until(new_window, "Flash window in the chosen folder")
        child = opened["pid"]
        wait_label(opened, 'AXTextField "Message"')
        recent = json.loads((config / "desktop" / "last-workspace.json").read_text())
        assert Path(recent).resolve() == target.resolve(), recent
        workspace_key = hashlib.sha256(os.fsencode(target.resolve())).hexdigest()
        assert list((config / "desktop" / workspace_key).glob("*/endpoint.json"))
        wait_label(window, "Keep this draft")
        print("Passed: shortcut and title-bar picker work; the new folder has its own window.")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=15)
        if child is not None:
            os.kill(child, signal.SIGTERM)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="roder-flash-folder-test-") as tmp:
        run(Path(sys.argv[1]).resolve(), Path(tmp))
