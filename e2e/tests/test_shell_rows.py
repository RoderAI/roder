"""Shell rows name the command, however long it is."""

from __future__ import annotations

import json
import sys
from collections.abc import Awaitable, Callable
from pathlib import Path

from tuiwright import TuiSession

SCRIPT = "cat > notes.md <<'EOF'\n" + "words " * 400 + "\nEOF\n"

# Runs SCRIPT through Roder's shell tool, then finishes the turn.
FAKE_CLAUDE = f"""#!{sys.executable} -I
import json, sys

if "--version" in sys.argv or "-v" in sys.argv:
    print("2.1.356 (Claude Code)")
    sys.exit()

def send(message):
    print(json.dumps(message), flush=True)

def rpc(number, method, params):
    send({{"type": "control_request", "request_id": f"r{{number}}", "request": {{
        "subtype": "mcp_message", "server_name": "roder", "message": {{
            "jsonrpc": "2.0", "id": number, "method": method, "params": params}}}}}})

for line in sys.stdin:
    message = json.loads(line)
    if message["type"] == "control_request":
        send({{"type": "control_response", "response": {{
            "subtype": "success", "request_id": message["request_id"], "response": {{}}}}}})
    elif message["type"] == "user":
        rpc(1, "tools/call", {{"name": "Bash", "arguments": {{"command": {json.dumps(SCRIPT)}}}}})
    elif message["type"] == "control_response":
        send({{"type": "result", "subtype": "success", "is_error": False, "duration_ms": 1,
            "duration_api_ms": 1, "num_turns": 1, "session_id": "s", "result": "written"}})
"""


async def test_a_long_script_is_named(
    tui: TuiSession,
    launch: Callable[..., Awaitable[None]],
    project: Path,
    tmp_path: Path,
) -> None:
    claude = tmp_path / "claude"
    claude.write_text(FAKE_CLAUDE)
    claude.chmod(0o755)
    await launch(
        tui,
        RODER_PROVIDER="claude-code",
        RODER_MODEL="roder/claude-code/claude-opus-5-6",
        RODER_CLAUDE_CODE_CLI_PATH=str(claude),
    )
    await tui.type("write the notes")
    await tui.press("enter")
    await tui.wait_for_text("Write  notes.md")
    await tui.wait_for_text("Turn completed")
    assert (project / "notes.md").exists()
