"""Exercise nested Flash panes with independent mock threads in a background macOS window."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import signal
import tempfile

from gpui_color_labels import snapshot
from gpui_image_drag import center, elements
from gpui_long_history import seed, start, tree
from gpui_resume import act, call, check_delivery, key, until
from gpui_thread_actions import SWITCHER


PROMPTS = ("Review the keyboard shortcuts", "Check the thread sidebar", "Polish the model picker")
DRAFTS = ("Keep the shortcuts visible", "Add a quick preview", "Keep this compact")
ZOOM = "super+shift+Return"


@contextmanager
def client(binary, project, evidence, thread=None):
    proc, win = start(binary, project, thread)
    try:
        until(lambda: "AXWindow" in tree(win), "Flash accessibility tree")
        call("set_window_frame", **win, x=16, y=50, width=1080, height=760)
        yield win
    except Exception:
        if evidence and proc.poll() is None:
            snapshot(win, evidence, "failure")
            (evidence / "failure.txt").write_text(tree(win))
        raise
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        call("end_session", session=win["session"])


def fields(win):
    return [e for e in elements(win)
            if e.get("role") == "AXTextField" and e.get("label") == "Message"]


def panes(win):
    # The driver returns actionable elements. Measure each header from its grip to Close.
    controls = elements(win)
    handles = [e for e in controls if e.get("label", "").startswith("Drag to swap panes · ")]
    closes = [e["frame"] for e in controls if e.get("label") == "Close Pane"]
    for handle in handles:
        frame = handle["frame"]
        edge = min(c["x"] + c["w"] for c in closes
                   if c["x"] > frame["x"] and abs(c["y"] - frame["y"]) < 3)
        handle["grip"] = center(frame)
        frame["w"] = edge - frame["x"]
    return sorted(handles, key=lambda e: (e["frame"]["x"], e["frame"]["y"]))


def field_action(win, index, action, **params):
    token = (panes(win)[index] if action == "click" else fields(win)[0])["element_token"]
    result = call("run_steps", **win, steps=[{action: dict(element_token=token, **params)}],
                  observe={})
    assert result["steps"][0]["ok"], result


def saved(session):
    return json.loads(session.read_text())


def selected(session, index, count):
    state = saved(session)
    return len(state["tabs"]) == count and state["active"] == index


def populate(win, session, index):
    count = index + 1
    until(lambda: len(fields(win)) == 1 and selected(session, index, count),
          f"new pane {count} has focus")
    field_action(win, index, "type_text", text=PROMPTS[index], delay_ms=5)
    until(lambda: saved(session)["tabs"][index].get("draft") == PROMPTS[index],
          "prompt in the intended pane")
    key(win, "Return")
    until(lambda: tree(win).count('AXStaticText "hello from roder"') == count,
          f"mock response in each of {count} panes")
    field_action(win, index, "type_text", text=DRAFTS[index], delay_ms=5)
    until(lambda: [t.get("draft") for t in saved(session)["tabs"]] == list(DRAFTS[:count]),
          f"independent drafts for {count} threads")


def resize(win, project):
    left, right = [e["frame"] for e in panes(win)]
    assert left["x"] + left["w"] < right["x"] and abs(left["y"] - right["y"]) < 2, (left, right)
    # The first split bisects the undocked workspace. Drag the divider
    # in screenshot pixels, then verify the rendered change in AX points.
    state = call("get_window_state", **win, include_accessibility_tree=False,
                 screenshot_out_file=str(project / "before-drag.png"))
    scale = state["screenshot_width"] / state["window_bounds"]["width"]
    x, y = state["screenshot_width"] / 2, state["window_bounds"]["height"] * scale / 2
    call("drag", **win, from_x=x, from_y=y, to_x=x + 70 * scale, to_y=y,
         duration_ms=240, steps=14)
    until(lambda: panes(win)[0]["frame"]["w"] > left["w"] + 45, "wider left pane")
    assert panes(win)[1]["frame"]["w"] < right["w"] - 45


def swap(win, project, session, source, target):
    state = call("get_window_state", **win, include_accessibility_tree=False,
                 screenshot_out_file=str(project / "before-swap.png"))
    bounds = state["window_bounds"]
    scale = state["screenshot_width"] / bounds["width"]
    x, y = panes(win)[source]["grip"]
    tx, ty = center(panes(win)[target]["frame"])
    expected = [pane["label"] for pane in panes(win)]
    expected[source], expected[target] = expected[target], expected[source]
    call("drag", **win, from_x=(x - bounds["x"]) * scale, from_y=(y - bounds["y"]) * scale,
         to_x=(tx - bounds["x"]) * scale, to_y=(ty + 70 - bounds["y"]) * scale,
         duration_ms=420, steps=26)
    until(lambda: [p["label"] for p in panes(win)] == expected, "pane positions exchanged")
    assert len(fields(win)) == 1 and DRAFTS[saved(session)["active"]] in tree(win)


def check_layout(win, session):
    until(lambda: len(panes(win)) == 3 and len(fields(win)) == 1
          and DRAFTS[saved(session)["active"]] in tree(win), "only the focused draft is visible")
    left, top, bottom = [e["frame"] for e in panes(win)]
    assert left["x"] + left["w"] < top["x"] and left["w"] > top["w"] + 80, (left, top)
    assert abs(top["x"] - bottom["x"]) < 2 and top["y"] + top["h"] < bottom["y"], (top, bottom)
    state = saved(session)
    assert len({t["thread"] for t in state["tabs"]}) == 3, state
    assert [t.get("draft") for t in state["tabs"]] == list(DRAFTS), state
    [layout] = state["panes"]
    root = layout["Pair"]
    assert root["direction"] == "Right" and root["children"][0] == {"Leaf": 0}, layout
    stacked = root["children"][1]["Pair"]
    assert stacked["direction"] == "Down" and stacked["children"] == [{"Leaf": 1}, {"Leaf": 2}], layout
    return layout


def check_switching(win, project, evidence):
    session = next((project / "config").glob("desktop/*/tabs.json"))
    key(win, "super+t")
    until(lambda: selected(session, 2, 3) and len(panes(win)) == 2, "replace left pane")
    assert "agentMessage-00511" not in tree(win)
    key(win, "super+b")
    act(win, "Stress fixture", "click")
    until(lambda: "agentMessage-00511" in tree(win), "resume history in the focused pane")
    act(win, "Hold this draft", "click")
    until(lambda: selected(session, 1, 3), "focus already visible thread from sidebar")
    assert "agentMessage-00511" in tree(win)
    snapshot(win, evidence, "sidebar")
    key(win, "super+b")
    key(win, "super+k")
    act(win, SWITCHER, "type_text", text="split down")
    key(win, "Return")
    until(lambda: len(panes(win)) == 3, "split down from command palette")
    layout = saved(session)["panes"]
    other = project.parent / "another"
    other.mkdir()
    key(win, "super+k")
    act(win, SWITCHER, "type_text", text=str(other))
    act(win, f"Open {other}", "click")
    until(lambda: len(fields(win)) == 1 and str(other) in tree(win), "unsplit second project")
    key(win, "super+1")
    until(lambda: len(panes(win)) == 3, "return to split project")
    assert saved(session)["panes"] == layout
    print("Passed sidebar replacement, focus, command palette and per-project layout.")


def check_history(binary, cli, project, evidence):
    project.mkdir()
    config = project / "config"
    os.environ["RODER_DATA_DIR"] = str(config)
    thread = seed(project, cli, 512, 2)
    try:
        with client(binary, project, evidence, thread) as win:
            until(lambda: "agentMessage-00511" in tree(win), "resumed long thread")
            act(win, "Split Right", "click")
            until(lambda: len(panes(win)) == 2, "split right from toolbar")
            field_action(win, 1, "type_text", text="Hold this draft")
            key(win, "super+ctrl+Left")
            key(win, "super+Home")
            until(lambda: "userMessage-00000" in tree(win), "oldest turn in left pane")
            key(win, "super+ctrl+Right")
            key(win, "Return")
            until(lambda: 'AXStaticText "Hold this draft"' in tree(win), "right pane submission")
            view = tree(win)
            assert "userMessage-00000" in view and "agentMessage-00511" not in view
            act(win, "Jump to latest", "click")
            until(lambda: "agentMessage-00511" in tree(win), "return to latest in left pane")
            assert 'AXStaticText "Hold this draft"' in tree(win)
            snapshot(win, evidence, "history")
            print("Passed toolbar split and independent scroll across 512 turns.")
            check_switching(win, project, evidence)
    finally:
        stop_daemon(config)


def stop_daemon(config):
    for endpoint in config.glob("desktop/*/*/endpoint.json"):
        os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
        until(lambda: not endpoint.exists(), "daemon shutdown")


def run(binary, project, evidence):
    config = project / "config"
    os.environ["RODER_DATA_DIR"] = str(config)
    os.environ["RODER_FLASH_BACKGROUND"] = "1"
    try:
        with client(binary, project, evidence) as win:
            session = until(lambda: next(config.glob("desktop/*/tabs.json"), None), "saved session")
            populate(win, session, 0)
            key(win, "super+d")
            populate(win, session, 1)
            resize(win, project)
            snapshot(win, evidence, "split-right")
            key(win, "super+shift+d")
            populate(win, session, 2)
            layout = check_layout(win, session)
            snapshot(win, evidence, "nested")
            swap(win, project, session, 0, 2)
            assert saved(session)["panes"][0]["Pair"]["children"][0] == {"Leaf": 2}
            swap(win, project, session, 2, 0)
            assert check_layout(win, session) == layout
            field_action(win, 0, "click")
            until(lambda: selected(session, 0, 3), "clicked left pane has focus")
            for direction, expected in (("Right", 1), ("Down", 2), ("Left", 0)):
                key(win, f"super+ctrl+{direction}")
                until(lambda: selected(session, expected, 3), f"focus pane {direction}")
            key(win, ZOOM)
            until(lambda: len(fields(win)) == 1 and DRAFTS[0] in tree(win), "zoomed left pane")
            snapshot(win, evidence, "zoom")
            key(win, ZOOM)
            assert check_layout(win, session) == layout
            print("Passed nested pane swaps, resize, independent submissions, focused drafts and zoom.")

        with client(binary, project, evidence) as win:
            assert check_layout(win, session) == layout
            assert selected(session, 0, 3), "focus did not survive relaunch"
            snapshot(win, evidence, "restored")
            for tab, prompt in zip(saved(session)["tabs"], PROMPTS):
                check_delivery(config / "threads" / tab["thread"], [prompt])
            field_action(win, 2, "click")
            until(lambda: selected(session, 2, 3), "focus bottom right pane")
            key(win, "super+w")
            until(lambda: len(panes(win)) == 2 and selected(session, 1, 2), "promoted sibling")
            view = tree(win)
            assert DRAFTS[0] not in view and DRAFTS[1] in view
            key(win, "super+w")
            until(lambda: len(fields(win)) == 1 and selected(session, 0, 1), "single pane")
            assert DRAFTS[0] in tree(win) and not saved(session).get("panes")
            assert {tab["draft"] for tab in saved(session)["drafts"]} == set(DRAFTS[1:])
            print("Passed restored geometry and focus, thread isolation and closing without draft loss.")
    finally:
        stop_daemon(config)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--evidence", type=Path)
    parser.add_argument("--cli", type=Path, help="seed and test a second long-history workspace")
    args = parser.parse_args()
    if args.evidence:
        args.evidence.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="flash-panes-") as tmp:
        project = Path(tmp).resolve() / "roder"
        project.mkdir()
        run(args.binary.resolve(), project, args.evidence)
        if args.cli:
            check_history(args.binary.resolve(), args.cli.resolve(), project.parent / "history", args.evidence)
