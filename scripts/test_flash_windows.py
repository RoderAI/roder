"""Check a portable Flash archive on a Windows desktop with an isolated project."""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import tomllib
import zipfile


def workspace_window(pid):
    user = ctypes.windll.user32
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _):
        owner = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True

    user.EnumWindows(visit, 0)
    return next(iter(found), None)


def exercise_composer(window, session, config):
    def active():
        state = json.loads(session.read_bytes())
        return state["tabs"][state["active"]]

    def post(message, key, flags):
        if not ctypes.windll.user32.PostMessageW(window, message, key, flags):
            raise ctypes.WinError()

    # Target only this test window, even if another app has focus.
    prompt = "Windows desktop test"
    for char in prompt:
        post(0x0102, ord(char), 1)  # WM_CHAR
    for _ in range(100):
        if active().get("draft") == prompt:
            break
        time.sleep(0.1)
    else:
        raise TimeoutError("Flash did not persist typed text")
    events = config / "threads" / active()["thread"] / "events.jsonl"
    post(0x0100, 13, 0x001C0001)  # Enter down
    post(0x0101, 13, 0xC01C0001)  # Enter up
    for _ in range(150):
        if events.exists() and b'"turn.completed"' in events.read_bytes():
            return
        time.sleep(0.2)
    raise TimeoutError("Mock turn did not complete")


def check_console(pid):
    # Attach in a disposable process so the test runner keeps its own console.
    subprocess.run([sys.executable, "-c", """
import ctypes, sys
kernel = ctypes.windll.kernel32
kernel.FreeConsole()
assert kernel.AttachConsole(int(sys.argv[1])), "No console for helpers to inherit"
assert kernel.GetConsoleCP(), "Console is unavailable"
assert not kernel.GetConsoleWindow(), "Flash allocated a console window"
""", str(pid)], check=True, creationflags=subprocess.CREATE_NO_WINDOW)


def check(root, codex_desktop, bundle):
    exe = bundle / "bin/roder-flash.exe"
    version = tomllib.loads(Path("crates/roder-gpui/Cargo.toml").read_text(encoding="utf8"))["package"]["version"]
    assert subprocess.check_output([exe, "--version"], cwd=root).strip() == f"roder-flash {version}".encode()
    assert b"Usage: roder-flash" in subprocess.check_output([exe, "--help"], cwd=root)
    for theme in Path("themes").glob("*.css"):
        packaged = bundle / "Resources/themes" / theme.name
        assert theme.read_text(encoding="utf8") == packaged.read_text(encoding="utf8"), theme.name
    project = root / "Windows project"
    project.mkdir()
    config = root / "config"
    log = root / "client.log"
    args = [exe, project, "--config-dir", config]
    env = os.environ.copy()
    if codex_desktop:
        # Explorer doesn't inherit Codex Desktop's additions to PATH.
        env["PATH"] = str(Path(os.environ["SystemRoot"]) / "System32")
        env.pop("RODER_FLASH_BACKGROUND", None)
    else:
        args.extend(["--model", "roder/mock/mock"])
    with log.open("wb") as stderr:
        app = subprocess.Popen(args, env=env, cwd=root, stdout=subprocess.DEVNULL, stderr=stderr)
    try:
        for _ in range(120):
            if app.poll() is not None:
                raise RuntimeError(f"Flash exited early ({app.returncode})")
            window = workspace_window(app.pid)
            session = next(config.glob("desktop/*/tabs.json"), None)
            if codex_desktop and window and not session and not (config / "desktop/flash-setup.json").exists():
                # Escape selects "Skip for now" and exercises automatic backend
                # selection without explicitly requesting Codex.
                if not ctypes.windll.user32.PostMessageW(window, 0x0100, 27, 0x00010001):
                    raise ctypes.WinError()
                ctypes.windll.user32.PostMessageW(window, 0x0101, 27, 0xC0010001)
            if window and session and json.loads(session.read_bytes())["tabs"]:
                if codex_desktop:
                    tab = json.loads(session.read_bytes())["tabs"][0]
                    assert tab["backend"] == "codex" and tab["thread"], tab["backend"]
                    print("Flash opened a Codex thread without a CLI on PATH")
                else:
                    exercise_composer(window, session, config)
                if hasattr(ctypes.windll.kernel32, "AllocConsoleWithOptions"):
                    check_console(app.pid)
                    endpoint = next(config.glob("desktop/*/*/endpoint.json"))
                    check_console(json.loads(endpoint.read_bytes())["pid"])
                if not ctypes.windll.user32.PostMessageW(window, 0x0010, 0, 0):  # WM_CLOSE
                    raise RuntimeError("Cannot close Flash window")
                status = app.wait(timeout=15)
                output = log.read_text(encoding="utf8", errors="replace")
                assert status == 0 and "Timed out waiting for Flash controllers" not in output, output
                return
            time.sleep(0.5)
        raise TimeoutError("Expected a visible workspace and app-server endpoint")
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()
        if app.returncode:
            print(log.read_text(encoding="utf8", errors="replace"), file=sys.stderr)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            pid = json.loads(endpoint.read_bytes())["pid"]
            # The isolated daemon's Codex app-server also holds the project
            # directory open. Stop the whole test tree before removing it.
            subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], check=False)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive")
    parser.add_argument("--codex-desktop", action="store_true",
                        help="Open a thread with an already signed-in Codex Desktop installation without sending a prompt")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory() as tmp:
        with zipfile.ZipFile(options.archive) as archive:
            archive.extractall(tmp)
        check(Path(tmp), options.codex_desktop, Path(tmp) / "Roder-Flash")
