"""Stress Flash against a persistent local thread with paged history and embedded PNGs."""
import argparse
import base64
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import re
import signal
import struct
import subprocess
import tempfile
import time
import uuid
import zlib

from gpui_resume import act, call, key, until


def solid_png(color):
    def chunk(kind, data):
        return (struct.pack(">I", len(data)) + kind + data
                + struct.pack(">I", zlib.crc32(kind + data)))
    width, height = 96, 64
    scanlines = (b"\0" + bytes(color) * width) * height
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">2I5B", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(scanlines)) + chunk(b"IEND", b""))


def gallery(root, count, batch, hd):
    if not hd:
        return [solid_png(((30 + count - 1 + j) % 256, 197, 103)) for j in range(batch)]
    art = Path(__file__).resolve().parents[1] / "docs/images/roder-terminal.png"
    path = root / "high-resolution.png"
    subprocess.run(["sips", "-z", "1080", "1920", str(art), "--out", str(path)],
                   check=True, stdout=subprocess.DEVNULL)
    png = path.read_bytes()
    images = []
    for j in range(batch):
        data = b"fixture\0" + str(j).encode()
        comment = b"tEXt" + data
        chunk = struct.pack(">I", len(data)) + comment + struct.pack(">I", zlib.crc32(comment))
        images.append(png[:-12] + chunk + png[-12:])
    return images


def seed(root, cli, count, batch, pictures=None, tool_gallery=False):
    config = root / "config"
    subprocess.run([cli, "--config-dir", config, "exec", "--skip-git-repo-check",
                    "--model", "roder/mock/mock", "Stress fixture"], cwd=root, check=True,
                   stdout=subprocess.DEVNULL)
    thread = next(config.glob("threads/*/metadata.json")).parent
    start = datetime.now(timezone.utc)
    seq = 0
    with (thread / "item_events.jsonl").open("a") as events:
        for index in range(count):
            turn = str(uuid.uuid4())
            for role in ("userMessage", "agentMessage"):
                seq += 1
                item = dict(type=role, status="completed", id=f"{turn}-{role}",
                            text=f"{role}-{index:05}")
                if role == "agentMessage" and index != count - 1:
                    item["text"] += "\n\n" + ("A wrapped paragraph with **bold** and `code`. " * 12 + "\n\n") * 3
                if role == "userMessage" and (index % 16 == 0 or index == count - 1):
                    item["images"] = []
                    for j in range(batch if index == count - 1 else 1):
                        png = pictures[j] if pictures and index == count - 1 else solid_png(((30 + index + j) % 256, 197, 103))
                        encoded = base64.b64encode(png).decode()
                        item["images"].append(dict(image_url="data:image/png;base64," + encoded))
                if role == "userMessage" and index == count - 1 and tool_gallery:
                    artifacts = []
                    for j, data in enumerate(pictures):
                        path = root/f"render-{j:02}.png"
                        path.write_bytes(data)
                        artifacts.append({"store_path": str(path)})
                    item = dict(type="toolExecution", id=f"{turn}-tool", toolCallId=turn,
                                toolName="media_generate_image", status="completed",
                                input={}, output=json.dumps({"artifacts":artifacts}))
                record = dict(seq=seq + 100, eventId=str(uuid.uuid4()), threadId=thread.name,
                              turnId=turn, timestamp=(start + timedelta(microseconds=seq)).isoformat(),
                              event=dict(type="itemCompleted", item=item))
                events.write(json.dumps(record) + "\n")
    # Direct event appends bypass the normal metadata checkpoint.
    path = thread / "metadata.json"
    metadata = json.loads(path.read_text())
    metadata["message_count"] += 2 * count - int(tool_gallery)
    path.write_text(json.dumps(metadata))
    return thread


def tree(w):
    return call("get_window_state", **w, include_screenshot=False, max_elements=700)["tree_markdown"]


def check_jump_spacing(win):
    snapshot = call("get_window_state", **win, tree_format="elements",
                    include_screenshot=False, max_elements=700)
    controls = snapshot["elements"]
    button = next(c["frame"] for c in controls
                  if c.get("role") == "AXButton" and c.get("label") == "Jump to latest")
    composer = next(c["frame"] for c in controls
                    if c.get("role") == "AXTextField" and c.get("label") == "Message")
    bar = next(c["frame"] for c in controls
               if c.get("role") == "AXScrollBar" and c.get("label") == "Conversation position")
    inset = bar["x"] - (button["x"] + button["w"])
    toolbar_y = composer["y"] + composer["h"] - 26
    assert abs(button["w"] - 24) <= 1 and abs(button["h"] - 24) <= 1, button
    assert abs(inset - 3) <= 1, (button, bar)
    assert button["x"] >= composer["x"] + composer["w"], (button, composer)
    assert button["y"] + button["h"] <= bar["y"] + bar["h"], (button, bar)
    assert abs(button["y"] + button["h"] / 2 - toolbar_y) <= 1, (button, composer)


def turn_position(view):
    match = re.search(r'AXSlider "Jump to turn" = "Turn (\d+) of (\d+)', view)
    return tuple(map(int, match.groups())) if match else (0, 0)


def check_no_turn_bar(view):
    for label in ("Jump to beginning", "Previous turn", "Next turn"):
        assert f'AXButton "{label}"' not in view, label
    assert not re.search(r'AXStaticText "Turn \d+ / \d+', view)


def check_history(win, root, count, last, hd, tool_gallery):
    first = "userMessage-00000"
    # The initial 160-item page contains at most 80 of our two-item turns.
    # A large inline gallery can instead consume an entire page by itself.
    if count > 81 and (not hd or tool_gallery):
        until(lambda: turn_position(tree(win))[1] > 80, "automatic fetch of older turns")
    view = tree(win)
    check_no_turn_bar(view)
    assert 'AXButton "Load earlier messages"' not in view
    assert last in view and 'AXButton "Jump to latest"' not in view, "prefetch moved the transcript"
    if first in view or count == 1:
        return

    _, loaded = turn_position(view)
    if 80 < loaded < count - 120:
        # Pick the first currently loaded turn, with no explicit page request.
        # The next page should appear above it without moving the selected
        # prompt. Repeat to catch a prefetch gate stuck after the first reply.
        for _ in range(2):
            _, rail, point = history_controls(win, root)
            x, y = point(rail, 2)
            call("click", **win, x=x, y=y)

            def anchored():
                current, total = turn_position(tree(win))
                return total if total > loaded and current == total - loaded + 1 else None

            loaded = until(anchored, "automatic older page preserving the chosen turn")
        act(win, "Jump to latest", "click")
        until(lambda: last in tree(win), "latest turn after prefetch")

    started = time.monotonic()
    key(win, "super+Home")
    # The stress run can span hundreds of pages. Give the seek a timeout
    # proportional to the fixture size, without sending any more clicks.
    deadline = started + max(45, count / 40)
    while time.monotonic() < deadline:
        view = tree(win)
        if first in view and 'AXButton "Jump to latest"' in view:
            break
        time.sleep(0.15)
    else:
        raise AssertionError(f"Jump to beginning stalled at {turn_position(view)}")
    print(f"Reached oldest turn in one jump and {time.monotonic()-started:.2f}s.", flush=True)
    check_no_turn_bar(view)
    check_jump_spacing(win)
    # Short conversations can fit entirely in the viewport. This path only
    # runs when the oldest and latest turns were on different screens.
    assert 'AXScrollBar "Conversation position"' in view
    if count >= 3:
        assert 'AXSlider "Jump to turn"' in view
        current, total = turn_position(view)
        # A tool gallery replaces the final user prompt in this fixture.
        assert current == 1 and total >= count - int(tool_gallery), (current, total)
        key(win, "super+alt+Down")
        until(lambda: turn_position(tree(win))[0] == 2, "next turn shortcut")
        key(win, "super+alt+Up")
        until(lambda: turn_position(tree(win))[0] == 1, "previous turn shortcut")

    if count >= 24:
        check_scrubbing(win, root, first, last)
    act(win, "Jump to latest", "click")
    until(lambda: last in (view := tree(win)) and 'AXButton "Jump to latest"' not in view,
          "latest turn after returning from history")


def history_controls(win, root):
    snap = call("get_window_state", **win, tree_format="elements", max_elements=700,
                screenshot_out_file=str(root/"history-controls.png"))
    bounds = snap["window_bounds"]
    scale = snap["screenshot_width"] / bounds["width"]
    frames = {e.get("label"): e["frame"] for e in snap["elements"] if e.get("frame")}
    bar, rail = frames["Conversation position"], frames["Jump to turn"]
    # Only the right scrollbar extends past the transcript alongside the composer.
    assert abs(bar["y"] - bounds["y"] - 48) <= 1, bar
    assert abs(bar["y"] + bar["h"] - bounds["y"] - bounds["height"]) <= 1, (bar, bounds)
    assert rail["y"] + rail["h"] <= frames["Message"]["y"], rail
    assert rail["x"] + rail["w"] < bar["x"], (rail, bar)
    preview = frames["Preview threads"]
    assert preview["y"] + preview["h"] < rail["y"], (preview, rail)

    def point(frame, y):
        return ((frame["x"] + frame["w"]/2 - bounds["x"]) * scale,
                (frame["y"] + y - bounds["y"]) * scale)

    return bar, rail, point


def check_scrubbing(win, root, first, last):
    bar, rail, point = history_controls(win, root)

    def drag(start, end):
        call("drag", **win, from_x=start[0], from_y=start[1], to_x=end[0], to_y=end[1],
             duration_ms=185, steps=14)

    def at_latest():
        view = tree(win)
        return last in view and 'AXButton "Jump to latest"' not in view

    # Hit the thumb just above the macOS corner resize target.
    bottom = point(bar, bar["h"] - 18)
    drag(point(bar, 14), bottom)
    until(at_latest, "scrollbar drag from the first turn to the last")
    drag(bottom, point(bar, bar["h"] * 0.25))
    until(lambda: first not in (view := tree(win)) and last not in view
          and 'AXButton "Jump to latest"' in view, "dragging the thumb from the window bottom")
    call("click", **win, x=bottom[0], y=bottom[1])
    until(at_latest, "scrollbar click beside the composer returns to latest")
    # The rail centres sparse turns and samples dense histories. Its middle
    # always represents the middle turn, independent of viewport height.
    x, y = point(rail, rail["h"] / 2)
    call("click", **win, x=x, y=y)

    def jumped():
        view = tree(win)
        current, total = turn_position(view)
        return (first not in view and last not in view and total > 1
                and abs((current - 1) / (total - 1) - 0.5) < 0.08)
    until(jumped, "turn rail click in the middle of the transcript")


def start(binary, root, thread=None):
    args = [binary, "--config-dir", root/"config", "--model", "roder/mock/mock"]
    if thread:
        args += ["resume", thread.name]
    proc = subprocess.Popen(args, cwd=root)
    try:
        win = until(lambda: call("list_windows", pid=proc.pid)["windows"], "Flash window")[0]
        # Coordinate actions must use the same CUA session as the screenshot.
        return proc, dict(pid=proc.pid, window_id=win["window_id"], session=f"history-{proc.pid}")
    except BaseException:
        proc.terminate()
        proc.wait()
        raise


def run(binary, cli, root, count, batch, finder, hd, tool_gallery, evidence):
    pictures = gallery(root, count, batch, hd)
    thread = seed(root, cli, count, batch, pictures, tool_gallery)
    processes = []
    try:
        started = time.monotonic()
        proc, win = start(binary, root, thread)
        processes.append(proc)
        if os.environ.get("RODER_FLASH_BACKGROUND"):
            # WindowServer can report the new window before AX can resize it.
            until(lambda: "AXWindow" in tree(win), "native window for the history layout")
            call("set_window_frame", **win, x=16, y=56, width=950, height=684)
        last = f"agentMessage-{count - 1:05}"
        until(lambda: last in tree(win), "latest turn on cold resume")
        print(f"{count} turns restored to latest in {time.monotonic()-started:.2f}s", flush=True)
        until(lambda: tree(win).count("AXImage") == batch, f"{batch} inline thumbnails")
        if evidence:
            from gpui_image_drag import capture_gallery
            capture_gallery(win, evidence)
        if finder:
            from gpui_image_drag import check_drag
            paths = check_drag(root, win, thread, pictures)
        endpoint = next((root/"config").glob("desktop/*/*/endpoint.json"))
        daemon = json.loads(endpoint.read_text())
        check_history(win, root, count, last, hd, tool_gallery)
        if count >= 512:
            session = next((root / "config").glob("desktop/*/tabs.json"))

            def cached_size():
                tabs = json.loads(session.read_text())["tabs"]
                size = next(t.get("transcript_size") for t in tabs if t["thread"] == thread.name)
                return size if size and not size["partial"] else None

            size = until(cached_size, "full thread extent saved before restart")
            assert size["messages"] >= 2 * count - int(tool_gallery), size
            assert size["height"] > count * 30 and size["width"] > 0, size
            print(f"Cached transcript: {size}", flush=True)
        edit = time.monotonic()
        act(win, "Message", "type_text", text="long-session editing", delay_ms=1)
        until(lambda: "long-session editing" in tree(win), "editor after paging")
        print(f"Typed and observed a draft in {time.monotonic()-edit:.2f}s.", flush=True)
        proc.kill()
        proc.wait()
        proc, win = start(binary, root)
        processes.append(proc)
        until(lambda: last in tree(win), "latest turn after restart")
        assert json.loads(endpoint.read_text()) == daemon
        until(lambda: "long-session editing" in tree(win), "long-session draft after restart")
        if count >= 512 and not finder:
            bar, _, point = history_controls(win, root)
            x, y = point(bar, bar["h"] * 0.25)
            call("click", **win, x=x, y=y)

            def reached_quarter():
                view = tree(win)
                if 'AXButton "Cancel jump"' in view:
                    return False
                return any(abs(int(i) / count - 0.25) < 0.12
                           for i in re.findall(r"(?:user|agent)Message-(\d+)", view))

            until(reached_quarter, "scrollbar seek into unloaded history after restart")
            key(win, "super+End")
            until(lambda: last in tree(win), "return to latest after cold seek")
        if finder:
            until(lambda: "fixture-00.png" in tree(win), "restored draft images")
            log = thread/"item_events.jsonl"
            offset = log.stat().st_size
            key(win, "Return")
            def submitted():
                with log.open("rb") as f:
                    f.seek(offset)
                    lines = f.read().splitlines()
                for line in lines:
                    item = json.loads(line)["event"].get("item", {})
                    if item.get("type") == "userMessage" and len(item.get("images", [])) == batch:
                        return item
            restored = until(submitted, "submit restored image draft")
            actual = {base64.b64decode(i["image_url"].split(",",1)[1]) for i in restored["images"]}
            assert actual == {Path(path).read_bytes() for path in paths}
            proc.kill()
            proc.wait()
            proc, win = start(binary, root)
            processes.append(proc)
            # The tail page may contain only the terminal event when a single
            # image message is larger than the history service's page budget.
            until(lambda: 'AXTextField "Message"' in tree(win), "composer after second restart")
            def has_sent_images():
                return tree(win).count('AXImage "image-') >= batch
            until(has_sent_images, "sent images restored as transcript thumbnails")
            print(f"Submitted the restored draft, verified {batch} payloads, and reopened its inline images.", flush=True)
        else:
            assert "AXImage" in tree(win)
        print(f"Paged to turn zero and resumed the same daemon with inline images.", flush=True)
    finally:
        for proc in processes:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=15)
            call("end_session", session=f"history-{proc.pid}")
            call("end_session", session=f"flash-act-{proc.pid}")
        for endpoint in (root/"config").glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--turns", type=int, default=2048)
    parser.add_argument("--batch", type=int, default=48)
    parser.add_argument("--finder", action="store_true", help="exercise foreground Finder drag gestures")
    parser.add_argument("--hd", action="store_true", help="use distinct 1920×1080 PNG files for the gallery")
    parser.add_argument("--tool-gallery", action="store_true", help="restore an image generation tool result instead of an attachment gallery")
    parser.add_argument("--evidence", type=Path, help="directory for the native gallery screenshot")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="roder-flash-stress-") as tmp:
        run(args.binary.resolve(), args.cli.resolve(), Path(tmp), args.turns, args.batch, args.finder, args.hd, args.tool_gallery, args.evidence)
