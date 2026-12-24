"""A chosen search provider that cannot work must not look like it does."""

from __future__ import annotations

from collections.abc import Awaitable, Callable
from pathlib import Path

from tuiwright import TuiSession


async def test_provider_without_a_key_is_reported(
    tui: TuiSession, launch: Callable[..., Awaitable[None]], tmp_path: Path
) -> None:
    config = tmp_path / ".roder"
    config.mkdir()
    (config / "config.toml").write_text(
        '[web_search]\nenabled = true\nmode = "external"\nprovider = "tavily"\n'
    )
    await launch(tui)
    await tui.wait_for_text("Web search is off: Tavily has no API key.")
    await tui.press("ctrl+p")
    await tui.click_text("Web search provider", region="Menu (")
    await tui.wait_for_text(
        "Tavily - off: paste API key or set TAVILY_API_KEY", region="Web search provider ("
    )
