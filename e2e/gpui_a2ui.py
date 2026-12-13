"""Run with python3 e2e/gpui_a2ui.py /path/to/roder-gpui on a Mac with cua-driver."""
import argparse
import json
import os
from pathlib import Path
import signal
import tempfile

from gpui_long_history import seed, start, tree
from gpui_resume import act, call, until


def run(binary, root, screenshot):
    fixture = Path(__file__).resolve().parents[1] / "crates/roder-a2ui/examples/planner.jsonl"
    thread = seed(root, binary.with_name("roder"), 1, 0)
    path = thread / "item_events.jsonl"
    rows = path.read_text().splitlines()
    # Keep the indexed event log byte offsets intact. Only rewrite
    # the synthetic turn that seed appended after the recorded session.
    first = json.loads(rows[-2])
    first["event"]["item"]["text"] = "Can you estimate the cost of a workshop for eight?"
    rows[-2] = json.dumps(first)
    last = json.loads(rows[-1])
    last["event"]["item"]["text"] = (
        "Here is a workshop estimate.\n\n```a2ui\n" + fixture.read_text() + "```\n\nAdjust the guest count to recalculate."
    )
    rows[-1] = json.dumps(last)
    path.write_text("\n".join(rows) + "\n")
    proc, window = start(binary, root, thread)
    try:
        # GPUI pauses the display link of entirely occluded windows.
        call("set_window_frame", **window, x=16, y=50, width=980, height=820)
        until(lambda: 'AXButton "Create estimate"' in tree(window), "interactive estimate")
        until(lambda: "£376.00" in tree(window), "bound initial total")
        if screenshot:
            call("get_window_state", **window, screenshot_out_file=str(screenshot))
        act(window, "Message", "type_text", text="Review", delay_ms=18)
        until(lambda: 'AXTextField "Message" = "Review"' in tree(window), "initial draft")
        act(window, "Include lunch at £14 per guest", "click")
        until(lambda: "£264.00" in tree(window), "recomputed estimate")
        act(window, "Workshop name", "type_text", text=" 2026", delay_ms=18)
        until(lambda: "sprint 2026" in tree(window), "edited workshop")
        assert 'AXTextField "Message" = "Review"' in tree(window)
        act(window, "Create estimate", "click")

        def draft_ready():
            return any('AXTextField "Message" = "Review Action · Create an estimate' in line
                       and "sprint 2026" in line and "£264.00" in line
                       for line in tree(window).splitlines())

        until(draft_ready, "action draft with live form values")
        print("Replayed a native A2UI card, changed its bound total and staged the action for review.")
    finally:
        proc.terminate()
        proc.wait()
        call("end_session", session=window["session"])
        for endpoint in (root / "config").glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("binary", type=Path)
    parser.add_argument("--screenshot", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="flash-a2ui-") as tmp:
        root = Path(tmp).resolve()
        os.environ["RODER_DATA_DIR"] = str(root / "config")
        os.environ["RODER_FLASH_BACKGROUND"] = "1"
        run(args.binary.resolve(), root, args.screenshot)
