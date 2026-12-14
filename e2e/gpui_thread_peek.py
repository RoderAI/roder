"""Check Flash's floating thread preview with cua-driver on macOS."""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time

from gpui_image_drag import center
from gpui_long_history import start, tree
from gpui_resume import act, call, key, until


TRIGGER = 'AXButton "Preview threads"'
FLOATING = 'AXGroup "Floating project threads"'
DOCKED = 'AXGroup "Project threads"'


def check_peek(win, root, evidence):
    def snapshot(name):
        path = (evidence or root) / f"{name}.png"
        snap = call("get_window_state", **win, tree_format="elements", max_elements=700,
                    screenshot_out_file=str(path))
        return {e.get("label"): e["frame"] for e in snap["elements"] if e.get("frame")}, snap

    def collapsed():
        view = tree(win)
        return TRIGGER in view and FLOATING not in view and DOCKED not in view

    def floating():
        view = tree(win)
        return FLOATING in view and 'AXButton "Dock threads"' in view and DOCKED not in view

    call("set_window_frame", **win, x=16, y=50, width=980, height=740)
    until(lambda: 'AXButton "Resume Review Markdown tables"' in tree(win), "saved thread")
    until(collapsed, "collapsed sidebar with a visible preview button")
    frames, snap = snapshot("collapsed")
    bounds = snap["window_bounds"]
    trigger = frames["Preview threads"]
    x, y = center(trigger)
    assert 0 < x - bounds["x"] < 48 and 48 < y - bounds["y"] < 100, (trigger, bounds)
    # Native hover requires the user's pointer. Exercise the same preview
    # through its accessible button in a background window.
    act(win, "Preview threads", "click")
    until(floating, "floating thread preview")
    time.sleep(0.2)  # Let the slide settle before targeting a row by its frame.
    pane, _ = snapshot("preview")
    assert pane["Message"] == frames["Message"], "floating threads shifted the composer"
    assert "Review Markdown tables" in pane
    key(win, "Escape")
    until(collapsed, "Escape to dismiss a preview")
    act(win, "Preview threads", "click")
    until(floating, "second preview")
    act(win, "Dock threads", "click")
    until(lambda: DOCKED in tree(win), "toolbar click to dock the sidebar")
    time.sleep(0.2)
    view = tree(win)
    assert TRIGGER not in view and FLOATING not in view and DOCKED in view, view
    key(win, "super+b")
    until(collapsed, "preview button to return after undocking")
    act(win, "Preview threads", "click")
    until(floating, "preview after undocking")
    act(win, "Review Markdown tables", "click")
    until(lambda: collapsed() and 'AXStaticText "hello from roder"' in tree(win),
          "resumed the saved thread and dismissed preview")
    print("Passed thread preview, dismissal, docking and quick switch.")


def run(binary, cli, root, evidence):
    config = root / "config"
    os.environ["RODER_DATA_DIR"] = str(config)
    os.environ["RODER_FLASH_BACKGROUND"] = "1"
    subprocess.run([cli, "--config-dir", config, "exec", "--skip-git-repo-check",
                    "--model", "roder/mock/mock", "Review Markdown tables"], cwd=root,
                   check=True, stdout=subprocess.DEVNULL)
    proc, win = start(binary, root)
    try:
        check_peek(win, root, evidence)
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        call("end_session", session=win["session"])
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    if args.evidence:
        args.evidence.mkdir(parents=True, exist_ok=True)
    cli = args.cli or args.binary.with_name("roder")
    with tempfile.TemporaryDirectory(prefix="flash-peek-") as tmp:
        run(args.binary.resolve(), cli.resolve(), Path(tmp).resolve(), args.evidence)
