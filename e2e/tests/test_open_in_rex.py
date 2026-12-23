"""Links open through `rex open` in a Rex terminal, so they reach the user's computer."""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from pathlib import Path

from tuiwright import TuiSession


async def test_a_page_opens_on_the_rex_client_and_a_failure_is_shown(
    tui: TuiSession, launch: Callable[..., Awaitable[None]], tmp_path: Path
) -> None:
    log = tmp_path / "rex.log"
    rex = tmp_path / "rex"
    rex.write_text(
        f"#!/bin/sh\necho \"$@\" >> '{log}'\necho 'Error: no app is connected' >&2\nexit 3\n"
    )
    rex.chmod(0o755)
    await launch(tui, REX_BLOCK="block:test", REX_BIN_DIR=str(tmp_path))
    await tui.press("ctrl+p")
    await tui.click_text("Web search provider", region="Menu (")
    await tui.click_text("Tavily", region="Web search provider (")
    await tui.wait_for_text("Get an API key", region="Tavily API key")
    await tui.press("ctrl+o")
    await tui.wait_for_predicate(lambda _: log.exists(), description="rex was called")
    assert log.read_text() == "open https://app.tavily.com/home\n"
    await tui.press("escape")
    await tui.press("escape")
    await tui.press("escape")
    await tui.wait_for_text("no app is connected")
