"""Stress Flash against a persistent local thread with paged history and embedded PNGs."""
import argparse
import base64
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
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
    return thread


def tree(w):
    return call("get_window_state", **w, include_screenshot=False, max_elements=700)["tree_markdown"]


def start(binary, root, thread=None):
    args = [binary, "--config-dir", root/"config", "--model", "roder/mock/mock"]
    if thread:
        args += ["resume", thread.name]
    proc = subprocess.Popen(args, cwd=root)
    try:
        win = until(lambda: call("list_windows", pid=proc.pid)["windows"], "Flash window")[0]
        return proc, dict(pid=proc.pid, window_id=win["window_id"])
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
        last = f"agentMessage-{count - 1:05}"
        until(lambda: last in tree(win), "latest turn on cold resume")
        print(f"{count} turns restored to latest in {time.monotonic()-started:.2f}s", flush=True)
        before = tree(win)
        if before.count("AXImage") < batch and "Load earlier messages" in before:
            act(win, "Load earlier messages", "click")
        until(lambda: tree(win).count("AXImage") == batch, f"{batch} inline thumbnails")
        if evidence:
            from gpui_image_drag import capture_preview
            capture_preview(win, evidence)
        if finder:
            from gpui_image_drag import check_drag
            paths = check_drag(root, win, thread, pictures)
        endpoint = next((root/"config").glob("desktop/*/*/endpoint.json"))
        daemon = json.loads(endpoint.read_text())
        paging = time.monotonic()
        for page in range((count * 2 + 119) // 120 + 4):
            snapshot = tree(win)
            if 'Load earlier messages' not in snapshot:
                break
            act(win, "Load earlier messages", "click")
            until(lambda: tree(win) != snapshot, "earlier page")
        else:
            raise AssertionError("History pagination did not reach the beginning")
        if page == 0:
            # A short thread fits in one history page but still spans many screens.
            def scroll_to_first():
                if "userMessage-00000" in tree(win):
                    return True
                scoped = dict(win, session="flash-scroll-to-first")
                snap = call("get_window_state", **scoped, include_accessibility_tree=False,
                            screenshot_out_file=str(root/"scroll.png"))
                call("scroll", **scoped, x=snap["screenshot_width"]//2,
                     y=snap["screenshot_height"]//3, direction="up", amount=90)
            until(scroll_to_first, "first message on the only history page")
        until(lambda: "userMessage-00000" in tree(win), "earliest turn")
        print(f"Reached oldest turn in {page} page clicks and {time.monotonic()-paging:.2f}s.", flush=True)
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
            for _ in range(3):
                if has_sent_images():
                    break
                if "Load earlier messages" not in tree(win):
                    break
                previous = tree(win)
                act(win, "Load earlier messages", "click")
                until(lambda: tree(win) != previous, "page containing submitted message")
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
    parser.add_argument("--evidence", type=Path, help="directory for native gallery and preview screenshots")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="roder-flash-stress-") as tmp:
        run(args.binary.resolve(), args.cli.resolve(), Path(tmp), args.turns, args.batch, args.finder, args.hd, args.tool_gallery, args.evidence)
