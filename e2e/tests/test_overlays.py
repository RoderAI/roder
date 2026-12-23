"""Menus, dialogs and palettes, driven by keyboard and by mouse."""

from __future__ import annotations

import pytest

from tuiwright import TuiSession


async def test_menu_opens_and_closes_with_the_mouse(roder: TuiSession) -> None:
    await roder.click_text("⚙ Menu")
    await roder.wait_for_text("Models", region="Menu (")
    await roder.click_text("× ╮")
    await roder.wait_for_text_gone("Menu (Enter select")


async def test_typing_filters_the_menu(roder: TuiSession) -> None:
    await roder.press("ctrl+p")
    await roder.wait_for_text("Providers", region="Menu (")
    await roder.type("them")
    await roder.wait_for_text_gone("Providers", region="Menu (")
    assert roder.region(title="Menu (").contains("Themes")


async def test_submenu_by_click_and_back_by_escape(roder: TuiSession) -> None:
    await roder.press("ctrl+p")
    await roder.click_text("Settings", region="Menu (")
    await roder.wait_for_text("✓ Default mode: Bypass", region="Settings (")
    await roder.press("escape")
    await roder.wait_for_text("Agent backend", region="Menu (")


@pytest.mark.parametrize(
    ("key", "title", "content"),
    [
        ("ctrl+o", "Threads", "Current | Idle"),
        ("ctrl+g", "Thread goal", "What should this thread accomplish?"),
        ("?", "shortcuts", "switch threads"),
        ("ctrl+c", "Exit Roder", "Close the TUI?"),
    ],
)
async def test_overlay_opens_by_key_and_escape_closes_it(
    roder: TuiSession, key: str, title: str, content: str
) -> None:
    await roder.press(key)
    await roder.wait_for_text(content, region=title)
    await roder.press("escape")
    await roder.wait_for_text_gone(content)
    assert roder.alive


async def test_event_log_toggles(roder: TuiSession) -> None:
    await roder.press("ctrl+l")
    await roder.wait_for_text("event log shown")
    await roder.press("ctrl+l")
    await roder.wait_for_text_gone("event log shown")


async def test_slash_palette_narrows_and_completes(roder: TuiSession) -> None:
    await roder.type("/")
    await roder.wait_for_text("Slash commands")
    await roder.wait_for_text("/compact")
    await roder.type("cle")
    await roder.wait_for_text_gone("/compact")
    await roder.press("tab")
    await roder.wait_for_text("▌ /clear")


async def test_overlay_survives_a_resize(roder: TuiSession) -> None:
    await roder.press("ctrl+p")
    await roder.wait_for_text("Models", region="Menu (")
    await roder.resize(80, 24)
    # Its right border was cut off, so the box only exists again once redrawn.
    await roder.wait_for_text("Models", region="Menu (")
    assert roder.region(title="Menu (").right <= 80
