"""Exercise Flash's compact tool activity and inline disclosures on a macOS desktop."""
import argparse
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import signal
import tempfile
import uuid

from gpui_long_history import seed, start, tree
from gpui_resume import act, call, until


def transcript(root, cli):
    thread = seed(root, cli, 0, 0)
    def tool(name, arguments, output, status="completed"):
        return dict(type="toolExecution", status=status, toolCallId=str(uuid.uuid4()),
                    toolName=name, input=arguments, output=output)
    items = [
        dict(type="userMessage", text="Review the workspace configuration and update the timeout."),
        tool("shell", {"command": "cat src/config.rs"}, "pub const TIMEOUT: u32 = 30;"),
        tool("read_file", {"path": "src/settings.rs"}, "Settings::default()"),
        dict(type="agentMessage", text="The timeout is shared by both clients. I’ll update the default."),
        tool("edit", {"path": "src/config.rs", "old_string": "timeout = 30", "new_string": "timeout = 60"}, "Saved src/config.rs"),
        dict(type="agentMessage", text="The configuration is updated. I’ll check the focused test."),
        tool("shell", {"command": "cargo test settings"}, "settings_test failed: expected 60, found 30", "failed"),
        dict(type="agentMessage", text="I’ll check the test configuration."),
        tool("shell", {"command": "rg timeout tests"}, "tests/settings.rs"),
        tool("read_file", {"path": "tests/settings.rs"}, "", "inProgress"),
        dict(type="agentMessage", text="[Review the **changes**](https://example.com/changes) and the release checks."),
        tool("mcp__github__fetch_commit", {"ref": "main"}, "Sample commit"),
        tool("mcp__github__list_checks", {"ref": "main"}, "Sample checks"),
        tool("shell", {"command": "cargo test"}, "All tests passed."),
    ]
    turn = str(uuid.uuid4())
    now = datetime.now(timezone.utc)
    with (thread/"item_events.jsonl").open("a") as f:
        for i, item in enumerate(items):
            item.setdefault("status", "completed")
            item["id"] = str(uuid.uuid4())
            f.write(json.dumps(dict(seq=100+i, eventId=str(uuid.uuid4()), threadId=thread.name,
                                    turnId=turn, timestamp=(now+timedelta(microseconds=i)).isoformat(),
                                    event=dict(type="itemCompleted", item=item)))+"\n")
    return thread


def run(root, binary, cli, evidence):
    thread = transcript(root, cli)
    proc, win = start(binary, root, thread)
    def screenshot(name):
        if evidence:
            evidence.mkdir(parents=True, exist_ok=True)
            call("get_window_state", **win, include_accessibility_tree=False,
                 screenshot_out_file=str(evidence/name))
    try:
        collapsed = until(lambda: (t if "Read 2 files" in (t := tree(win)) else None), "collapsed read group")
        assert "pub const TIMEOUT" not in collapsed and "Inspect tool call" not in collapsed
        assert 'AXButton "Reading tests/settings.rs Running"' not in collapsed
        assert 'AXButton "Used GitHub integration · Ran 1 command"' in collapsed
        assert "Sample commit" not in collapsed
        act(win, "Used GitHub integration · Ran 1 command", "click")
        until(lambda: 'AXButton "Ran cargo test"' in tree(win), "integration and shell group opens")
        act(win, "GitHub · Fetch commit", "click")
        until(lambda: "Sample commit" in tree(win), "individual integration result")
        act(win, "GitHub · Fetch commit", "click")
        act(win, "Used GitHub integration · Ran 1 command", "click")
        act(win, "Running tools · 2 calls", "click")
        until(lambda: 'AXButton "Reading tests/settings.rs Running"' in tree(win), "running calls visible")
        act(win, "Running tools · 2 calls", "click")
        until(lambda: 'AXButton "Reading tests/settings.rs Running"' not in tree(win), "live group folded")
        screenshot("tools-collapsed.png")
        act(win, "Read 2 files", "click")
        act(win, "Read config.rs", "click")
        until(lambda: "$ cat src/config.rs" in tree(win) and "pub const TIMEOUT" in tree(win), "expanded shell output")
        assert 'AXButton "Copy output"' in tree(win)
        screenshot("tools-expanded.png")
        act(win, "Read config.rs", "click")
        act(win, "Read src/settings.rs", "click")
        until(lambda: 'AXButton "Show raw input"' in tree(win), "structured tool input")
        act(win, "Show raw input", "click")
        until(lambda: 'AXButton "Hide raw input"' in tree(win), "raw tool input")
        act(win, "Hide raw input", "click")
        act(win, "Read 2 files", "click")
        until(lambda: "pub const TIMEOUT" not in tree(win), "collapsed children")
        buttons = call("get_window_state", **win, tree_format="elements", include_screenshot=False)["elements"]
        edit = next(e["label"] for e in buttons if e.get("role") == "AXButton" and "Edited" in e.get("label",""))
        act(win, edit, "click")
        until(lambda: "+ timeout = 60" in tree(win) and "− timeout = 30" in tree(win), "native diff")
        failed = next(e["label"] for e in buttons if e.get("role") == "AXButton" and "Failed" in e.get("label",""))
        act(win, failed, "click")
        until(lambda: "expected 60, found 30" in tree(win), "failed command output")
        screenshot("tools-diff-failure.png")
        print("Passed compact group, inline shell, change preview and failed command.")
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        for endpoint in (root/"config").glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon stopped")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("cli", type=Path)
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="flash-tools-") as directory:
        run(Path(directory), args.binary.resolve(), args.cli.resolve(), args.evidence)
