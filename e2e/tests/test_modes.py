"""Policy mode + shell mode tests.

The CLI starts in ``bypass`` policy mode (unlabeled ``▌`` composer bar).
``shift+tab`` cycles through ``default`` (``Approve``) → ``accept_all``
(``Accept All``) → ``plan`` (``Plan``) → ``bypass``.
Pressing ``!`` in an empty composer enters shell input mode, labeling the
``▌`` composer info bar with ``shell``.
"""

from __future__ import annotations

import pytest

from tuiwright import TuiSession

pytestmark = pytest.mark.asyncio

_STARTUP_TIMEOUT = 12


async def _ready(tui: TuiSession, roder_bin: str, roder_env: dict[str, str]) -> None:
    await tui.start([roder_bin], env=roder_env, cols=140, rows=44)
    await tui.wait_for_text("Ask Roder to work on this repo", timeout=_STARTUP_TIMEOUT)


class TestPolicyMode:
    async def test_shift_tab_switches_from_bypass_to_default(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        await tui.press("shift+tab")
        # The transcript prints a banner and the composer info bar picks
        # up the mode label.
        await tui.wait_for_text("policy mode set to default", timeout=3)
        await tui.wait_for_text("Approve", timeout=2)

    async def test_prompt_border_reflects_mode_without_footer_duplicate(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        await tui.press("shift+tab")
        await tui.wait_for_text("policy mode set to default", timeout=3)
        await tui.press("shift+tab")
        await tui.wait_for_text("policy mode set to accept_all", timeout=3)
        await tui.wait_for_text("Accept All", timeout=2)
        await tui.wait_for_stable(quiet_ms=120)
        info_row = tui.screen.row_containing("Accept All")
        assert info_row is not None
        assert "▌" in tui.screen.row(info_row)
        assert "mode:" not in tui.screen.row(tui.screen.rows - 1)

    async def test_mode_cycles_back_to_bypass(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        """Four shift+tab presses cycle default -> accept_all -> plan -> bypass."""
        await _ready(tui, roder_bin, roder_env)
        for _ in range(4):
            await tui.press("shift+tab")
            await tui.wait_for_stable(quiet_ms=120, timeout=2)
        await tui.wait_for_text("policy mode set to bypass", timeout=2)
        assert "mode:" not in tui.screen.row(tui.screen.rows - 1)

    async def test_shift_tab_cycles_through_all_modes(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        for expected_mode, expected_label in (
            ("default", "Approve"),
            ("accept_all", "Accept All"),
            ("plan", "Plan"),
            ("bypass", None),
        ):
            await tui.press("shift+tab")
            await tui.wait_for_text(f"policy mode set to {expected_mode}", timeout=3)
            if expected_label is not None:
                await tui.wait_for_text(expected_label, timeout=2)
            assert "mode:" not in tui.screen.row(tui.screen.rows - 1)


class TestShellMode:
    async def test_bang_opens_shell_mode(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        await tui.type("!")
        # Composer left-bar info row now reads "▌ shell ...".
        await tui.wait_for_predicate(
            lambda s: any(
                "▌" in s.row(i) and "shell" in s.row(i) for i in range(s.rows)
            ),
            timeout=3,
            description="left-bar composer labeled 'shell'",
        )
        assert "mode:" not in tui.screen.row(tui.screen.rows - 1)

    async def test_bang_followed_by_command_visible(
        self, tui: TuiSession, roder_bin: str, roder_env: dict[str, str]
    ) -> None:
        await _ready(tui, roder_bin, roder_env)
        await tui.type("!ls -la")
        await tui.wait_for_text("ls -la", timeout=3)
