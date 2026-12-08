"""Stage the local Claude Code CLI binary and sanitized OAuth config into Harbor containers."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path
from typing import Any

ELF_MAGIC = b"\x7fELF"
ELF_MACHINE_X86_64 = 0x3E
ELF_MACHINE_AARCH64 = 0xB7


def detect_linux_elf_arch(path: Path) -> str | None:
    """Return ``'amd64'`` or ``'arm64'`` for Linux ELF executables, else ``None``."""
    try:
        with path.open("rb") as handle:
            header = handle.read(20)
    except OSError:
        return None
    if len(header) < 20 or header[:4] != ELF_MAGIC:
        return None
    # e_ident[EI_DATA] == 1 -> little-endian; e_machine is at bytes 18..20.
    byteorder = "little" if header[5] == 1 else "big"
    machine = int.from_bytes(header[18:20], byteorder)
    if machine == ELF_MACHINE_X86_64:
        return "amd64"
    if machine == ELF_MACHINE_AARCH64:
        return "arm64"
    return None


def _mise_which_claude() -> Path | None:
    if not shutil.which("mise"):
        return None
    try:
        result = subprocess.run(
            ["mise", "which", "claude"],
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return None
    if result.returncode != 0:
        return None
    output = result.stdout.strip()
    return Path(output) if output else None


def resolve_host_claude_binary(
    explicit_path: Path | None,
    source_dir: Path,
) -> tuple[Path, str] | None:
    """Locate a standalone Linux ELF ``claude`` binary on the host."""
    candidates: list[Path] = []
    if explicit_path is not None:
        candidates.append(explicit_path)
    candidates.extend(
        [
            source_dir / "evals/harbor/artifacts/claude-linux-amd64",
            source_dir / "evals/harbor/artifacts/claude-linux-arm64",
        ]
    )
    if mise_path := _mise_which_claude():
        candidates.append(mise_path)
    home = Path.home()
    candidates.extend(
        [
            home / ".local/share/mise/installs/claude/latest/claude",
            home / ".local/bin/claude",
        ]
    )
    if which_claude := shutil.which("claude"):
        candidates.append(Path(which_claude))

    seen: set[Path] = set()
    for candidate in candidates:
        if not candidate.exists():
            continue
        resolved = candidate.resolve()
        if resolved in seen or not resolved.is_file():
            continue
        seen.add(resolved)
        if resolved.name == "mise":
            continue
        arch = detect_linux_elf_arch(resolved)
        if arch is not None:
            return resolved, arch
    return None


def build_sanitized_claude_credentials_payload(credentials_path: Path) -> str | None:
    """Extract only ``claudeAiOauth`` from ``~/.claude/.credentials.json``."""
    if not credentials_path.exists():
        return None
    try:
        data = json.loads(credentials_path.read_text())
    except (OSError, json.JSONDecodeError):
        return None
    if not isinstance(data, dict):
        return None
    oauth = data.get("claudeAiOauth")
    if not isinstance(oauth, dict):
        return None
    return json.dumps({"claudeAiOauth": oauth}, separators=(",", ":"))


def build_sanitized_claude_config_payload(config_path: Path) -> str:
    """Build a minimal headless ``.claude.json`` without Chrome or host MCP entries."""
    payload: dict[str, Any] = {
        "hasCompletedOnboarding": True,
        "claudeInChromeDefaultEnabled": False,
    }
    if config_path.exists():
        try:
            data = json.loads(config_path.read_text())
        except (OSError, json.JSONDecodeError):
            data = None
        if isinstance(data, dict) and isinstance(data.get("oauthAccount"), dict):
            payload["oauthAccount"] = data["oauthAccount"]
    return json.dumps(payload, separators=(",", ":"))


def is_remote_cloud_environment(environment: Any) -> bool:
    """Return True for remote cloud environments where uploading 282 MB from host is slow."""
    cls = type(environment)
    ident = f"{cls.__module__}.{cls.__name__}".lower()
    return "blaxel" in ident


async def stage_claude_code_into_environment(
    environment: Any,
    *,
    provider: str,
    claude_binary: Path | None,
    claude_credentials_file: Path,
    claude_config_file: Path,
    source_dir: Path,
    stage_host_binary: bool | None = None,
) -> None:
    """Upload the Linux ``claude`` binary (on local envs) and sanitized OAuth files when using ``claude-code`` or ``auto``."""
    if provider not in {"claude-code", "auto"}:
        return
    should_upload_binary = (
        (not is_remote_cloud_environment(environment))
        if stage_host_binary is None
        else stage_host_binary
    )
    if should_upload_binary and (resolved := resolve_host_claude_binary(claude_binary, source_dir)):
        binary_path, arch = resolved
        await environment.upload_file(
            source_path=binary_path,
            target_path=f"/installed-agent/claude-linux-{arch}",
        )

    creds_json = build_sanitized_claude_credentials_payload(claude_credentials_file)
    if creds_json is None:
        return
    config_json = build_sanitized_claude_config_payload(claude_config_file)
    temp_dir = Path(tempfile.mkdtemp(prefix="roder-harbor-claude-"))
    try:
        os.chmod(temp_dir, 0o700)
        creds_path = temp_dir / "claude-credentials.json"
        creds_path.write_text(creds_json)
        os.chmod(creds_path, 0o600)
        await environment.upload_file(
            source_path=creds_path,
            target_path="/installed-agent/claude-credentials.json",
        )

        cfg_path = temp_dir / "claude-config.json"
        cfg_path.write_text(config_json)
        os.chmod(cfg_path, 0o600)
        await environment.upload_file(
            source_path=cfg_path,
            target_path="/installed-agent/claude-config.json",
        )
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)
