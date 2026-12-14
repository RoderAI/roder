"""Exercise inactive-thread actions in an isolated Flash window on macOS."""
import argparse
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile

from gpui_color_labels import THREAD_MENU, snapshot
from gpui_image_drag import center
from gpui_long_history import start, tree
from gpui_resume import act, call, key, until


SOURCE = "Review the sidebar shortcuts"
RENAMED = "Keyboard shortcuts"
KEEP = "Polish the composer"
ARCHIVE = "Old session notes"
DELETE = "Disposable test thread"
MOVE = "Transfer the design notes"
DRAFT = "Keep this separate draft"
SWITCHER = "Search projects, threads, commands, SSH hosts or paste a folder path"


def seed(project, cli, title):
    config = project / "config"
    before = set(config.glob("threads/*/metadata.json"))
    subprocess.run([cli, "--config-dir", config, "exec", "--skip-git-repo-check",
                    "--model", "roder/mock/mock", title], cwd=project, check=True,
                   stdout=subprocess.DEVNULL)
    [created] = set(config.glob("threads/*/metadata.json")) - before
    return created


@contextmanager
def client(binary, project, evidence):
    proc, win = start(binary, project)
    try:
        until(lambda: "AXWindow" in tree(win), "Flash accessibility tree")
        call("set_window_frame", **win, x=16, y=50, width=980, height=740)
        until(lambda: 'AXTextField "Message"' in tree(win), "composer")
        if 'AXGroup "Project threads"' not in tree(win):
            key(win, "super+b")
        until(lambda: f'AXButton "{KEEP}"' in tree(win), "mock thread history")
        yield win
    except Exception:
        if evidence and proc.poll() is None:
            snapshot(win, evidence, "failure")
            (evidence / "failure.txt").write_text(tree(win))
        raise
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        call("end_session", session=win["session"])


def menu(win, project, title, *, via_button=False):
    # Right-click the inactive sidebar row, avoiding the welcome page's
    # duplicate Resume button and the bookmark control at the trailing edge.
    state = call("get_window_state", **win, tree_format="elements", max_elements=700,
                 screenshot_out_file=str(project / "target.png"))
    frame = next(e["frame"] for e in state["elements"]
                 if e.get("role") == "AXButton" and e.get("label") == title)
    x, y = center(frame)
    bounds = state["window_bounds"]
    scale = state["screenshot_width"] / bounds["width"]
    if via_button:
        rows = state["elements"]
        index = next(i for i, e in enumerate(rows) if e.get("frame") == frame)
        button = rows[index + 1]
        assert button["label"] == "More thread actions", button
        step = {"click": {"element_token": button["element_token"]}}
    else:
        # Use the AX window origin for the AX row, even across displays.
        origin = next(e["frame"] for e in state["elements"] if e.get("role") == "AXWindow")
        click = dict(x=(x - origin["x"]) * scale, y=(y - origin["y"]) * scale)
        step = {"right_click": click}
    result = call("run_steps", **win, steps=[step], observe={})
    assert result["steps"][0]["ok"], result

    def actions():
        view = tree(win)
        return view.split(THREAD_MENU, 1)[1] if THREAD_MENU in view else None

    return until(actions, f"thread actions for {title}")


def active(session):
    saved = json.loads(session.read_text())
    return saved["tabs"][saved["active"]]


def menu_item(win, name):
    # A destination and its project tab have the same label. Only act on
    # the item in the open menu using a token from the current snapshot.
    def item():
        state = call("get_window_state", **win, include_screenshot=False, max_elements=700)
        menu = state["tree_markdown"].partition(THREAD_MENU)[2]
        found = re.search(r'\[(\d+)\] AXMenuItem "' + re.escape(name) + r'"', menu)
        return f"{state['snapshot_id']}:{found[1]}" if found else None

    token = until(item, f"menu item {name}")
    result = call("run_steps", **win, steps=[{"click": {"element_token": token}}], observe={})
    assert result["steps"][0]["ok"], result


def pin_and_rename(win, project, source, evidence):
    actions = menu(win, project, SOURCE)
    for action in ("Rename", "Pin", "Fork", "Copy", "Archive", "Delete", "Blue label"):
        assert f'"{action}"' in actions, actions
    snapshot(win, evidence, "thread-actions")
    # Check the submenu without changing the user's clipboard.
    menu_item(win, "Copy")
    until(lambda: '"Copy thread ID"' in tree(win), "copy submenu")
    view = tree(win)
    assert '"Copy title"' in view and '"Copy resume command"' in view, view
    snapshot(win, evidence, "copy-options")
    act(win, "Back", "click")
    menu_item(win, "Open in")
    until(lambda: '"Finder"' in tree(win), "open-in submenu")
    view = tree(win).partition(THREAD_MENU)[2]
    assert '"Roder Flash"' in view and '"Terminal"' in view, view
    act(win, "Back", "click")
    menu_item(win, "Pin")
    until(lambda: THREAD_MENU not in tree(win), "pin menu dismissal")
    assert '"Unpin"' in menu(win, project, SOURCE)
    menu_item(win, "Rename")
    until(lambda: 'AXTextField "Thread name"' in tree(win), "rename field")
    act(win, "Thread name", "click")
    key(win, "super+a")
    act(win, "Thread name", "type_text", text=RENAMED, delay_ms=10)
    snapshot(win, evidence, "rename")
    act(win, "Save", "click")
    until(lambda: f'AXButton "{RENAMED}"' in tree(win), "updated pinned title")
    assert json.loads(source.read_text())["title"] == RENAMED
    assert f'AXButton "{SOURCE}"' not in tree(win)


def archive_and_delete(win, project, archived, deleted, evidence):
    menu(win, project, ARCHIVE)
    menu_item(win, "Archive")
    moved = project / "config" / "archived_threads" / archived.parent.name / "metadata.json"
    until(lambda: moved.exists() and f'AXButton "{ARCHIVE}"' not in tree(win),
          "archive moved the inactive thread out of the sidebar")
    assert not archived.exists()

    for decision in ("Cancel", "Delete"):
        menu(win, project, DELETE)
        menu_item(win, "Delete")
        until(lambda: 'AXStaticText "Delete thread?"' in tree(win), "delete confirmation")
        assert deleted.exists()
        if decision == "Cancel":
            snapshot(win, evidence, "delete-confirmation")
        act(win, decision, "click")
        until(lambda: 'AXStaticText "Delete thread?"' not in tree(win), "confirmation dismissal")
        if decision == "Cancel":
            assert deleted.exists() and f'AXButton "{DELETE}"' in tree(win)
    until(lambda: not deleted.exists() and f'AXButton "{DELETE}"' not in tree(win),
          "confirmed deletion of the chosen inactive thread")
    assert moved.exists()


def remove_restore_and_move(win, project, session, metadata, evidence):
    menu(win, project, MOVE)
    menu_item(win, f"Remove from {project.name}")
    until(lambda: f'AXButton "{MOVE}"' not in tree(win), "removed from local history")
    assert json.loads(metadata.read_text())["workspace"] == str(project)
    key(win, "super+k")
    act(win, SWITCHER, "type_text", text=MOVE)
    act(win, f"Restore thread · {MOVE}", "click")
    until(lambda: f'AXButton "{MOVE}"' in tree(win), "restored local history")

    other = project.parent / "composal"
    other.mkdir()
    key(win, "super+k")
    act(win, SWITCHER, "type_text", text=str(other))
    act(win, f"Open {other}", "click")
    until(lambda: f'AXStaticText "{other}"' in tree(win), "destination project")
    key(win, "super+1")
    until(lambda: f'AXButton "{MOVE}"' in tree(win), "source project")
    before = active(session)["thread"]
    assert before != metadata.parent.name
    menu(win, project, MOVE)
    menu_item(win, "Move to project")
    until(lambda: '"Choose folder…"' in tree(win), "move submenu")
    snapshot(win, evidence, "move")
    menu_item(win, other.name)
    until(lambda: json.loads(metadata.read_text())["workspace"] == str(other)
          and f'AXButton "{MOVE}"' not in tree(win), "moved inactive thread")
    assert active(session)["thread"] == before
    key(win, "super+2")
    act(win, f"Resume {MOVE}", "click")
    until(lambda: active(session)["thread"] == metadata.parent.name
          and f'AXStaticText "{MOVE}"' in tree(win), "resumed same thread in destination")
    snapshot(win, evidence, "moved")


def move_open_thread(win, project, session, metadata, evidence):
    if 'AXGroup "Project threads"' not in tree(win):
        key(win, "super+b")
    until(lambda: f'AXButton "{MOVE}"' in tree(win), "moved sidebar thread")
    menu(win, project, MOVE, via_button=True)
    menu_item(win, "Rename")
    until(lambda: 'AXTextField "Thread name"' in tree(win), "rename open thread")
    title = "Design notes for handoff"
    act(win, "Thread name", "click")
    key(win, "super+a")
    act(win, "Thread name", "type_text", text=title)
    act(win, "Save", "click")
    until(lambda: f'AXButton "{title}"' in tree(win), "live thread title")
    menu(win, project, title)
    menu_item(win, "Pin")
    until(lambda: THREAD_MENU not in tree(win), "pinned open thread")
    menu(win, project, title)
    act(win, "Orange label", "click")
    until(lambda: THREAD_MENU not in tree(win), "colored open thread")
    draft = "Bring this draft along"
    act(win, "Message", "type_text", text=draft)
    until(lambda: active(session).get("draft") == draft, "draft before move")
    menu(win, project, title)
    menu_item(win, "Move to project")
    menu_item(win, project.name)
    until(lambda: json.loads(metadata.read_text())["workspace"] == str(project)
          and f'AXButton "{title}"' not in tree(win), "moved open thread")
    key(win, "super+1")
    until(lambda: f'AXButton "{title}"' in tree(win), "destination sidebar thread")
    row = next(line for line in tree(win).splitlines() if f'AXButton "{title}"' in line)
    assert "Orange label" in row, row
    assert '"Unpin"' in menu(win, project, title)
    menu_item(win, "Open in")
    menu_item(win, "Roder Flash")
    until(lambda: active(session)["thread"] == metadata.parent.name
          and active(session).get("draft") == draft, "draft restored after move")
    assert any(tab.get("draft") == DRAFT for tab in json.loads(session.read_text())["tabs"])
    snapshot(win, evidence, "moved-with-draft")


def run(binary, cli, project, evidence):
    config = project / "config"
    os.environ["RODER_DATA_DIR"] = str(config)
    os.environ["RODER_FLASH_BACKGROUND"] = "1"
    source, keep, archived, deleted, moving = (
        seed(project, cli, title) for title in (SOURCE, KEEP, ARCHIVE, DELETE, MOVE)
    )
    try:
        with client(binary, project, evidence) as win:
            act(win, "Message", "type_text", text=DRAFT)
            session = until(lambda: next(config.glob("desktop/*/tabs.json"), None), "saved tab")
            until(lambda: active(session).get("draft") == DRAFT, "saved composer draft")
            initial = active(session)["thread"]
            pin_and_rename(win, project, source, evidence)
            archive_and_delete(win, project, archived, deleted, evidence)
            assert active(session)["thread"] == initial and active(session)["draft"] == DRAFT
            assert keep.exists() and source.exists()
        with client(binary, project, evidence) as win:
            view = tree(win)
            for name in (SOURCE, ARCHIVE, DELETE):
                assert f'AXButton "{name}"' not in view, view
            assert active(session)["thread"] == initial and active(session)["draft"] == DRAFT
            assert '"Unpin"' in menu(win, project, RENAMED)
            menu_item(win, "Unpin")
            until(lambda: THREAD_MENU not in tree(win), "unpin menu dismissal")
            assert '"Pin"' in menu(win, project, RENAMED)
            menu_item(win, "Fork")
            until(lambda: active(session)["thread"] != initial, "fork became active")
            child = active(session)["thread"]
            assert child != source.parent.name
            metadata = json.loads((config / "threads" / child / "metadata.json").read_text())
            assert metadata["workspace"] == str(project), metadata
            assert metadata["parent_thread_id"] == source.parent.name, metadata
            until(lambda: 'AXStaticText "hello from roder"' in tree(win), "forked transcript")
            assert f'AXStaticText "{SOURCE}"' in tree(win)
            snapshot(win, evidence, "fork")
            print("Passed pin, rename, restart, copy and open-in menus, archive, "
                  "cancel and confirm delete, draft isolation, and fork.")
            remove_restore_and_move(win, project, session, moving, evidence)
            print("Passed remove, restore, move and resume in the destination project.")
            move_open_thread(win, project, session, moving, evidence)
            print("Passed open-thread rename, moving a pin, color and draft, and Open in Flash.")
    finally:
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    if args.evidence:
        args.evidence.mkdir(parents=True, exist_ok=True)
    cli = args.cli or args.binary.with_name("roder")
    with tempfile.TemporaryDirectory(prefix="flash-thread-actions-") as tmp:
        project = Path(tmp).resolve() / "roder"
        project.mkdir()
        run(args.binary.resolve(), cli.resolve(), project, args.evidence)
