"""Shared fixtures for Roder end-to-end tests."""

from __future__ import annotations

import os
import shutil
from pathlib import Path

import pytest


REPO_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BIN = REPO_ROOT / "bin" / "roder"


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
    candidates: list[str | None] = [
        os.environ.get("RODER_BIN"),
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
        "OPENAI_API_KEY": os.environ.get("OPENAI_API_KEY", "sk-test"),
        "ANTHROPIC_API_KEY": os.environ.get("ANTHROPIC_API_KEY", "sk-ant-test"),
        "GEMINI_API_KEY": os.environ.get("GEMINI_API_KEY", "test-gemini"),
        "RODER_PROVIDER": "mock",
        "RODER_MODEL": "roder/mock/mock",
        "RUST_BACKTRACE": "1",
        "RODER_TEST_MODE": "1",
        "HOME": str(tmp_path),
        "XDG_CONFIG_HOME": str(tmp_path / ".config"),
    }
