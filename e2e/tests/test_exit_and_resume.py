"""Leaving Roder must hand the terminal back, and the thread must be resumable."""

from __future__ import annotations

from tuiwright import TuiSession


async def _exit(tui: TuiSession) -> None:
    await tui.press("ctrl+c")
    await tui.click_text("Exit", region="Exit Roder")
    assert await tui.wait_for_exit() == 0


async def test_cancel_button_keeps_roder_running(roder: TuiSession) -> None:
    await roder.press("ctrl+c")
    await roder.click_text("Cancel", region="Exit Roder")
    await roder.wait_for_text_gone("Exit Roder")
    await roder.type("still here")
    await roder.wait_for_text("▌ still here")


async def test_exit_restores_the_terminal(roder: TuiSession) -> None:
    await _exit(roder)
    for mode in ("alt_screen", "mouse", "paste", "focus", "kitty_keyboard"):
        assert not roder.mode_enabled(mode), f"{mode} left on after exit"
    assert not roder.screen.cursor.hidden
    assert not roder.screen.contains("Ask Roder")


async def test_thread_can_be_resumed(tui_factory, launch) -> None:
    first = tui_factory()
    await launch(first)
    await first.type("remember the heron")
    await first.press("enter")
    await first.wait_for_text("Turn completed")
    await _exit(first)
    saved = await first.wait_for_text(r"Saved as ([0-9a-f-]{36})", regex=True)

    second = tui_factory()
    await launch(second, "resume", saved.group(1))
    await second.wait_for_text("❯ remember the heron")
    await second.wait_for_text("hello from roder")
