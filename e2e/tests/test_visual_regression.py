"""Cell-grid snapshot regression for stable Roder layouts.

These tests are intentionally narrow — they capture only the startup
screen and the settings modal at fixed dimensions. They will need a
``--snapshot-update`` run whenever the UI changes intentionally.
"""

from __future__ import annotations

from pathlib import Path

import pytest
from syrupy.assertion import SnapshotAssertion

from tuiwright import TuiSession

pytestmark = pytest.mark.asyncio

_STARTUP_TIMEOUT = 12


async def _ready(
    tui: TuiSession,
    roder_bin: str,
    roder_env: dict[str, str],
    project: Path,
    *,
    cols: int,
    rows: int,
) -> None:
    # The top row shows the folder, so it must not depend on the machine.
    await tui.start([roder_bin], env=roder_env, cwd=project, cols=cols, rows=rows)
    await tui.wait_for_text("Ask Roder to work on this repo", timeout=_STARTUP_TIMEOUT)
    # The welcome mark grows for five frames, then its accent colour fades.
    await tui.wait_for_text("╱ │ ╲", timeout=3)
    await tui.wait_for_stable(quiet_ms=400, timeout=5)


async def test_startup_snapshot(
    tui: TuiSession,
    roder_bin: str,
    roder_env: dict[str, str],
    project: Path,
    screen_snapshot: SnapshotAssertion,
) -> None:
    await _ready(tui, roder_bin, roder_env, project, cols=120, rows=30)
    assert tui.screen == screen_snapshot


async def test_menu_modal_snapshot(
    tui: TuiSession,
    roder_bin: str,
    roder_env: dict[str, str],
    project: Path,
    screen_snapshot: SnapshotAssertion,
) -> None:
    await _ready(tui, roder_bin, roder_env, project, cols=120, rows=30)
    await tui.press("ctrl+p")
    await tui.wait_for_text("Menu", timeout=3)
    await tui.wait_for_stable(quiet_ms=200, timeout=3)
    assert tui.screen == screen_snapshot
