"""Timeline focus: pressing tab moves focus from composer into the
transcript timeline. The bottom-bar key hints change accordingly, and
escape returns to the composer.
"""

from __future__ import annotations

import pytest

from tuiwright import TuiSession

pytestmark = pytest.mark.asyncio

_STARTUP_TIMEOUT = 12


async def _ready(tui: TuiSession, roder_bin: str, roder_env: dict[str, str]) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await tui.wait_for_text("Ask Roder to work on this repo", timeout=_STARTUP_TIMEOUT)


async def test_tab_focuses_timeline(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await _ready(tui, roder_bin, roder_env)
    await tui.press("tab")
    # The composer info bar above the bottom status row switches to timeline hints.
    await tui.wait_for_text("j/k navigate", timeout=3)
    hint_row_idx = tui.screen.row_containing("j/k navigate")
    assert hint_row_idx is not None
    assert hint_row_idx < tui.screen.rows - 1
    hint_row = tui.screen.row(hint_row_idx)
    for hint in ("j/k navigate", "enter expand", "? shortcuts"):
        assert hint in hint_row, f"missing timeline hint {hint!r} in: {hint_row!r}"


async def test_esc_returns_to_composer_from_timeline(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await _ready(tui, roder_bin, roder_env)
    await tui.press("tab")
    await tui.wait_for_text("j/k navigate", timeout=3)
    await tui.press("escape")
    # Timeline navigation hint clears and idle composer bar returns.
    await tui.wait_for_predicate(
        lambda s: s.row_containing("j/k navigate") is None
        and s.row_containing("? shortcuts") is not None,
        timeout=3,
        description="composer focus restored without timeline hints",
    )


async def test_typing_re_focuses_composer(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    """After tabbing to timeline, escape then type lands in the composer."""
    await _ready(tui, roder_bin, roder_env)
    await tui.press("tab")
    await tui.wait_for_text("j/k navigate", timeout=3)
    await tui.press("escape")
    await tui.wait_for_predicate(
        lambda s: s.row_containing("j/k navigate") is None,
        timeout=3,
        description="timeline hint cleared",
    )
    await tui.type("hello")
    await tui.wait_for_text("hello", timeout=3)
