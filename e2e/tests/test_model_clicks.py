"""Clicking the model or its reasoning effort opens the menu that changes it."""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from pathlib import Path

import pytest

from tuiwright import TuiSession

MODEL = "openai/gpt-6.2-sol"


@pytest.fixture
async def openai(
    tui: TuiSession, launch: Callable[..., Awaitable[None]]
) -> TuiSession:
    # Choosing a model or an effort sends nothing to the provider.
    await launch(tui, RODER_PROVIDER="openai", RODER_MODEL=f"roder/{MODEL}")
    return tui


async def test_model_in_the_top_row_opens_the_models(openai: TuiSession) -> None:
    await openai.click_text(MODEL)
    await openai.wait_for_text("GPT-6.2 Sol)", region="Configured models (")
    await openai.click_text("× ╮")
    await openai.wait_for_text_gone("Configured models")
    assert MODEL in openai.screen.row(0)


async def test_effort_can_be_changed_from_either_row(openai: TuiSession) -> None:
    await openai.wait_for_text("reasoning low")
    await openai.click_text("reasoning low")
    await openai.click_text("high - ", region="Reasoning effort (")
    await openai.wait_for_text("reasoning high")
    await openai.click_text("High")
    await openai.click_text("low - ", region="Reasoning effort (")
    await openai.wait_for_text(" — Low")
    assert f"{MODEL}  reasoning low" in openai.screen.row(0)


async def choose_high_effort(tui: TuiSession) -> None:
    await tui.click_text("reasoning low")
    await tui.click_text("high - ", region="Reasoning effort (")
    await tui.wait_for_text("reasoning high")


async def test_a_choice_becomes_the_default(openai: TuiSession, tmp_path: Path) -> None:
    await choose_high_effort(openai)
    config = (tmp_path / ".roder" / "config.toml").read_text()
    assert f'model = "roder/{MODEL}"' in config
    assert 'reasoning = "high"' in config


async def test_a_choice_after_the_model_option_keeps_the_default(
    tui: TuiSession, launch: Callable[..., Awaitable[None]], tmp_path: Path
) -> None:
    config = tmp_path / ".roder" / "config.toml"
    config.parent.mkdir()
    config.write_text('model = "roder/mock/mock"\n')
    await launch(tui, "--model", f"roder/{MODEL}")
    await choose_high_effort(tui)
    await tui.wait_for_text("Your default model stays the same.")
    assert config.read_text() == 'model = "roder/mock/mock"\n'
