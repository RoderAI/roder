"""Queued prompts survive a crash, and wait for a go-ahead before they run."""

from __future__ import annotations

import signal
import sys
from collections.abc import Awaitable, Callable
from pathlib import Path

from tuiwright import TuiSession

# Accepts a prompt and then never answers, so later prompts have to queue.
BUSY_CLAUDE = f"""#!{sys.executable} -I
import json, sys

if "--version" in sys.argv or "-v" in sys.argv:
    print("2.1.356 (Claude Code)")
    sys.exit()

for line in sys.stdin:
    message = json.loads(line)
    if message["type"] == "control_request":
        print(json.dumps({{"type": "control_response", "response": {{
            "subtype": "success", "request_id": message["request_id"], "response": {{}}}}}}),
            flush=True)
"""


async def test_queue_moves_to_another_window_when_the_first_one_dies(
    tui_factory: Callable[[], TuiSession],
    launch: Callable[..., Awaitable[None]],
    tmp_path: Path,
) -> None:
    claude = tmp_path / "claude"
    claude.write_text(BUSY_CLAUDE)
    claude.chmod(0o755)
    env = {
        "RODER_PROVIDER": "claude-code",
        "RODER_MODEL": "roder/claude-code/claude-opus-5-6",
        "RODER_CLAUDE_CODE_CLI_PATH": str(claude),
    }
    first = tui_factory()
    await launch(first, **env)
    await first.type("start working")
    await first.press("enter")
    await first.wait_for_text("esc to interrupt")
    await first.type("remember the heron")
    await first.press("tab")
    await first.wait_for_text("Queued follow-up inputs")
    drafts = tmp_path / ".roder" / "tui-drafts-v1"
    await first.wait_for_predicate(
        lambda _: any("heron" in p.read_text() for p in drafts.glob("*.json")),
        description="queue saved",
    )
    [thread] = {p.parent.name for p in tmp_path.rglob("threads/*/events.jsonl")}

    second = tui_factory()
    await launch(second, "resume", thread, **env)
    await second.wait_for_text("open in another Roder", timeout=10)
    assert not second.screen.contains("remember the heron")

    await first.signal(signal.SIGKILL)
    await second.wait_for_text("remember the heron")
    await second.wait_for_text("paused: empty Enter resumes")
