"""Sending prompts and commands, against the deterministic mock provider."""

from __future__ import annotations

from tuiwright import TuiSession

REPLY = "hello from roder"


async def _send(roder: TuiSession, prompt: str) -> None:
    await roder.type(prompt)
    await roder.press("enter")


async def test_prompt_gets_a_reply(roder: TuiSession) -> None:
    await _send(roder, "what is this?")
    await roder.wait_for_text(f"❯ what is this\\?(?s:.*){REPLY}(?s:.*)Turn completed", regex=True)
    # The composer is empty and idle again.
    await roder.wait_for_text("Ask Roder to work on this repo")
    await roder.wait_for_text("idle", region=roder.region(rows=(0, 1), cols=(0, 120)))


async def test_replies_accumulate(roder: TuiSession) -> None:
    for i in (1, 2):
        await _send(roder, f"question {i}")
        await roder.wait_for_predicate(
            lambda s, n=i: len(s.find("Turn completed")) == n, description=f"{i} finished turns"
        )
    await roder.wait_for_predicate(
        lambda s: len(s.find(REPLY)) == 2, description="both replies fully revealed"
    )


async def test_window_title_and_bell_follow_the_turn(tui: TuiSession, launch) -> None:
    # Roder only names the pane when it runs inside the Rex terminal.
    await launch(tui, TERM_PROGRAM="rex", REX_BLOCK="1")
    await tui.wait_for_predicate(
        lambda _: tui.title.startswith("Roder: Thread "), description="initial title"
    )
    bells = tui.bell_count
    await _send(tui, "rename my window")
    await tui.wait_for_text("Turn completed")
    await tui.wait_for_predicate(
        lambda _: tui.title == "Roder: rename my window", description="title names the prompt"
    )
    await tui.wait_for_predicate(
        lambda _: tui.bell_count > bells, description="bell when the turn finishes"
    )


async def test_shell_command_output(roder: TuiSession) -> None:
    await _send(roder, "!echo $((40 + 2)) answers")
    await roder.wait_for_text("42 answers")


async def test_clear_empties_the_conversation(roder: TuiSession) -> None:
    await _send(roder, "soon forgotten")
    await roder.wait_for_text("Turn completed")
    await _send(roder, "/clear")
    await roder.wait_for_text("Conversation display cleared.")
    await roder.wait_for_text_gone("soon forgotten")


async def test_dragging_copies_the_selection(tui: TuiSession, launch) -> None:
    # As "rex", Roder copies through the terminal (OSC 52) and not pbcopy,
    # which would overwrite the clipboard of whoever runs the tests.
    await launch(tui, TERM_PROGRAM="rex")
    await _send(tui, "copy this")
    # Text stays where it is once the turn is over, though its colour still fades.
    await tui.wait_for_text("Turn completed")
    await tui.wait_for_text(REPLY)
    start = tui.screen.find(REPLY)[0]
    await tui.drag(start.row, start.col, start.row, start.col + len(REPLY) - 1)
    await tui.wait_for_text("Copied to clipboard")
    assert tui.clipboard == REPLY
