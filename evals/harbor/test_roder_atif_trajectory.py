"""Unit tests for ATIF-v1.8 trajectory export and official leaderboard config."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

sys.path.insert(0, str(Path(__file__).resolve().parent))

from roder_atif_trajectory import (
    SCHEMA_VERSION,
    build_atif_trajectory,
    populate_post_run_trajectory,
    resolve_roder_version,
)
from roder_harbor_agent_settings import parse_agent_settings


class RoderAtifTrajectoryTests(unittest.TestCase):
    def test_converts_multi_model_fallback_events_to_atif_v1_8(self) -> None:
        events = [
            {"type": "thread.started", "thread_id": "thread-123"},
            {"type": "turn.started", "turn_id": "turn-1"},
            {
                "type": "item.completed",
                "item": {"id": "u1", "type": "userMessage", "text": "Solve the task"},
            },
            {
                "type": "item.completed",
                "item": {
                    "id": "r0",
                    "type": "routingDecision",
                    "payload": {
                        "selectedSelection": {
                            "provider": "claude-code",
                            "model": "claude-opus-5-5",
                        }
                    },
                },
            },
            {
                "type": "item.started",
                "item": {
                    "id": "call-1",
                    "type": "toolExecution",
                    "tool_name": "shell",
                    "tool_call_id": "call-1",
                    "payload": {"command": "ls /app"},
                },
            },
            {
                "type": "item.completed",
                "item": {
                    "id": "call-1",
                    "type": "toolExecution",
                    "tool_name": "shell",
                    "tool_call_id": "call-1",
                    "text": "Exit code: 0\nmain.py",
                },
            },
            {
                "type": "item.completed",
                "item": {
                    "id": "r1",
                    "type": "routingDecision",
                    "payload": {
                        "selectedSelection": {
                            "provider": "codex",
                            "model": "gpt-6.2-astra",
                        }
                    },
                },
            },
            {
                "type": "item.completed",
                "item": {
                    "id": "reason-1",
                    "type": "reasoning",
                    "text": "Analyzing output.",
                },
            },
            {
                "type": "item.completed",
                "item": {
                    "id": "msg-1",
                    "type": "agentMessage",
                    "text": "Done.",
                },
            },
            {
                "type": "turn.completed",
                "usage": {
                    "input_tokens": 1200,
                    "cached_input_tokens": 800,
                    "output_tokens": 150,
                },
            },
        ]

        with tempfile.TemporaryDirectory() as tmp:
            logs_dir = Path(tmp)
            (logs_dir / "roder-version.txt").write_text("roder 0.4.46\n", encoding="utf-8")
            (logs_dir / "roder-events.jsonl").write_text(
                "\n".join(json.dumps(e) for e in events) + "\n",
                encoding="utf-8",
            )

            ctx = SimpleNamespace(
                n_input_tokens=None,
                n_cache_tokens=None,
                n_output_tokens=None,
                model_usage=None,
            )
            traj_path = populate_post_run_trajectory(
                logs_dir,
                ctx,
                source_dir=Path(__file__).resolve().parents[2],
                model_name="auto",
                reasoning_effort="xhigh",
            )
            self.assertIsNotNone(traj_path)
            assert traj_path is not None
            data = json.loads(traj_path.read_text(encoding="utf-8"))

        self.assertEqual(data["schema_version"], SCHEMA_VERSION)
        self.assertEqual(data["session_id"], "thread-123")
        self.assertEqual(data["agent"]["name"], "roder-cli")
        self.assertEqual(data["agent"]["version"], "0.4.46")
        self.assertEqual(data["agent"]["model_name"], "auto")
        self.assertEqual(len(data["steps"]), 3)
        self.assertEqual(data["steps"][0]["source"], "user")
        self.assertEqual(data["steps"][1]["model_name"], "claude-code/claude-opus-5-5")
        self.assertEqual(data["steps"][1]["tool_calls"][0]["arguments"], {"command": "ls /app"})
        self.assertEqual(data["steps"][2]["model_name"], "codex/gpt-6.2-astra")
        self.assertEqual(data["steps"][2]["reasoning_content"], "Analyzing output.")
        self.assertEqual(data["final_metrics"]["total_prompt_tokens"], 1200)
        self.assertEqual(data["final_metrics"]["total_cached_tokens"], 800)
        self.assertEqual(data["final_metrics"]["total_completion_tokens"], 150)
        self.assertEqual(ctx.n_input_tokens, 1200)
        self.assertEqual(ctx.n_cache_tokens, 800)
        self.assertEqual(ctx.n_output_tokens, 150)

    def test_empty_events_returns_none(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            p = Path(tmp) / "roder-events.jsonl"
            p.write_text("", encoding="utf-8")
            self.assertIsNone(build_atif_trajectory(p, agent_version="0.4.46"))

    def test_reasoning_effort_kwarg_and_version_fallback(self) -> None:
        repo_root = Path(__file__).resolve().parents[2]
        settings = parse_agent_settings(
            {"reasoning_effort": "xhigh"}, source_dir_default=repo_root
        )
        self.assertEqual(settings.reasoning, "xhigh")
        self.assertRegex(resolve_roder_version(None, repo_root), r"^\d+\.\d+\.\d+")

    def test_official_leaderboard_config_has_no_forbidden_overrides(self) -> None:
        cfg_path = Path(__file__).resolve().parent / "tbench-41-official-leaderboard-auto-xhigh.json"
        cfg = json.loads(cfg_path.read_text(encoding="utf-8"))
        self.assertEqual(cfg["n_samples"], 5)
        self.assertEqual(cfg["timeout_multiplier"], 1.0)
        for forbidden in (
            "agent_timeout_multiplier",
            "verifier_timeout_multiplier",
            "agent_setup_timeout_multiplier",
            "environment_build_timeout_multiplier",
        ):
            self.assertNotIn(forbidden, cfg)
        self.assertEqual(cfg["agents"][0]["kwargs"]["reasoning_effort"], "xhigh")
        self.assertEqual(cfg["datasets"][0]["name"], "terminal-bench/terminal-bench")
        self.assertEqual(cfg["datasets"][0]["ref"], "4.1.0")


if __name__ == "__main__":
    unittest.main()
