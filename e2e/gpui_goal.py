"""Exercise Flash's inline goal controls on macOS with a local mock thread."""
import json
import os
from pathlib import Path
import signal
import sys
import tempfile

from gpui_long_history import start, tree
from gpui_resume import act, key, until


def run(binary, root):
    objective = "Verify the inline controls on a long goal without opening the editor"
    proc, win = start(binary, root)
    try:
        act(win, "Message", "type_text", text="/goal " + objective)
        key(win, "Return")
        for action, state in [("Pause", "Goal"), ("Resume", "Goal paused"), ("Pause", "Goal")]:
            button = f"{action} goal"
            view = until(lambda: f'AXButton "{button}"' in (v := tree(win)) and v, button)
            assert f'AXButton "Edit {state}: {objective}"' in view, view
            assert 'AXDialog "Edit goal"' not in view, view
            act(win, button, "click")
        until(lambda: 'AXButton "Resume goal"' in tree(win), "paused again")
        act(win, f"Edit Goal paused: {objective}", "click")
        until(lambda: 'AXButton "Save"' in tree(win), "goal editor")
        print("Passed: inline pause, resume, pause and edit.")
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        for endpoint in (root / "config").glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="flash-goal-") as tmp:
        run(Path(sys.argv[1]).resolve(), Path(tmp))
