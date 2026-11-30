"""Top + bottom status-bar content assertions.

The top status row shows the app name, current model, reasoning level,
and a session id. The bottom row carries keybinding hints; policy mode
lives in the composer border so the footer does not duplicate it.
"""

from __future__ import annotations

import re

import pytest

from tuiwright import TuiSession

pytestmark = pytest.mark.asyncio

_STARTUP_TIMEOUT = 12


async def _ready(tui: TuiSession, roder_bin: str, roder_env: dict[str, str]) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await tui.wait_for_text("Ask Roder to work on this repo", timeout=_STARTUP_TIMEOUT)
    await tui.wait_for_stable(quiet_ms=120, timeout=3)


class TestTopStatus:
    async def test_app_name(self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]) -> None:
        await _ready(tui, roder_bin, roder_env)
        assert "roder" in tui.screen.row(0)

    async def test_provider_and_model(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        top = tui.screen.row(0)
        # Canonical model reference always shows as <backend>/<provider>/<model>.
        assert re.search(r"[\w-]+/[\w-]+/\S+", top), f"no backend/provider/model in: {top!r}"

    async def test_thread_id_present(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        top = tui.screen.row(0)
        # 8 hex chars after "thread ".
        assert re.search(r"thread [0-9a-f]{8}", top), f"no thread id in: {top!r}"

    async def test_idle_indicator(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        """The right-hand 'idle' marker shows when no turn is active."""
        await _ready(tui, roder_bin, roder_env)
        assert "idle" in tui.screen.row(0)


class TestBottomStatus:
    async def test_shows_ready(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        assert "ready" in tui.screen.row(tui.screen.rows - 1)

    async def test_omits_mode_default(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        assert "mode:" not in tui.screen.row(tui.screen.rows - 1)

    async def test_advertises_core_keybindings(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        """The composer bar advertises `? shortcuts`, which opens the core keybindings modal."""
        await _ready(tui, roder_bin, roder_env)
        info_row = tui.screen.row_containing("? shortcuts")
        assert info_row is not None, "missing '? shortcuts' hint on composer bar"
        assert "▌" in tui.screen.row(info_row)

        await tui.press("?")
        await tui.wait_for_text("shortcuts", timeout=3)
        await tui.wait_for_text("shift+enter", timeout=3)
        screen_text = "\n".join(tui.screen.row(i) for i in range(tui.screen.rows))
        for hint in ("enter", "shift+enter", "tab", "shift+tab", "ctrl+p"):
            assert hint in screen_text, f"missing core binding {hint!r} in shortcuts modal"
        await tui.press("escape")
        await tui.wait_for_predicate(
            lambda s: "show shortcuts" not in "\n".join(s.row(i) for i in range(s.rows)),
            timeout=3,
            description="shortcuts modal dismissed",
        )


class TestComposerFrame:
    async def test_default_frame_unlabeled(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        """In startup (bypass) mode the left-bar composer shows no mode label."""
        await _ready(tui, roder_bin, roder_env)
        placeholder = tui.screen.row_containing("Ask Roder to work on this repo")
        assert placeholder is not None
        assert "▌" in tui.screen.row(placeholder)
        info_row = tui.screen.row_containing("? shortcuts")
        assert info_row is not None
        info = tui.screen.row(info_row)
        assert "▌" in info
        for label in ("Approve", "Accept All", "Plan", "shell"):
            assert label not in info, f"unexpected startup label {label!r} in: {info!r}"
