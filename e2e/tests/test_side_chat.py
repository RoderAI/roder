"""`/side` and `/btw`: a temporary chat beside the main conversation."""

from __future__ import annotations

from pathlib import Path

import pytest

from tuiwright import TuiSession

REPLY = "hello from roder"


async def _open(roder: TuiSession, command: str) -> None:
    await roder.type(command)
    await roder.press("enter")
    await roder.wait_for_text("Ask a side question", region="Side chat")


@pytest.mark.parametrize("command", ["/side", "/btw"])
async def test_question_is_answered_beside_the_conversation(
    roder: TuiSession, command: str
) -> None:
    await _open(roder, f"{command} what is this?")
    await roder.wait_for_text(REPLY, region="Side chat")
    await roder.type("and this?")
    await roder.press("enter")
    await roder.wait_for_predicate(
        lambda s: len(s.find(REPLY)) == 2, description="both side replies"
    )
    await roder.press("escape")
    await roder.wait_for_text_gone("Side chat")
    # Nothing reached the main conversation, its prompt, or the agent list.
    for text in ("what is this?", "and this?", REPLY, "1 agent"):
        assert not roder.screen.contains(text)


async def test_closing_deletes_the_side_chat(roder: TuiSession, tmp_path: Path) -> None:
    def saved() -> list[Path]:
        return list(tmp_path.rglob("events.jsonl"))

    before = len(saved())
    await _open(roder, "/side delete me")
    await roder.wait_for_text(REPLY, region="Side chat")
    assert len(saved()) == before + 1
    await roder.click_text("× ╮")
    await roder.wait_for_text_gone("Side chat")
    await roder.wait_for_predicate(
        lambda _: len(saved()) == before, description="side chat removed from disk"
    )
