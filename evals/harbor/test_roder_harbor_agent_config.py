#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import json
import os
import sys
import tempfile
import types
import unittest
from pathlib import Path
from unittest import mock


ROOT = Path(__file__).resolve().parents[2]
HARBOR_DIR = ROOT / "evals/harbor"
if str(HARBOR_DIR) not in sys.path:
    sys.path.insert(0, str(HARBOR_DIR))

MODULE_PATH = HARBOR_DIR / "roder_harbor_agent.py"


class FakeBaseInstalledAgent:
    def __init__(self, model_name: str | None = None, *args, **kwargs) -> None:
        self.model_name = model_name
        self.logs_dir = Path(".")

    def _setup_env(self) -> dict[str, str]:
        return {}


class FakeExecInput:
    def __init__(self, *, command: str, env: dict[str, str]) -> None:
        self.command = command
        self.env = env


class FakeAgentContext:
    metadata: dict | None = None


class FakeEnvironmentPaths:
    agent_dir = Path("/logs/agent")


def load_module():
    fake_modules = {
        "harbor": types.ModuleType("harbor"),
        "harbor.agents": types.ModuleType("harbor.agents"),
        "harbor.agents.installed": types.ModuleType("harbor.agents.installed"),
        "harbor.agents.installed.base": types.ModuleType(
            "harbor.agents.installed.base"
        ),
        "harbor.environments": types.ModuleType("harbor.environments"),
        "harbor.environments.base": types.ModuleType("harbor.environments.base"),
        "harbor.models": types.ModuleType("harbor.models"),
        "harbor.models.agent": types.ModuleType("harbor.models.agent"),
        "harbor.models.agent.context": types.ModuleType("harbor.models.agent.context"),
        "harbor.models.trial": types.ModuleType("harbor.models.trial"),
        "harbor.models.trial.paths": types.ModuleType("harbor.models.trial.paths"),
    }
    fake_modules["harbor.agents.installed.base"].BaseInstalledAgent = (
        FakeBaseInstalledAgent
    )
    fake_modules["harbor.agents.installed.base"].ExecInput = FakeExecInput
    fake_modules["harbor.environments.base"].BaseEnvironment = object
    fake_modules["harbor.models.agent.context"].AgentContext = FakeAgentContext
    fake_modules["harbor.models.trial.paths"].EnvironmentPaths = FakeEnvironmentPaths
    previous = {name: sys.modules.get(name) for name in fake_modules}
    sys.modules.update(fake_modules)
    try:
        spec = importlib.util.spec_from_file_location("roder_harbor_agent", MODULE_PATH)
        module = importlib.util.module_from_spec(spec)
        assert spec.loader is not None
        spec.loader.exec_module(module)
        return module
    finally:
        for name, value in previous.items():
            if value is None:
                sys.modules.pop(name, None)
            else:
                sys.modules[name] = value


class RoderHarborAgentConfigTests(unittest.TestCase):
    def test_fractional_provider_retry_backoff_factor_is_preserved(self) -> None:
        module = load_module()

        agent = module.RoderCli(reliability_provider_retry_backoff_factor="1.5")

        self.assertIn(
            "provider_retry_backoff_factor = 1.5",
            module.reliability_config_toml(agent._reliability),
        )

    def test_tool_allowlist_is_written_to_config_toml(self) -> None:
        module = load_module()

        agent = module.RoderCli(
            tool_allowlist="read_file,list_files,grep,glob,exec_command,write_stdin,apply_patch"
        )
        setup_command = agent.create_run_agent_commands("solve it")[0].command

        self.assertIn("[tools]", setup_command)
        self.assertIn('allowlist = ["read_file"', setup_command)
        self.assertIn('"apply_patch"', setup_command)
        # broken auxiliary tools are omitted from the allow-list
        self.assertNotIn("media_attach", setup_command)
        self.assertNotIn("chrome_tab_open", setup_command)

    def test_no_tool_allowlist_leaves_all_tools_advertised(self) -> None:
        module = load_module()

        agent = module.RoderCli()
        commands = agent.create_run_agent_commands("solve it")
        setup_command = commands[0].command
        run_command = commands[1].command

        self.assertNotIn("[tools]", setup_command)
        self.assertIn('runtime_profile = "non_interactive"', setup_command)
        self.assertIn("--profile non_interactive", run_command)
        self.assertNotIn("--profile eval", run_command)

    def test_explicit_eval_runtime_profile_is_honored(self) -> None:
        module = load_module()

        agent = module.RoderCli(runtime_profile="eval")
        commands = agent.create_run_agent_commands("solve it")

        self.assertIn('runtime_profile = "eval"', commands[0].command)
        self.assertIn("--profile eval", commands[1].command)

    def test_gemini_api_key_is_forwarded_to_roder_exec_env(self) -> None:
        module = load_module()
        previous = os.environ.get("GEMINI_API_KEY")
        os.environ["GEMINI_API_KEY"] = "test-gemini-key"
        try:
            agent = module.RoderCli(model_name="gemini/gemini-3.5-flash")

            commands = agent.create_run_agent_commands("solve it")
        finally:
            if previous is None:
                os.environ.pop("GEMINI_API_KEY", None)
            else:
                os.environ["GEMINI_API_KEY"] = previous

        self.assertEqual("test-gemini-key", commands[0].env.get("GEMINI_API_KEY"))
        self.assertEqual("test-gemini-key", commands[1].env.get("GEMINI_API_KEY"))
        self.assertNotIn("test-gemini-key", commands[0].command)
        self.assertNotIn("test-gemini-key", commands[1].command)

    def test_claude_code_opus55_config_setup_and_env(self) -> None:
        module = load_module()

        agent = module.RoderCli(
            model_name="claude-code/claude-opus-5-5",
            reasoning="xhigh",
        )
        setup_env = agent._setup_env()
        commands = agent.create_run_agent_commands("solve it")
        setup_command = commands[0].command
        run_env = commands[1].env

        self.assertEqual("1", setup_env.get("RODER_HARBOR_NEED_CLAUDE"))
        self.assertIn('provider = "claude-code"', setup_command)
        self.assertIn('model = "claude-opus-5-5"', setup_command)
        self.assertIn('reasoning = "xhigh"', setup_command)
        self.assertIn("/installed-agent/claude-credentials.json", setup_command)
        self.assertIn("/installed-agent/claude-config.json", setup_command)
        self.assertEqual("0", run_env.get("RODER_CLAUDE_CODE_ENABLE_CHROME"))
        self.assertEqual("1", run_env.get("CLAUDE_CODE_DISABLE_AUTOUPDATER"))
        self.assertEqual("1", run_env.get("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC"))

    def test_claude_staging_sanitizes_credentials_and_config(self) -> None:
        import roder_claude_code_staging as staging

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            creds_path = root / ".credentials.json"
            creds_path.write_text(
                json.dumps(
                    {
                        "mcpOAuth": {"server": {"token": "strip-me"}},
                        "claudeAiOauth": {"subscriptionType": "max", "expiresAt": 123},
                    }
                )
            )
            cfg_path = root / ".claude.json"
            cfg_path.write_text(
                json.dumps(
                    {
                        "claudeInChromeDefaultEnabled": True,
                        "chromeExtension": {"pairedDeviceId": "dev-1"},
                        "oauthAccount": {"emailAddress": "user@example.com"},
                    }
                )
            )

            creds_payload = json.loads(
                staging.build_sanitized_claude_credentials_payload(creds_path) or "{}"
            )
            cfg_payload = json.loads(staging.build_sanitized_claude_config_payload(cfg_path))

            self.assertEqual(["claudeAiOauth"], list(creds_payload.keys()))
            self.assertEqual("max", creds_payload["claudeAiOauth"]["subscriptionType"])
            self.assertTrue(cfg_payload["hasCompletedOnboarding"])
            self.assertFalse(cfg_payload["claudeInChromeDefaultEnabled"])
            self.assertNotIn("chromeExtension", cfg_payload)
            self.assertEqual(
                {"emailAddress": "user@example.com"}, cfg_payload.get("oauthAccount")
            )

    def test_resolve_host_claude_binary_skips_mise_wrapper_and_accepts_linux_elf(self) -> None:
        import roder_claude_code_staging as staging

        # Minimal 20-byte little-endian ELF header with e_machine = 0x3E (x86_64)
        elf_x86_64 = b"\x7fELF\x02\x01\x01" + b"\x00" * 11 + b"\x3e\x00"

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            mise_bin = root / "mise"
            mise_bin.write_bytes(elf_x86_64)
            mise_wrapper = root / "claude-shim"
            mise_wrapper.symlink_to(mise_bin)

            real_claude = root / "claude"
            real_claude.write_bytes(elf_x86_64)

            with (
                mock.patch.object(staging, "_mise_which_claude", return_value=None),
                mock.patch.object(staging.Path, "home", return_value=root / "empty-home"),
                mock.patch.object(staging.shutil, "which", return_value=str(mise_wrapper)),
            ):
                self.assertIsNone(
                    staging.resolve_host_claude_binary(mise_wrapper, root)
                )

            resolved = staging.resolve_host_claude_binary(real_claude, root)
            self.assertEqual((real_claude.resolve(), "amd64"), resolved)

    def test_stage_claude_skips_host_binary_on_blaxel_but_uploads_on_docker(self) -> None:
        import asyncio
        import roder_claude_code_staging as staging

        elf_x86_64 = b"\x7fELF\x02\x01\x01" + b"\x00" * 11 + b"\x3e\x00"

        class FakeBlaxelEnvironment:
            def __init__(self) -> None:
                self.uploads: list[str] = []

            async def upload_file(self, *, source_path: Path, target_path: str) -> None:
                self.uploads.append(target_path)

        class FakeDockerEnvironment(FakeBlaxelEnvironment):
            pass

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            claude_bin = root / "claude"
            claude_bin.write_bytes(elf_x86_64)
            creds = root / ".credentials.json"
            creds.write_text(json.dumps({"claudeAiOauth": {"subscriptionType": "max"}}))
            cfg = root / ".claude.json"
            cfg.write_text(json.dumps({"hasCompletedOnboarding": True}))

            blaxel_env = FakeBlaxelEnvironment()
            docker_env = FakeDockerEnvironment()

            asyncio.run(
                staging.stage_claude_code_into_environment(
                    blaxel_env,
                    provider="claude-code",
                    claude_binary=claude_bin,
                    claude_credentials_file=creds,
                    claude_config_file=cfg,
                    source_dir=root,
                )
            )
            asyncio.run(
                staging.stage_claude_code_into_environment(
                    docker_env,
                    provider="claude-code",
                    claude_binary=claude_bin,
                    claude_credentials_file=creds,
                    claude_config_file=cfg,
                    source_dir=root,
                )
            )

        self.assertTrue(staging.is_remote_cloud_environment(blaxel_env))
        self.assertFalse(staging.is_remote_cloud_environment(docker_env))
        self.assertEqual(
            ["/installed-agent/claude-credentials.json", "/installed-agent/claude-config.json"],
            blaxel_env.uploads,
        )
        self.assertEqual(
            [
                "/installed-agent/claude-linux-amd64",
                "/installed-agent/claude-credentials.json",
                "/installed-agent/claude-config.json",
            ],
            docker_env.uploads,
        )

    def test_capabilities_skills_mcp_and_root_cwd_guard(self) -> None:
        module = load_module()
        self.assertTrue(module.RoderCli.capabilities.skills)
        self.assertTrue(module.RoderCli.capabilities.mcp_servers)

        agent = module.RoderCli(model_name="claude-code/claude-opus-5-5", reasoning="xhigh")
        agent.skills_dir = "/app/barber-shop-site/.agents/skills"
        agent.mcp_servers = [
            types.SimpleNamespace(
                name="playwright",
                transport="sse",
                url="http://playwright-mcp:3080/sse",
            )
        ]
        commands = agent.create_run_agent_commands("solve it")
        setup_cmd = commands[0].command
        run_cmd = commands[1].command

        self.assertIn("/app/barber-shop-site/.agents/skills", setup_cmd)
        self.assertIn("/tmp/roder-harbor/skills/", setup_cmd)
        self.assertIn("/tmp/roder-harbor/mcp.json", setup_cmd)
        self.assertIn("http://playwright-mcp:3080/sse", setup_cmd)
        self.assertIn('if [ "$PWD" = "/" ]; then', run_cmd)

    def test_auto_model_mode_stages_claude_and_codex_and_renders_auto_config(self) -> None:
        import asyncio
        import roder_claude_code_staging as staging

        module = load_module()
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            creds = root / ".credentials.json"
            creds.write_text(json.dumps({"claudeAiOauth": {"subscriptionType": "max"}}))
            cfg = root / ".claude.json"
            cfg.write_text(json.dumps({"hasCompletedOnboarding": True}))

            agent = module.RoderCli(
                model_name="auto",
                reasoning="xhigh",
                claude_credentials_file=str(creds),
                claude_config_file=str(cfg),
            )
            self.assertEqual(("auto", "auto"), agent._resolved_provider_model())
            self.assertEqual("1", agent._setup_env().get("RODER_HARBOR_NEED_CLAUDE"))
            commands = agent.create_run_agent_commands("solve it")
            setup_cmd = commands[0].command
            self.assertIn('provider = "auto"', setup_cmd)
            self.assertIn('model = "auto"', setup_cmd)
            self.assertEqual("0", commands[1].env.get("RODER_CLAUDE_CODE_ENABLE_CHROME"))

            class FakeEnv:
                def __init__(self) -> None:
                    self.uploads: list[str] = []

                async def upload_file(self, *, source_path: Path, target_path: str) -> None:
                    self.uploads.append(target_path)

            env = FakeEnv()
            asyncio.run(
                staging.stage_claude_code_into_environment(
                    env,
                    provider="auto",
                    claude_binary=None,
                    claude_credentials_file=creds,
                    claude_config_file=cfg,
                    source_dir=root,
                    stage_host_binary=False,
                )
            )
            self.assertEqual(
                ["/installed-agent/claude-credentials.json", "/installed-agent/claude-config.json"],
                env.uploads,
            )


if __name__ == "__main__":
    unittest.main()
