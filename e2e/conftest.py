"""Shared fixtures for Roder end-to-end tests."""

from __future__ import annotations

import os
import shutil
from collections.abc import Awaitable, Callable
from pathlib import Path

import pytest
import pytest_asyncio

from tuiwright import TuiSession


REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BIN = REPO_ROOT / "bin" / "roder"


def pytest_xdist_auto_num_workers(config: pytest.Config) -> int | None:
    """Skip the workers for named tests: starting them takes longer than the test."""
    return 0 if all("::" in arg for arg in config.args) else None


@pytest.fixture
def roder_bin() -> str:
    """Resolve the Roder binary path.

    Resolution order:
        1. ``RODER_BIN`` env var
        2. ``bin/roder`` (the repo-local build)
        3. ``roder`` on PATH

    Skips the test if none are usable so this suite can run in environments
    where the binary hasn't been built.
    """
    chosen = os.environ.get("RODER_BIN")
    if chosen and not (os.path.isfile(chosen) and os.access(chosen, os.X_OK)):
        # Falling back would test some other version without saying so.
        pytest.fail(f"RODER_BIN is not an executable file: {chosen}")
    candidates: list[str | None] = [
        chosen,
        str(DEFAULT_BIN) if DEFAULT_BIN.is_file() else None,
        shutil.which("roder"),
    ]
    for c in candidates:
        if c and os.path.isfile(c) and os.access(c, os.X_OK):
            return c
    pytest.skip(
        "no Roder binary found: set RODER_BIN, build with `make build`, "
        "or put `roder` on PATH"
    )


@pytest.fixture
def roder_env(tmp_path: Path) -> dict[str, str]:
    """Env vars given to every Roder subprocess.

    Isolates ``HOME`` and ``XDG_CONFIG_HOME`` in ``tmp_path`` and forces the
    ``mock`` provider/model so host ``~/.roder/config.toml`` state never leaks
    into E2E or snapshot tests. Dummy API keys keep provider init deterministic
    on machines without real credentials.
    """
    return {
        "OPENAI_API_KEY": "sk-test",
        "ANTHROPIC_API_KEY": "sk-ant-test",
        "GEMINI_API_KEY": "test-gemini",
        "RODER_PROVIDER": "mock",
        "RODER_MODEL": "roder/mock/mock",
        "RUST_BACKTRACE": "1",
        "RODER_TEST_MODE": "1",
        "HOME": str(tmp_path),
        "XDG_CONFIG_HOME": str(tmp_path / ".config"),
    }


@pytest.fixture
def project(tmp_path: Path) -> Path:
    """An empty working directory, so tests never touch this repository."""
    path = tmp_path / "project"
    path.mkdir()
    return path


@pytest.fixture
def launch(
    roder_bin: str, roder_env: dict[str, str], project: Path
) -> Callable[..., Awaitable[None]]:
    """Start Roder in a session: ``await launch(tui, "resume", thread_id)``.

    Nothing from the host environment gets in beyond ``PATH`` and locale, so
    real credentials can't leak into a test.
    """

    async def _launch(tui: TuiSession, *args: str, **env: str) -> None:
        await tui.start(
            [roder_bin, *args],
            env={**roder_env, **env},
            inherit_env=False,
            cwd=project,
            cols=120,
            rows=36,
        )
        await tui.wait_for_text("Ask Roder to work on this repo", timeout=12)
        await tui.wait_for_mode("mouse", "paste", "kitty_keyboard")

    return _launch


@pytest_asyncio.fixture
async def roder(tui: TuiSession, launch: Callable[..., Awaitable[None]]) -> TuiSession:
    """A running Roder with its composer ready for input."""
    await launch(tui)
    return tui
