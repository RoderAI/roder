"""macOS CUA regression for native file selection, draft restoration and queue controls."""
import argparse
import base64
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile

from gpui_resume import act, call, key, until
from gpui_long_history import tree
from gpui_image_drag import center, elements


def queue_rows(controls):
    rows = [e for e in controls if e.get("role") == "AXStaticText"
            and e.get("label", "").startswith("Queued · ")]
    return sorted(rows, key=lambda e: e["frame"]["y"])


def check_queue_layout(rows, controls):
    # Accessibility frames are in points, independent of screenshot scale.
    first, second = [center(row["frame"]) for row in rows]
    assert abs(second[1] - first[1] - 35) <= 2, (first, second)
    previous_x = max(first[0], second[0])
    for label in ("Steer", "Delete", "More actions"):
        buttons = [center(e["frame"]) for e in controls
                   if e.get("role") == "AXButton" and e.get("label") == label]
        column = []
        for _, y in (first, second):
            matches = [x for x, cy in buttons if abs(cy - y) <= 2]
            assert len(matches) == 1 and matches[0] > previous_x, (label, y, buttons)
            column.append(matches[0])
        assert abs(column[0] - column[1]) <= 2, (label, column)
        previous_x = max(column)


def drag_first_below_second(win, root):
    snap = call("get_window_state", **win, tree_format="elements", max_elements=700,
                screenshot_out_file=str(root/"queue-before-drag.png"))
    bounds = snap["window_bounds"]
    scale = snap["screenshot_width"] / bounds["width"]

    def point(row):
        x, y = center(row["frame"])
        return ((x - bounds["x"]) * scale, (y - bounds["y"]) * scale)

    rows = queue_rows(snap["elements"])
    check_queue_layout(rows, snap["elements"])
    start, end = map(point, rows)
    call("drag", **win, from_x=start[0], from_y=start[1], to_x=end[0], to_y=end[1],
         duration_ms=205, steps=13)


def run(binary, root, evidence):
    config = root/"config"
    processes = []
    def launch():
        trace = root/f"client-{len(processes)}.jsonl"
        proc = subprocess.Popen([binary, "--config-dir", config, "--record-api-transcript", trace,
                                 "--model", "roder/mock/mock"], cwd=root,
                                # A pipe-backed stand-in waits for Stop without accessing audio hardware.
                                env=dict(os.environ, RODER_MOCK_RESPONSE_DELAY_MS="60000",
                                         RODER_VOICE_RECORD_COMMAND="/bin/cat"))
        processes.append(proc)
        window = until(lambda: next((w for w in call("list_windows", pid=proc.pid)["windows"]
                                     if w["title"] == "Roder Flash"), None), "workspace window")
        win = dict(pid=proc.pid, window_id=window["window_id"], session=f"composer-{proc.pid}")
        until(lambda: 'AXTextField "Message"' in tree(win), "composer")
        return proc, win, trace

    def pick(win, path):
        act(win, "Add files", "click")
        panel = until(lambda: next((w for w in call("list_windows", pid=win["pid"])["windows"]
                                    if w["title"] == "Open"), None), "native Open panel")
        dialog = dict(pid=win["pid"], window_id=panel["window_id"])
        act(dialog, "Downloads", "click")
        act(dialog, path.name, "click")
        # A selection may already have dismissed the panel while the draft is saving.
        if not saved(path.name) and any(
                w["window_id"] == panel["window_id"]
                for w in call("list_windows", pid=win["pid"])["windows"]):
            act(dialog, "Add files", "click")
        until(lambda: saved(path.name), "saved attachment " + path.name)

    def saved(name):
        for path in config.glob("desktop/*/tabs.json"):
            if any(Path(f).name == name for t in json.loads(path.read_text())["tabs"] for f in t.get("images", [])):
                return True
        return False

    def rpc(trace, method, predicate):
        # The app can still be writing the last record during a poll.
        records = [json.loads(line) for line in trace.read_bytes().split(b"\n")[:-1]]
        for req in records:
            request = req.get("request", {})
            if request.get("method") != method or not predicate(request.get("params", {})):
                continue
            for res in records:
                if res.get("requestSeq") == req["seq"]:
                    assert "error" not in res["response"], res["response"]
                    return request["params"], res["response"].get("result")

    files = []
    try:
        proc, win, trace = launch()
        controls = call("get_window_state", **win, tree_format="elements", include_screenshot=False)["elements"]
        composer = next(c["frame"] for c in controls if c.get("label") == "Message")
        assert 0 < composer["h"] <= 100 and 0 < composer["w"] <= 736, composer
        for name in ("Add files", "Dictate", "Send", "Threads", "Commands", "Open Folder"):
            assert any(c.get("label") == name and c["role"] == "AXButton" for c in controls), name
        act(win, "Dictate", "click")
        until(lambda: 'AXButton "Stop dictation"' in tree(win), "active recording")
        key(win, "Escape")
        until(lambda: 'AXButton "Dictate"' in tree(win), "cancelled dictation")
        for suffix, content in [(".txt", b"retry_window = 42"), (".bin", b"\x00\xff\x13")]:
            with tempfile.NamedTemporaryFile(prefix="000-Flash-context-", suffix=suffix,
                                             dir=Path.home()/"Downloads", delete=False) as f:
                f.write(content)
                files.append(Path(f.name))
            pick(win, files[-1])
            if len(files) == 2:
                labels = [f"Remove {file.name}" for file in files]

                def removal_centers():
                    buttons = {e["label"]: center(e["frame"]) for e in elements(win)
                               if e.get("role") == "AXButton" and e.get("label") in labels}
                    return [buttons[label] for label in labels] if len(buttons) == 2 else None

                first, second = until(removal_centers, "both attachment trash buttons")
                assert first[0] < second[0] and abs(first[1] - second[1]) <= 2, (first, second)
                act(win, labels[1], "click")
                until(lambda: saved(files[0].name) and not saved(files[1].name),
                      "only the selected attachment removed")
                pick(win, files[1])
            files[-1].unlink()
        proc.terminate(); proc.wait(timeout=15)
        proc, win, trace = launch()
        until(lambda: all(saved(f.name) for f in files), "restored attachments")
        act(win, "Message", "type_text", text="Review these files")
        act(win, "Send", "click")
        params, _ = until(lambda: rpc(trace, "turn/start", lambda p: "retry_window" in str(p)), "attached turn/start")
        message = next(i["text"] for i in params["input"] if i["type"] == "text")
        docs = json.loads(message.split("Attached files (JSON):\n")[1])
        assert {d["name"] for d in docs} == {f.name for f in files}
        assert docs[0]["content"] == "retry_window = 42" and base64.b64decode(docs[1]["content"]) == b"\x00\xff\x13"
        until(lambda: 'AXButton "Steer now"' in tree(win), "running turn")
        with tempfile.NamedTemporaryFile(prefix="000-Flash-queued-", suffix=".md",
                                         dir=Path.home()/"Downloads", delete=False) as f:
            f.write(b"Queued file contents.")
            files.append(Path(f.name))
        pick(win, files[-1])
        files[-1].unlink()
        act(win, "Message", "type_text", text="First follow-up", delay_ms=10)
        until(lambda: "First follow-up" in tree(win), "follow-up typed")
        key(win, "Return")
        first, = until(lambda: queue_rows(elements(win)), "queued by Return")
        assert first["label"].startswith("Queued · First follow-up"), first["label"]
        _, original = until(lambda: rpc(trace, "desktop/queue", lambda p: p.get("action") == "add"
                                        and p["display"].startswith("First follow-up")), "original queue entry")
        act(win, "More actions", "click")
        until(lambda: 'AXButton "Edit"' in tree(win), "queued message menu")
        act(win, "Edit", "click")
        until(lambda: 'AXButton "Save"' in tree(win) and 'AXButton "Cancel"' in tree(win), "queue edit controls")
        until(lambda: f'AXButton "Remove {files[-1].name}"' in tree(win) and not saved(files[-1].name),
              "queued file chip kept out of the ordinary saved draft")
        key(win, "super+a")
        act(win, "Message", "type_text", text="Revised follow-up")
        until(lambda: "Revised follow-up" in tree(win), "replacement typed")
        act(win, "Save", "click")
        edit, updated = until(lambda: rpc(trace, "desktop/queue", lambda p: p.get("action") == "saveEdit"),
                              "in-place queue edit")
        assert len(original) == len(updated) == 1
        assert edit["id"] == original[0][0] == updated[0][0]
        assert updated[0][1].startswith("Revised follow-up")
        until(lambda: "Queued · Revised follow-up" in tree(win), "edited follow-up saved")
        discard = "Discard this follow-up"
        act(win, "Message", "type_text", text=discard)
        act(win, "Queue", "click")
        _, before = until(lambda: rpc(trace, "desktop/queue", lambda p: p.get("action") == "add"
                                      and p.get("display") == discard), "second follow-up queued")
        revised, discarded = before
        assert revised == updated[0] and discarded[1] == discard, before

        def shows_queue(*expected):
            rows = queue_rows(elements(win))
            return len(rows) == len(expected) and all(
                row["label"].startswith(f"Queued · {text}") for row, text in zip(rows, expected))

        until(lambda: shows_queue("Revised follow-up", discard), "initial queue order")
        drag_first_below_second(win, root)
        move, after = until(lambda: rpc(trace, "desktop/queue", lambda p: p.get("action") == "move"),
                            "queue move acknowledgement")
        assert move["id"] == revised[0] and move["targetId"] == discarded[0] and move["after"], move
        assert after == [discarded, revised], after
        until(lambda: shows_queue(discard, "Revised follow-up"), "dragged queue order")
        if evidence:
            evidence.mkdir(parents=True, exist_ok=True)
            call("get_window_state", **win, include_accessibility_tree=False,
                 screenshot_out_file=str(evidence/"composer-queue.png"))
        act(win, "Delete", "click")
        until(lambda: rpc(trace, "desktop/queue", lambda p: p.get("action") == "take"
                          and p.get("id") == discarded[0]), "correct queued item deleted")
        until(lambda: shows_queue("Revised follow-up"), "only the edited row remains")
        act(win, "Steer", "click")
        steer, steered = until(lambda: rpc(trace, "desktop/queue", lambda p: p.get("action") == "steer"), "queued steer acknowledgement")
        assert steer["id"] == revised[0]
        assert "Queued file contents." in steered[0]["text"] and steered[0]["text"].startswith("Revised follow-up")
        until(lambda: shows_queue(), "empty queue after steering")
        act(win, "Message", "type_text", text="Steer without queueing")
        act(win, "Steer now", "click")
        direct, _ = until(lambda: rpc(trace, "turn/steer", lambda p: "Steer without queueing" in str(p)), "direct steer acknowledgement")
        assert direct["expectedTurnId"]
        print("Passed document and binary selection, restoration, exact delivery, queue editing, drag reordering, deletion and both steer paths.")
    finally:
        for path in files:
            path.unlink(missing_ok=True)
        for proc in processes:
            if proc.poll() is None:
                proc.terminate(); proc.wait(timeout=15)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="flash-composer-") as tmp:
        run(args.binary.resolve(), Path(tmp), args.evidence)
