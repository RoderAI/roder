"""Real Finder drag-and-drop checks for the Flash history E2E on macOS."""
import json
from pathlib import Path
import subprocess

from gpui_resume import act, call, until


def elements(window):
    return call("get_window_state", **window, tree_format="elements", max_elements=700,
                include_screenshot=False)["elements"]


def center(frame):
    return (frame["x"] + frame["w"] / 2, frame["y"] + frame["h"] / 2)


def desktop_drag(source, target, capture_path):
    cap = call("get_desktop_state", max_image_dimension=0, screenshot_out_file=str(capture_path))
    scale = cap["screenshot_width"] / cap["screen_width"]
    call("drag", scope="desktop", delivery_mode="foreground",
         from_x=source[0] * scale, from_y=source[1] * scale,
         to_x=target[0] * scale, to_y=target[1] * scale, duration_ms=1100, steps=60)


def close(window):
    scoped = dict(window, session="flash-stress-close")
    state = call("get_window_state", **scoped, tree_format="elements", include_screenshot=False)
    button = next(e for e in state["elements"] if e.get("subrole") == "AXCloseButton")
    call("click", **scoped, element_token=button["element_token"])


def gallery_image(win):
    items = elements(win)
    composer = next(e["frame"] for e in items if e.get("label") == "Message")
    frame = next(e["frame"] for e in items if e["role"] == "AXWindow")
    return next((e for e in reversed(items) if e["role"] == "AXImage"
                 and frame["y"] + 125 < center(e["frame"])[1] < composer["y"] - 10), None)


def check_drag(root, win, thread, originals):
    folder = root / ("Flash drag " + root.name)
    folder.mkdir()
    for j, image in enumerate(originals):
        (folder / f"fixture-{j:02}.png").write_bytes(image)
    subprocess.run(["open", str(folder)], check=True)
    source = until(lambda: next((w for w in call("list_windows")["windows"]
                                 if w["title"] == folder.name), None), "Finder fixture window")
    finder = {k: source[k] for k in ("pid", "window_id")}
    try:
        call("set_window_frame", **finder, x=5, y=60, width=520, height=550)
        call("set_window_frame", **win, x=535, y=50, width=735, height=700)
        call("press_key", **finder, key="super+2")
        call("bring_to_front", **finder)
        call("bring_to_front", **win)
        image = until(lambda: gallery_image(win), "visible gallery thumbnail")
        session = next((root/"config").glob("desktop/*/tabs.json"))
        def saved_images():
            tabs = json.loads(session.read_text())["tabs"]
            return next(t.get("images", []) for t in tabs if t["thread"] == thread.name)
        composer = next(e["frame"] for e in elements(win) if e.get("label") == "Message")
        desktop_drag(center(image["frame"]), center(composer), root/"desktop.png")
        attached = until(saved_images, "gallery image dragged into composer")
        assert len(attached) == 1 and Path(attached[0]).read_bytes() in originals
        act(win, "Remove", "click")
        until(lambda: not saved_images(), "attachment removed")
        image = until(lambda: gallery_image(win), "gallery after removing the attachment")
        name = image["label"]
        dest = next(e["frame"] for e in elements(finder) if e["role"] == "AXCell"
                    and e.get("label", "").startswith("fixture-"))
        # Finder must receive the original file bytes from the outgoing drag.
        desktop_drag(center(image["frame"]), (dest["x"]+30, dest["y"]+205), root/"desktop.png")
        exported = until(lambda: (folder/name) if (folder/name).is_file() else None, "export to Finder")
        assert exported.read_bytes() in originals
        # Copy out proved the outgoing drag. Remove only this test-owned export so the
        # following Select All consists entirely of the 48 original fixture files.
        exported.unlink()
        call("bring_to_front", **win)
        call("bring_to_front", **finder)
        cell = next(e for e in elements(finder) if e["role"] == "AXCell" and
                    e.get("label", "").startswith("fixture-"))
        call("press_key", **finder, key="super+a")
        desktop_drag(center(cell["frame"]), center(image["frame"]), root/"desktop.png")
        def saved_batch():
            paths = saved_images()
            return paths if len(paths) == len(originals) else None
        paths = until(saved_batch, "dropped image batch saved in the thread draft")
        assert {Path(p).read_bytes() for p in paths} == {p.read_bytes() for p in folder.glob("*.png")}
        for fixture in folder.glob("fixture-*.png"):
            fixture.unlink()
        print(f"Finder exported the original PNG bytes and dropped {len(originals)} files into the draft.", flush=True)
        return paths
    finally:
        close(finder)

def capture_painted(window, output, region=None):
    """Confirm saturated fixture pixels inside the image, excluding the UI chrome."""
    def painted():
        snap = call("get_window_state", **window, include_accessibility_tree=False,
                    screenshot_out_file=str(output))
        bounds = snap["window_bounds"]
        scale = snap["screenshot_width"] / bounds["width"]
        frame = region or {"x": bounds["x"]+bounds["width"]*.15,
                           "y": bounds["y"]+bounds["height"]*.2,
                           "w": bounds["width"]*.7, "h": bounds["height"]*.6}
        crop = [str(round(n*scale)) for n in (frame["h"], frame["w"],
                frame["y"]-bounds["y"], frame["x"]-bounds["x"])]
        bmp = output.with_suffix(".bmp")
        subprocess.run(["sips", "-c", *crop[:2], "--cropOffset", *crop[2:],
                        "-s", "format", "bmp", str(output), "--out", str(bmp)],
                       check=True, stdout=subprocess.DEVNULL)
        data = bmp.read_bytes()
        bmp.unlink()
        offset = int.from_bytes(data[10:14], "little")
        stride = int.from_bytes(data[28:30], "little") // 8
        return stride >= 3 and sum(max(data[i:i+3])-min(data[i:i+3]) > 45
                                   for i in range(offset, len(data)-3, stride*13)) >= 4
    until(painted, "decoded image pixels in " + output.name)


def capture_preview(win, evidence):
    evidence.mkdir(parents=True, exist_ok=True)
    image = until(lambda: gallery_image(win), "visible inline image")
    capture_painted(win, evidence/"gallery.png", image["frame"])
    scoped = dict(win, session="flash-stress-preview")
    state = call("get_window_state", **scoped, tree_format="elements", max_elements=700,
                 include_screenshot=False)
    thumb = next(e for e in state["elements"] if e.get("label") == image["label"])
    call("click", **scoped, element_token=thumb["element_token"])
    def preview_window():
        return next((w for w in call("list_windows", pid=win["pid"])["windows"]
                     if w["title"] == image["label"]), None)
    preview = until(preview_window, "full-size image viewer")
    target = {k: preview[k] for k in ("pid", "window_id")}
    try:
        capture_painted(target, evidence/"preview.png")
    finally:
        close(target)
