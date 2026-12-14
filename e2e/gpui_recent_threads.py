"""Exercise the Flash new-thread view on macOS with cua-driver and isolated mock history."""
import argparse
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import time

from gpui_long_history import start, tree
from gpui_resume import act, call, key, until


def run(binary, cli, root, evidence):
    project, other = root / "roder", root / "composal"
    project.mkdir()
    other.mkdir()
    subprocess.run(["git", "init", "--quiet", "--initial-branch=main"], cwd=project, check=True)
    config = project / "config"
    os.environ["RODER_DATA_DIR"] = str(config)
    os.environ["RODER_FLASH_BACKGROUND"] = "1"
    titles = ["Improve Markdown tables", "Review project tab shortcuts", "Resume queued messages"]
    foreign = "Draft the launch announcement"

    def seed(folder, prompt):
        subprocess.run([cli, "--config-dir", config, "exec", "--skip-git-repo-check",
                        "--model", "roder/mock/mock", prompt], cwd=folder, check=True,
                       stdout=subprocess.DEVNULL)

    seed(project, titles[2])
    seed(project, titles[1])
    # thread/list timestamps have second precision. Give the newest thread a distinct time.
    time.sleep(1)
    seed(project, titles[0])
    seed(other, foreign)

    def welcome(folder, expected):
        def ready():
            view = tree(win)
            if f'AXStaticText "{folder.name}"' in view and f'AXButton "Resume {expected[0]}"' in view:
                return view

        view = until(ready, f"recent threads for {folder.name}")
        assert 'AXGroup "Project threads"' not in view, view
        assert 'AXStaticText "Recent threads"' in view and 'AXButton "Browse threads"' in view, view
        assert f'AXStaticText "{folder}"' in view, view
        assert ('AXStaticText "main"' in view) == (folder == project), view
        # An exact match also excludes duplicate rows, blank drafts and the other project.
        rows = re.findall(r'AXButton "Resume ([^"]*)"', view)
        assert rows[0] == expected[0] and sorted(rows) == sorted(expected), rows

    def resume():
        act(win, f"Resume {titles[0]}", "click")
        until(lambda: 'AXStaticText "hello from roder"' in tree(win), "resumed transcript")
        view = tree(win)
        assert f'AXStaticText "{titles[0]}"' in view and 'AXStaticText "Recent threads"' not in view
        state = json.loads(next(config.glob("desktop/*/tabs.json")).read_text())
        ids = [tab["thread"] for tab in state["tabs"]]
        assert len(ids) == len(set(ids)), ids
        return ids[state["active"]]

    proc, win = start(binary, project)
    try:
        call("set_window_frame", **win, x=16, y=50, width=980, height=740)
        welcome(project, titles)
        if evidence:
            evidence.mkdir(parents=True, exist_ok=True)
            call("get_window_state", **win, screenshot_out_file=str(evidence / "recent.png"))
        act(win, "Browse threads", "click")
        until(lambda: "Close commands" in tree(win), "full history picker")
        key(win, "Escape")
        welcome(project, titles)
        saved = resume()
        key(win, "super+t")
        welcome(project, titles)
        if evidence:
            call("set_window_frame", **win, x=16, y=50, width=610, height=630)
            welcome(project, titles)
            call("get_window_state", **win, screenshot_out_file=str(evidence / "recent-narrow.png"))
        reopened = resume()
        assert reopened == saved, "reopening an attached thread changed its identity"
        key(win, "super+k")
        act(win, "Search projects, threads, commands, SSH hosts or paste a folder path",
            "type_text", text=str(other))
        until(lambda: f'AXButton "Open {other}"' in tree(win), "second folder in switcher")
        key(win, "Return")
        welcome(other, [foreign])
        key(win, "super+1")
        until(lambda: 'AXStaticText "hello from roder"' in tree(win), "original project")
        key(win, "super+t")
        welcome(project, titles)
        print("Passed project-scoped recent threads, saved resume and attached thread reuse.")
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        call("end_session", session=win["session"])
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    cli = args.cli or args.binary.with_name("roder")
    with tempfile.TemporaryDirectory(prefix="flash-recent-") as tmp:
        run(args.binary.resolve(), cli.resolve(), Path(tmp).resolve(), args.evidence)
