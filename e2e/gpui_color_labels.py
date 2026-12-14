"""Exercise Flash's project and thread label palettes in a background macOS window."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time

from gpui_image_drag import center
from gpui_long_history import start, tree
from gpui_resume import act, call, key, until


PROJECT = "roder"
FIRST = "Review sidebar shortcuts"
SECOND = "Improve Markdown tables"
PROJECT_MENU = 'AXMenu "Project tab actions"'
THREAD_MENU = 'AXMenu "Thread actions"'


@contextmanager
def client(binary, project):
    proc, win = start(binary, project)
    try:
        until(lambda: "AXWindow" in tree(win), "Flash accessibility tree")
        call("set_window_frame", **win, x=16, y=50, width=980, height=740)
        until(lambda: f'AXButton "Resume {FIRST}"' in tree(win), "saved mock history")
        if 'AXGroup "Project threads"' not in tree(win):
            key(win, "super+b")
        until(lambda: f'AXButton "{SECOND}"' in tree(win), "docked sidebar")
        yield win
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        call("end_session", session=win["session"])


def check_labels(win, project=None, first=None, second=None):
    # GPUI exposes aria_description as AXHelp on the control itself. Ignore
    # duplicate static titles in the welcome view and its Resume buttons.
    view = tree(win)
    for name, expected in [(PROJECT, project), (FIRST, first), (SECOND, second)]:
        role = "AXRadioButton" if name == PROJECT else "AXButton"
        row = next((line for line in view.splitlines() if f'{role} "{name}"' in line), None)
        assert row, (name, view)
        labels = re.findall(r"\b(\w+) label\b", row)
        assert labels == ([expected] if expected else []), (name, expected, row)


def snapshot(win, evidence, name):
    if evidence:
        call("get_window_state", **win, include_accessibility_tree=False,
             screenshot_out_file=str(evidence / f"{name}.png"))


def positions(win, project):
    # The welcome page repeats titles, so target the exact AX roles.
    state = call("get_window_state", **win, tree_format="elements", max_elements=700,
                 screenshot_out_file=str(project / "target.png"))
    bounds = state["window_bounds"]
    scale = state["screenshot_width"] / bounds["width"]
    points = {}
    for target in (PROJECT, FIRST, SECOND):
        role = "AXRadioButton" if target == PROJECT else "AXButton"
        frame = next(e["frame"] for e in state["elements"]
                     if e.get("role") == role and e.get("label") == target)
        x, y = center(frame)
        points[target] = ((x - bounds["x"]) * scale, (y - bounds["y"]) * scale)
    return points


def reorder(win, project):
    points = positions(win, project)
    x, y = points[FIRST]
    tx, ty = points[SECOND]
    call("drag", **win, from_x=x, from_y=y, to_x=tx, to_y=ty,
         duration_ms=240, steps=14)

    def exchanged():
        current = positions(win, project)
        return (current[FIRST][1] < current[SECOND][1]) != (y < ty)
    until(exchanged, "sidebar threads exchanged positions")
    return y > ty


def context_menu(win, project, target):
    x, y = positions(win, project)[target]
    call("right_click", **win, x=x, y=y)
    menu = PROJECT_MENU if target == PROJECT else THREAD_MENU
    until(lambda: menu in tree(win), menu)
    view = tree(win)
    for swatch in ("Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray", "Clear"):
        assert f'"{swatch} label"' in view, view
    return menu


def choose(win, project, target, color, evidence=None):
    menu = context_menu(win, project, target)
    snapshot(win, evidence, "project-menu" if target == PROJECT else "thread-menu")
    act(win, f"{color} label", "click")
    until(lambda: menu not in tree(win), "palette dismissal")


def run(binary, cli, project, evidence):
    config = project / "config"
    os.environ["RODER_DATA_DIR"] = str(config)
    os.environ["RODER_FLASH_BACKGROUND"] = "1"
    for title in (FIRST, SECOND):
        subprocess.run([cli, "--config-dir", config, "exec", "--skip-git-repo-check",
                        "--model", "roder/mock/mock", title], cwd=project, check=True,
                       stdout=subprocess.DEVNULL)
    try:
        with client(binary, project) as win:
            check_labels(win)
            choose(win, project, PROJECT, "Blue", evidence)
            check_labels(win, project="Blue")
            choose(win, project, FIRST, "Orange", evidence)
            first_on_top = reorder(win, project)
            check_labels(win, project="Blue", first="Orange")
        with client(binary, project) as win:
            check_labels(win, project="Blue", first="Orange")
            snapshot(win, evidence, "restored")
            points = positions(win, project)
            assert (points[FIRST][1] < points[SECOND][1]) == first_on_top
            key(win, "F6")
            key(win, "shift+f10")
            until(lambda: PROJECT_MENU in tree(win), "keyboard project menu")
            snapshot(win, evidence, "project-colors")
            key(win, "Escape")
            until(lambda: PROJECT_MENU not in tree(win), "cancel label change")
            check_labels(win, project="Blue", first="Orange")
            key(win, "F6")
            key(win, "Tab")
            for _ in range(1 if first_on_top else 2):
                key(win, "Down")
            key(win, "shift+f10")
            until(lambda: THREAD_MENU in tree(win), "keyboard thread menu")
            snapshot(win, evidence, "thread-colors")
            act(win, "Blue label", "click")
            until(lambda: THREAD_MENU not in tree(win), "thread color choice")
            check_labels(win, project="Blue", first="Blue")
            choose(win, project, PROJECT, "Blue")
            check_labels(win, first="Blue")
            key(win, "super+b")
            until(lambda: 'AXButton "Preview threads"' in tree(win), "undock sidebar")
            act(win, "Preview threads", "click")
            until(lambda: 'AXGroup "Floating project threads"' in tree(win), "floating sidebar")
            time.sleep(0.2)  # Allow the slide to settle before targeting a row.
            check_labels(win, first="Blue")
            choose(win, project, FIRST, "Clear")
        with client(binary, project) as win:
            check_labels(win)
            snapshot(win, evidence, "cleared")
        print("Passed labels, drag reordering, keyboard menus, relaunch and clearing in a floating sidebar.")
    finally:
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
    with tempfile.TemporaryDirectory(prefix="flash-labels-") as tmp:
        project = Path(tmp).resolve() / PROJECT
        project.mkdir()
        run(args.binary.resolve(), cli.resolve(), project, args.evidence)
