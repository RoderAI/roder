"""Run with python3 e2e/gpui_open_folder.py PATH_TO_RODER_GPUI [--replace-copy] on macOS."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile

from gpui_resume import act, call, key, until, wait_label


def windows(pid, title):
    return [
        dict(pid=pid, window_id=window["window_id"])
        for window in call("list_windows", pid=pid)["windows"]
        if window["title"] == title
    ]


def wait_thread_rows(window, titles):
    def ordered():
        items = call("get_window_state", **window, tree_format="elements",
                     include_screenshot=False, max_elements=700)["elements"]
        rows = [item for item in items if item.get("role") == "AXButton"
                and item.get("label") in titles]
        return [row["label"] for row in sorted(rows, key=lambda item: item["frame"]["y"])] == titles

    until(ordered, f"sidebar thread order {titles}")


def flash_picker(window):
    def find():
        for candidate in call("list_windows", pid=window["pid"])["windows"]:
            if candidate["window_id"] == window["window_id"]:
                continue
            panel = dict(pid=window["pid"], window_id=candidate["window_id"])
            view = call("get_window_state", **panel, include_screenshot=False)["tree_markdown"]
            if 'AXButton "Open folder"' in view and 'AXButton "Parent folder"' in view:
                return panel

    return until(find, "built-in folder picker after executable replacement")


def run(binary, root, replace_copy):
    config = root / "config"
    source = root / "source"
    target = root / "different workspace"
    source.mkdir()
    target.mkdir()
    source = source.resolve()
    target = target.resolve()
    desktop = config / "desktop"

    def workspace(path):
        return desktop / hashlib.sha256(os.fsencode(path)).hexdigest()

    def wait_session(order, active, hidden=False):
        def snapshot():
            path = workspace(source) / "tabs.json"
            if not path.exists():
                return None
            state = json.loads(path.read_text())
            docked = {"Local": str(order[active])} in state["open_sidebars"]
            if (state["active"] == active and docked != hidden
                    and [Path(tab["folder"]) for tab in state["tabs"]] == order):
                return state["tabs"]

        return until(snapshot, f"project order {order}, active {active}, sidebar hidden {hidden}")

    if replace_copy:
        # Only replace a disposable executable. The supplied build stays intact.
        disposable = root / "roder-gpui"
        replacement = root / "next-build"
        shutil.copy2(binary, disposable)
        shutil.copy2(binary, replacement)
        binary = disposable
    proc = subprocess.Popen(
        [binary, "--config-dir", str(config), "--model", "roder/mock/mock"], cwd=source
    )
    try:
        window = until(lambda: windows(proc.pid, "Roder Flash"), "Flash window")[0]
        window["session"] = f"folder-{proc.pid}"
        wait_label(window, 'AXTextField "Message"')
        act(window, "Message", "type_text", text="Keep this draft")
        if replace_copy:
            replacement.replace(disposable)
        key(window, "super+o")
        panel = (flash_picker(window) if replace_copy else
                 until(lambda: windows(proc.pid, "Open"), "folder picker via shortcut")[0])
        act(panel, "Cancel", "click")
        until(lambda: all(w["window_id"] != panel["window_id"]
                          for w in call("list_windows", pid=proc.pid)["windows"]),
              "folder picker to close")
        wait_label(window, "Keep this draft")
        original = wait_session([source], 0, hidden=True)[0]
        assert original["draft"] == "Keep this draft"

        act(window, "Open Folder", "click")
        if replace_copy:
            panel = flash_picker(window)
            act(panel, target.name, "click")
            wait_label(panel, str(target))
            act(panel, "Open folder", "click")
        else:
            panel = until(lambda: windows(proc.pid, "Open"), "folder picker via title bar")[0]
            call("press_key", **panel, key="super+shift+g", delivery_mode="foreground")
            sheet = until(lambda: windows(proc.pid, ""), "Go to Folder sheet")[0]
            wait_label(sheet, "PathTextField")
            key(sheet, "super+a")
            call("type_text", **sheet, text=str(target))
            call("press_key", **sheet, key="Return", delivery_mode="foreground")
            until(lambda: not windows(proc.pid, ""), "Go to Folder sheet to close")
            act(panel, "Open workspace in Roder Flash", "click")

        opened = wait_session([source, target], 1, hidden=True)
        assert windows(proc.pid, "Roder Flash") == [
            dict(pid=proc.pid, window_id=window["window_id"])
        ]
        assert list(workspace(target).glob("*/endpoint.json"))
        assert opened[1]["thread"] != original["thread"]
        assert not opened[1].get("draft")
        wait_label(window, '"different workspace"')
        act(window, "Message", "type_text", text="A different draft")
        wait_label(window, "A different draft")

        # A path goes to the existing project, even when the native panel is down.
        for folder, active, draft in [(source, 0, "Keep this draft"), (target, 1, "A different draft")]:
            key(window, "super+k")
            act(window, "Search projects, threads, commands, SSH hosts or paste a folder path",
                "type_text", text=str(folder))
            wait_label(window, f'AXButton "Open {folder}"')
            key(window, "Return")
            wait_session([source, target], active, hidden=True)
            wait_label(window, draft)

        key(window, "super+shift+b")
        bookmarks = desktop / "bookmarks.json"
        until(lambda: bookmarks.exists() and json.loads(bookmarks.read_text()) == [
            {"Local": str(target)}
        ], "project bookmark")
        wait_session([source, target], 1, hidden=True)

        # With the sidebar hidden and an empty transcript, the project strip
        # is the only F6 destination. Moving a project keeps its thread active.
        key(window, "F6")
        key(window, "shift+F10")
        wait_label(window, "Remove Bookmark")
        wait_label(window, "Move Tab Left")
        key(window, "Escape")
        until(lambda: 'AXMenu "Project tab actions"' not in call("get_window_state", **window, include_screenshot=False)["tree_markdown"], "project menu dismissal")
        # Background key delivery deactivates the window between presses.
        # The menu closes on deactivation, so Escape reaches the tab strip.
        background = "RODER_FLASH_BACKGROUND" in os.environ
        if background:
            key(window, "F6")
        key(window, "shift+Left")
        moved = wait_session([target, source], 0, hidden=True)
        assert moved[0]["thread"] == opened[1]["thread"]
        assert moved[0]["draft"] == "A different draft"
        key(window, "shift+F10")
        wait_label(window, "Move Tab Right")
        if background:
            act(window, "Move Tab Right", "click")
        else:
            key(window, "Down")
            key(window, "Down")
            key(window, "Return")
        wait_session([source, target], 1, hidden=True)
        key(window, "shift+Left")
        wait_session([target, source], 0, hidden=True)
        key(window, "Escape")
        act(window, "Threads", "click")
        wait_session([target, source], 0)

        key(window, "super+2")
        restored = wait_session([target, source], 1, hidden=True)
        assert restored[1]["thread"] == original["thread"]
        wait_label(window, "Keep this draft")
        key(window, "super+1")
        wait_session([target, source], 0)
        wait_label(window, "A different draft")
        key(window, "super+shift+w")
        wait_session([source], 0, hidden=True)
        act(window, "Bookmarks", "click")
        act(window, "different workspace", "click")
        reopened = wait_session([source, target], 1)
        assert reopened[1]["thread"] == opened[1]["thread"]
        wait_label(window, "A different draft")

        # Give two threads in one project distinct titles without sending a turn.
        first, second = "A different draft", "Another thread in the same folder"
        key(window, "super+t")
        attached = wait_session([source, target, target], 2)
        assert attached[2]["thread"] != attached[1]["thread"]
        act(window, "Message", "type_text", text=second)
        wait_thread_rows(window, [first, second])
        key(window, "super+alt+shift+[")
        wait_thread_rows(window, [second, first])
        key(window, "super+alt+shift+]")
        wait_thread_rows(window, [first, second])

        # Bookmarking promotes the active thread independently of the project.
        key(window, "super+alt+b")
        wait_label(window, 'AXButton "Remove thread bookmark"')
        wait_thread_rows(window, [second, first])
        layouts = workspace(source) / "thread-layouts.json"

        def saved_bookmark():
            if not layouts.exists():
                return False
            return any(project == {"Local": str(target)}
                       and item["key"]["thread"] == attached[2]["thread"]
                       for project, layout in json.loads(layouts.read_text())
                       for item in layout["bookmarks"])

        until(saved_bookmark, "thread bookmark saved in the target project")
        key(window, "super+b")
        wait_session([source, target, target], 2, hidden=True)
        act(window, "Threads", "click")
        wait_session([source, target, target], 2)
        wait_thread_rows(window, [second, first])
        act(window, "Remove thread bookmark", "click")
        until(lambda: not saved_bookmark(), "thread bookmark removed")
        assert json.loads(bookmarks.read_text()) == [{"Local": str(target)}]
        proc.terminate()
        proc.wait(timeout=15)
        proc = subprocess.Popen(
            [binary, "--config-dir", str(config), "--model", "roder/mock/mock"], cwd=source
        )
        window = until(lambda: windows(proc.pid, "Roder Flash"), "restored window")[0]
        wait_label(window, 'AXButton "Collapse threads"')
        key(window, "super+1")
        wait_session([source, target, target], 0, hidden=True)
        wait_label(window, "Keep this draft")
        assert 'AXGroup "Project threads"' not in call(
            "get_window_state", **window, include_screenshot=False)["tree_markdown"]
        key(window, "super+2")
        wait_label(window, 'AXButton "Collapse threads"')
        print("Passed project and thread bookmarks, keyboard reordering, sidebar and drafts.")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=15)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--replace-copy", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="roder-flash-folder-test-") as tmp:
        run(args.binary.resolve(), Path(tmp).resolve(), args.replace_copy)
