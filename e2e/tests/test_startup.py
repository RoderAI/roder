"""Startup and initial-render assertions for Roder."""

from __future__ import annotations

import pytest

from tuiwright import TuiSession

pytestmark = pytest.mark.asyncio


# Roder takes a couple of seconds to render the first frame (provider init,
# config load, app-server handshake). Tests that wait for it use this.
_STARTUP_TIMEOUT = 12


async def _wait_ready(tui: TuiSession) -> None:
    # Wait for the composer placeholder — the last thing painted on
    # startup — then settle so the status line at the bottom is drawn too.
    await tui.wait_for_text("Ask Roder to work on this repo", timeout=_STARTUP_TIMEOUT)
    await tui.wait_for_stable(quiet_ms=150, timeout=3)


async def test_binary_launches(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await _wait_ready(tui)
    assert tui.alive


async def test_status_line_shows_ready(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await _wait_ready(tui)
    status = tui.screen.row(tui.screen.rows - 1)
    assert "ready" in status, f"expected 'ready' in status line, got: {status!r}"
    assert "mode:" not in status, "status line should not duplicate the composer mode"


async def test_top_status_shows_app_name(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await _wait_ready(tui)
    top = tui.screen.row(0)
    assert "roder" in top


async def test_welcome_message_visible(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await tui.wait_for_text("────✦────", timeout=_STARTUP_TIMEOUT)


async def test_composer_placeholder_visible(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await tui.wait_for_text("Ask Roder to work on this repo", timeout=_STARTUP_TIMEOUT)


async def test_enables_mouse_and_bracketed_paste(
    tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
) -> None:
    """Roder should enable SGR mouse + bracketed paste during startup."""
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await _wait_ready(tui)
    # The emulator's mode-tracking should observe Roder's CSI ? h sequences.
    # SGR 1006 (mouse) and 2004 (paste) are required for the TUI to work.
    await tui.wait_for_predicate(
        lambda _: (
            tui._emu.is_mouse_tracking()  # type: ignore[attr-defined]
            and tui._emu.is_bracketed_paste()  # type: ignore[attr-defined]
        ),
        timeout=3,
        description="mouse + paste modes enabled",
    )
