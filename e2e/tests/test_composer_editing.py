"""Editing keys that depend on Roder's keyboard protocol and on layout width."""

from __future__ import annotations

from tuiwright import TuiSession


async def test_shift_enter_inserts_a_newline(roder: TuiSession) -> None:
    await roder.type("line one")
    await roder.press("shift+enter")
    await roder.type("line two")
    await roder.wait_for_text("▌ line one\n▌ line two")
    assert "Turn completed" not in roder.screen.text


async def test_ctrl_j_inserts_a_newline(roder: TuiSession) -> None:
    await roder.type("line one")
    await roder.press("ctrl+j")
    await roder.type("line two")
    await roder.wait_for_text("▌ line one\n▌ line two")


async def test_alt_backspace_deletes_a_word(roder: TuiSession) -> None:
    await roder.type("alpha beta gamma")
    await roder.wait_for_text("alpha beta gamma")
    await roder.press("alt+backspace")
    await roder.wait_for_text_gone("gamma")
    assert roder.screen.contains("alpha beta")


async def test_wide_characters_keep_their_columns(roder: TuiSession) -> None:
    await roder.type("你好 ⚙️ end")
    await roder.wait_for_text("你好 ⚙️ end")
    start = roder.screen.find("你好")[0]
    # Two wide characters, a space, a two-cell emoji and another space.
    assert roder.screen.find("end")[0].col == start.col + 8


async def test_large_paste_leaves_roder_responsive(roder: TuiSession) -> None:
    await roder.paste("\n".join(f"pasted line {i}" for i in range(4000)))
    await roder.press("ctrl+p")
    await roder.wait_for_text("Models", region="Menu", timeout=15)


async def test_draft_survives_the_thread_switcher(roder: TuiSession) -> None:
    await roder.type("unfinished prompt")
    await roder.press("ctrl+o")
    await roder.wait_for_text("Untitled thread", region="Threads")
    await roder.press("escape")
    await roder.wait_for_text_gone("Untitled thread")
    assert roder.screen.contains("▌ unfinished prompt")
