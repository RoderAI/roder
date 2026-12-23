"""Provider/model menu interactions (ctrl+p toggle).

Roder's ctrl+p opens a "Menu" with Providers / Models options; this
file used to test an old "Settings" modal that has since been
replaced. The file name is kept for git history.
"""

from __future__ import annotations

import re

import pytest

from tuiwright import TuiSession

pytestmark = pytest.mark.asyncio

_STARTUP_TIMEOUT = 12


def _selected(label: str) -> re.Pattern[str]:
    return re.compile(rf"^› . {re.escape(label)}", re.MULTILINE)


async def _ready(tui: TuiSession, roder_bin: str, roder_env: dict[str, str]) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await tui.wait_for_text("Ask Roder to work on this repo", timeout=_STARTUP_TIMEOUT)


async def test_ctrl_p_opens_menu(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await _ready(tui, roder_bin, roder_env)
    await tui.press("ctrl+p")
    await tui.wait_for_text("Menu", timeout=3)
    await tui.wait_for_text("Models", region="Menu", timeout=3)
    # The menu header advertises the controls.
    assert "Enter select" in tui.screen.text
    assert "Esc close" in tui.screen.text


async def test_menu_lists_known_options(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await _ready(tui, roder_bin, roder_env)
    await tui.press("ctrl+p")
    for expected in ("Models", "Providers", "Settings", "Themes"):
        await tui.wait_for_text(expected, region="Menu", timeout=3)


async def test_escape_closes_menu(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await _ready(tui, roder_bin, roder_env)
    await tui.press("ctrl+p")
    await tui.wait_for_text("Models", region="Menu", timeout=3)
    await tui.press("escape")
    await tui.wait_for_text_gone("Menu (Enter select", timeout=3)


async def test_arrow_keys_navigate_menu(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    """The ``›`` marker sits next to the currently selected row."""
    await _ready(tui, roder_bin, roder_env)
    await tui.press("ctrl+p")
    await tui.wait_for_text(_selected("Models"), region="Menu", timeout=3)
    await tui.press("down")
    await tui.wait_for_text(_selected("Agent backend"), region="Menu", timeout=3)
    assert not tui.region(title="Menu").contains(_selected("Models"))
