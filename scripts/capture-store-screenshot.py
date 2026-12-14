"""Capture the Windows app in a disposable demo project for its Store listing."""

import ctypes
from ctypes import wintypes
from pathlib import Path
import subprocess
import tempfile
import time
import zipfile

from PIL import Image, ImageGrab
from test_flash_windows import workspace_window


with tempfile.TemporaryDirectory() as directory:
    root = Path(directory)
    with zipfile.ZipFile("Roder-Flash-preview.zip") as archive:
        archive.extractall(root)
    project = root / "Dashboard"
    project.mkdir()
    (project / "README.md").write_text("# Dashboard\n", encoding="utf-8")
    subprocess.run(["git", "init", "-q", project], check=True)
    executable = root / "Roder-Flash/bin/roder-flash.exe"
    config = root / "demo-config"
    user32 = ctypes.windll.user32
    user32.SetProcessDPIAware()
    app = subprocess.Popen([executable, project, "--config-dir", config, "--model", "roder/mock/mock"])
    try:
        for _ in range(100):
            window = workspace_window(app.pid)
            if window and next(config.glob("desktop/*/tabs.json"), None):
                break
            if app.poll() is not None:
                raise RuntimeError(f"Flash exited with {app.returncode}")
            time.sleep(0.5)
        else:
            raise RuntimeError("Flash workspace did not open")
        user32.ShowWindow(window, 3)  # Maximize.
        user32.SetForegroundWindow(window)
        time.sleep(2)
        for char in "Add keyboard shortcuts to the project dashboard.":
            user32.PostMessageW(window, 0x0102, ord(char), 1)
        time.sleep(2)
        bounds = wintypes.RECT()
        if not user32.GetWindowRect(window, ctypes.byref(bounds)):
            raise ctypes.WinError()
        picture = ImageGrab.grab(bbox=(
            max(bounds.left, 0), max(bounds.top, 0),
            min(bounds.right, user32.GetSystemMetrics(0)),
            min(bounds.bottom, user32.GetSystemMetrics(1)),
        )).convert("RGB")
        print(f"Screenshot bounds: {picture.size}, extrema: {picture.getextrema()}")
        if not picture.getbbox():
            raise RuntimeError("The Windows screenshot is blank")
        factor = max(1366 / picture.width, 768 / picture.height)
        if factor > 1:
            picture = picture.resize(
                (round(factor * picture.width), round(factor * picture.height)), Image.Resampling.LANCZOS
            )
        picture.save("Roder-Flash-Windows.png")
    finally:
        subprocess.run(["taskkill", "/PID", str(app.pid), "/T", "/F"], check=False)
        app.wait(timeout=15)
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            import json

            pid = json.loads(endpoint.read_bytes())["pid"]
            subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], check=False)
