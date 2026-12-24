"""Drive a native Wayland client through Weston's X11 backend under Xvfb."""
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time

from gpui_resume import check_delivery, until


def check_window_controls(xdo, wait_for, output):
    # Weston positions the surface. Locate its top edge by the solid first
    # row of Flash's default title bar, independent of the desktop offset.
    width = int(subprocess.check_output(["xdotool", "getdisplaygeometry"]).split()[0])
    # Flash follows the system appearance, so accept the light and dark defaults
    # (themes/light.css and ChromeColors in crates/roder-gpui/src/theme.rs).
    panels = [bytes.fromhex("fafafa"), bytes.fromhex("252422")]

    def frame():
        pixels = subprocess.check_output(["import", "-window", "root", "-depth", "8", "rgb:-"])
        stride = width * 3
        for offset in range(0, len(pixels), stride):
            row = pixels[offset:offset + stride]
            for panel in panels:
                if row.count(panel) > 900:
                    return row.find(panel) // 3, offset // stride, row.rfind(panel) // 3 + 1
        return None

    def click(bounds, index):
        # Weston's default layout has Close at the right, then Zoom and Minimize.
        _, top, right = bounds
        xdo("mousemove", str(right - 24 - index * 32), str(top + 24), "click", "1")

    normal = wait_for(frame, "Flash title bar")
    click(normal, 1)

    def maximized():
        bounds = frame()
        if bounds and bounds[2] - bounds[0] > normal[2] - normal[0]:
            return bounds
        return None

    enlarged = wait_for(maximized, "maximize button")
    subprocess.run(["import", "-window", "root", output / "maximized.png"], check=True)
    click(enlarged, 1)
    wait_for(lambda: frame() == normal, "restore button")
    click(normal, 2)
    wait_for(lambda: frame() is None, "minimize button")
    xdo("key", "super+Tab")
    wait_for(lambda: frame() == normal, "Weston window switcher")
    click(normal, 0)


def run(binary, output):
    with tempfile.TemporaryDirectory(prefix="flash-wayland-") as directory:
        root = Path(directory)
        config = root / "config"
        env = dict(os.environ, XDG_RUNTIME_DIR=directory, RODER_DATA_DIR=str(config))
        env.pop("WAYLAND_DISPLAY", None)
        socket = "wayland-flash"
        compositor = subprocess.Popen(
            ["weston", "--backend=x11-backend.so", "--socket=" + socket,
             "--width=1280", "--height=850", "--use-pixman", "--idle-time=0"], env=env)
        client = None
        try:
            until(lambda: (root / socket).is_socket(), "Weston socket")
            # Only the test driver and Weston can see X11.
            env.pop("DISPLAY", None)
            env["WAYLAND_DISPLAY"] = socket
            client = subprocess.Popen([binary, "--config-dir", config, "--model", "roder/mock/mock"],
                                      cwd=root, env=env)

            def wait_for(predicate, description):
                def checked():
                    if client.poll() is not None or compositor.poll() is not None:
                        raise RuntimeError(f"Desktop exited while waiting for {description}")
                    return predicate()
                return until(checked, description)

            session = wait_for(lambda: next(config.glob("desktop/*/tabs.json"), None), "session")

            def state():
                return json.loads(session.read_text())

            def xdo(*args):
                subprocess.run(["xdotool", *args], check=True)

            tabs = wait_for(lambda: state()["tabs"], "Wayland thread")
            thread = config / "threads" / tabs[0]["thread"]
            # The Weston window is centered in the isolated 1440x960 X display.
            xdo("mousemove", "720", "480", "click", "1")
            prompt = "Wayland desktop test"
            xdo("type", "--delay", "45", prompt)
            wait_for(lambda: state()["tabs"][0].get("draft") == prompt, "keyboard input")
            xdo("key", "Return")
            events = thread / "events.jsonl"
            wait_for(lambda: events.exists() and '"turn.completed"' in events.read_text(),
                     "Wayland mock response")
            check_delivery(thread, [prompt])
            xdo("key", "ctrl+b")
            wait_for(lambda: state()["open_sidebars"], "Wayland sidebar")
            time.sleep(0.7)
            subprocess.run(["import", "-window", "root", output / "wayland-chat.png"], check=True)
            check_window_controls(xdo, wait_for, output)
            assert client.wait(timeout=15) == 0
        finally:
            for proc in (client, compositor):
                if proc is not None and proc.poll() is None:
                    proc.terminate()
                    proc.wait(timeout=15)
            for path in config.glob("desktop/*/*/endpoint.json"):
                os.kill(json.loads(path.read_text())["pid"], signal.SIGINT)
                until(lambda: not path.exists(), "Wayland daemon shutdown")
