"""Run with python3 e2e/gpui_terminal.py PATH_TO_RODER_FLASH on macOS."""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile

from gpui_resume import act, call, key, until, wait_label


def run(binary, root):
    config = root / "config"
    env = dict(os.environ, RODER_DATA_DIR=str(config), SHELL="/bin/sh",
               PATH=str(root) + os.pathsep + os.environ["PATH"])
    for name, command in [
        ("codex", '[ "$*" = "login status" ]'),
        ("termprobe", 'test -t 0 && echo "$PPID $(stty size)" >> proof'),
    ]:
        (root / name).write_text("#!/bin/sh\n" + command + "\n")
        (root / name).chmod(0o700)
    proc = subprocess.Popen([binary, "--config-dir", str(config), "--model", "roder/mock/mock"],
                            cwd=root, env=env)
    try:
        win = until(lambda: call("list_windows", pid=proc.pid)["windows"], "window")[0]
        window = {"pid": proc.pid, "window_id": win["window_id"]}

        def probe(number):
            for letter in "termprobe":
                key(window, letter)
            key(window, "ctrl+m" if number == 1 else "Return")
            path = root / "proof"
            until(lambda: path.exists() and len(path.read_text().splitlines()) >= number,
                  "terminal command output in the project")
            return list(map(int, path.read_text().splitlines()[number - 1].split()))

        wait_label(window, 'AXTextField "Message"')
        key(window, "ctrl+m")
        wait_label(window, 'AXTextField "Search models"')
        key(window, "z")
        wait_label(window, 'AXTextField "Search models" = "z"')
        key(window, "ctrl+m")
        wait_label(window, 'AXTextField "Message"')
        key(window, "super+r")
        wait_label(window, 'AXTextField "Thread name"')
        act(window, "Thread name", "type_text", text="Build notes")
        key(window, "Return")
        wait_label(window, 'AXTextField "Message"')
        act(window, "New terminal", "click")
        wait_label(window, "Pane · Build notes")
        first = probe(1)
        key(window, "super+r")
        wait_label(window, 'AXTextField "Terminal name"')
        act(window, "Terminal name", "type_text", text="Build shell")
        key(window, "Return")
        key(window, "super+f")
        for letter in "termprobe":
            key(window, letter)
        key(window, "Return")
        key(window, "Escape")
        key(window, "super+d")
        wait_label(window, 'AXButton "Close Pane"')
        wait_label(window, "Pane · Build shell")
        second = probe(2)
        assert first[0] != second[0] and first[2] > second[2], (first, second)
        key(window, "super+w")
        third = probe(3)
        assert first == third, (first, third)
        key(window, "super+w")
        wait_label(window, 'AXTextField "Message"')
        key(window, "super+r")
        wait_label(window, 'AXTextField "Thread name" = "Build notes"')
        key(window, "Escape")
        print("Passed: rename chat and shell, shell input, cwd, split, resize, focus, close, chat restore.")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=15)
        for path in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(path.read_text())["pid"], signal.SIGINT)
            until(lambda: not path.exists(), "daemon shutdown")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="flash-terminal-") as tmp:
        run(Path(sys.argv[1]).resolve(), Path(tmp))
