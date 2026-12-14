"""Check a portable Flash archive on a Windows desktop with an isolated project."""
import ctypes
from ctypes import wintypes
import json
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


def check(root):
    exe = root / "Roder-Flash/bin/roder-flash.exe"
    version = tomllib.loads(Path("crates/roder-gpui/Cargo.toml").read_text(encoding="utf8"))["package"]["version"]
    assert subprocess.check_output([exe, "--version"], cwd=root).strip() == f"roder-flash {version}".encode()
    assert b"Usage: roder-flash" in subprocess.check_output([exe, "--help"], cwd=root)
    for theme in Path("themes").glob("*.css"):
        assert theme.read_bytes() == (root / "Roder-Flash/Resources/themes" / theme.name).read_bytes()
    project = root / "Windows project"
    project.mkdir()
    config = root / "config"
    app = subprocess.Popen([exe, project, "--config-dir", config, "--model", "roder/mock/mock"],
                           cwd=root, stdout=subprocess.DEVNULL, stderr=sys.stderr)
    try:
        for _ in range(120):
            if app.poll() is not None:
                raise RuntimeError(f"Flash exited early ({app.returncode})")
            window = workspace_window(app.pid)
            if window and list(config.rglob("endpoint.json")):
                time.sleep(2)
                if not ctypes.windll.user32.PostMessageW(window, 0x0010, 0, 0):  # WM_CLOSE
                    raise RuntimeError("Cannot close Flash window")
                assert app.wait(timeout=15) == 0
                return
            time.sleep(0.5)
        raise TimeoutError("Expected a visible workspace and app-server endpoint")
    finally:
        if app.poll() is None:
            app.kill()
            app.wait()
        for endpoint in config.rglob("endpoint.json"):
            pid = json.loads(endpoint.read_bytes())["pid"]
            subprocess.run(["taskkill", "/PID", str(pid), "/F"], check=False)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        with zipfile.ZipFile(sys.argv[1]) as archive:
            archive.extractall(tmp)
        check(Path(tmp))
