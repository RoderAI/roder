"""What the `claude` CLI prints to stderr must not land on top of the TUI."""

from __future__ import annotations

import sys
from collections.abc import Awaitable, Callable
from pathlib import Path

from tuiwright import TuiSession

MODEL = "claude-opus-5-6"
WARNING = '[claude-code:unrecognized_model] {"model":"x","query_source":"sdk"}'

# Speaks just enough of the CLI's stream-json protocol for one turn at a time.
FAKE_CLAUDE = f"""#!{sys.executable} -I
import json, sys

if "--version" in sys.argv or "-v" in sys.argv:
    print("2.1.356 (Claude Code)")
    sys.exit()

def send(message):
    print(json.dumps(message), flush=True)

for line in sys.stdin:
    message = json.loads(line)
    if message["type"] == "control_request":
        send({{"type": "control_response", "response": {{
            "subtype": "success", "request_id": message["request_id"], "response": {{}}}}}})
    elif message["type"] == "user":
        print({WARNING!r}, file=sys.stderr, flush=True)
        if "fail" in json.dumps(message["message"]).split("PROMPT")[-1]:
            print("the disk is full", file=sys.stderr, flush=True)
            sys.exit(3)
        send({{"type": "assistant", "session_id": "s", "parent_tool_use_id": None, "message": {{
            "id": "m", "role": "assistant", "model": {MODEL!r},
            "content": [{{"type": "text", "text": "fake reply"}}]}}}})
        send({{"type": "result", "subtype": "success", "is_error": False, "duration_ms": 1,
            "duration_api_ms": 1, "num_turns": 1, "session_id": "s", "result": "fake reply"}})
"""


async def _launch(
    tui: TuiSession, launch: Callable[..., Awaitable[None]], tmp_path: Path
) -> None:
    claude = tmp_path / "claude"
    claude.write_text(FAKE_CLAUDE)
    claude.chmod(0o755)
    await launch(
        tui,
        RODER_PROVIDER="claude-code",
        RODER_MODEL=f"roder/claude-code/{MODEL}",
        RODER_CLAUDE_CODE_CLI_PATH=str(claude),
    )


async def test_a_warning_stays_off_the_screen(
    tui: TuiSession, launch: Callable[..., Awaitable[None]], tmp_path: Path
) -> None:
    await _launch(tui, launch, tmp_path)
    await tui.type("PROMPT hello")
    await tui.press("enter")
    await tui.wait_for_text("fake reply")
    await tui.wait_for_text("Turn completed")
    assert "unrecognized_model" not in tui.screen.text


async def test_a_crash_says_why(
    tui: TuiSession, launch: Callable[..., Awaitable[None]], tmp_path: Path
) -> None:
    await _launch(tui, launch, tmp_path)
    await tui.type("PROMPT fail")
    await tui.press("enter")
    await tui.wait_for_text("Error output:")
    await tui.wait_for_text("the disk is full")
    # Not the SDK's placeholder for output it could not see.
    assert "Check stderr" not in tui.screen.text
