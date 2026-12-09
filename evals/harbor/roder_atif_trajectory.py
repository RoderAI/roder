"""Convert Roder ``roder-events.jsonl`` logs into Harbor ATIF-v1.8 trajectories.

Official Terminal-Bench 4.1 (``4-1-0``) leaderboard static analysis requires every
rewarded trial to carry a validated ATIF ``trajectory.json`` file (``trajectory_path``)
so the maintainer ``/judge`` pipeline can audit trajectories and compute token metrics.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path
from typing import Any

SCHEMA_VERSION = "ATIF-v1.8"
_VERSION_RE = re.compile(r'^\s*version\s*=\s*"([^"]+)"', re.MULTILINE)


def resolve_roder_version(logs_dir: Path | None, source_dir: Path) -> str:
    """Resolve the Roder CLI version from trial logs or ``crates/roder-cli/Cargo.toml``."""
    if logs_dir is not None:
        version_file = logs_dir / "roder-version.txt"
        if version_file.exists():
            raw = version_file.read_text(encoding="utf-8", errors="replace").strip()
            if raw:
                parts = raw.split()
                return parts[-1] if parts[0].lower() == "roder" and len(parts) > 1 else raw
    cargo_toml = source_dir / "crates" / "roder-cli" / "Cargo.toml"
    if cargo_toml.exists():
        match = _VERSION_RE.search(cargo_toml.read_text(encoding="utf-8", errors="replace"))
        if match:
            return match.group(1)
    return "0.4.46"


def _normalize_arguments(payload: Any) -> dict[str, Any]:
    if isinstance(payload, dict):
        return payload
    if isinstance(payload, str):
        stripped = payload.strip()
        if stripped:
            try:
                parsed = json.loads(stripped)
                if isinstance(parsed, dict):
                    return parsed
            except json.JSONDecodeError:
                pass
            return {"raw": stripped}
    if payload is None:
        return {}
    return {"value": payload}


def _extract_model_update(event: dict[str, Any]) -> str | None:
    item = event.get("item")
    if not isinstance(item, dict):
        return None
    item_type = item.get("type")
    payload = item.get("payload")
    if not isinstance(payload, dict):
        return None
    if item_type == "routingDecision":
        sel = payload.get("selectedSelection")
        if isinstance(sel, dict) and sel.get("provider") and sel.get("model"):
            return f"{sel['provider']}/{sel['model']}"
    if item_type == "raw":
        meta = payload.get("ProviderMetadata")
        if isinstance(meta, dict) and meta.get("kind") == "model_profile_segment":
            provider = meta.get("provider")
            model = meta.get("model")
            if provider and model:
                return f"{provider}/{model}"
    return None


def build_atif_trajectory(
    events_path: Path,
    *,
    agent_version: str,
    model_name: str | None = None,
    reasoning_effort: str | None = None,
) -> dict[str, Any] | None:
    """Build an ATIF-v1.8 trajectory dictionary from ``roder-events.jsonl``."""
    if not events_path.exists():
        return None

    session_id = "roder-session"
    active_model = model_name
    steps: list[dict[str, Any]] = []
    pending_reasoning_parts: list[str] = []
    started_tools: dict[str, tuple[str, dict[str, Any]]] = {}
    emitted_tool_ids: set[str] = set()
    total_prompt = 0
    total_cached = 0
    total_output = 0
    saw_usage = False

    def take_reasoning() -> str | None:
        if not pending_reasoning_parts:
            return None
        combined = "\n".join(p for p in pending_reasoning_parts if p).strip()
        pending_reasoning_parts.clear()
        return combined or None

    with events_path.open("r", encoding="utf-8", errors="replace") as handle:
        for raw_line in handle:
            line = raw_line.strip()
            if not line:
                continue
            try:
                event = json.loads(line)
            except json.JSONDecodeError:
                continue
            if not isinstance(event, dict):
                continue

            ev_type = event.get("type")
            if ev_type == "thread.started" and event.get("thread_id"):
                session_id = str(event["thread_id"])
                continue
            if ev_type == "turn.completed":
                usage = event.get("usage")
                if isinstance(usage, dict):
                    saw_usage = True
                    total_prompt += int(usage.get("input_tokens") or 0)
                    total_cached += int(usage.get("cached_input_tokens") or 0)
                    total_output += int(usage.get("output_tokens") or 0)
                continue
            if ev_type == "item.updated":
                continue

            if updated_model := _extract_model_update(event):
                active_model = updated_model

            item = event.get("item")
            if not isinstance(item, dict):
                continue
            item_type = item.get("type")

            if ev_type == "item.started" and item_type == "toolExecution":
                call_id = str(item.get("tool_call_id") or item.get("id") or "")
                if call_id and call_id not in started_tools:
                    started_tools[call_id] = (
                        str(item.get("tool_name") or "tool"),
                        _normalize_arguments(item.get("payload")),
                    )
                continue

            if ev_type != "item.completed":
                continue

            if item_type == "userMessage":
                text = str(item.get("text") or "")
                steps.append(
                    {
                        "step_id": len(steps) + 1,
                        "source": "user",
                        "message": text,
                    }
                )
            elif item_type == "reasoning":
                text = str(item.get("text") or "").strip()
                if text:
                    pending_reasoning_parts.append(text)
            elif item_type == "agentMessage":
                text = str(item.get("text") or "")
                step: dict[str, Any] = {
                    "step_id": len(steps) + 1,
                    "source": "agent",
                    "message": text,
                }
                if active_model:
                    step["model_name"] = active_model
                if reasoning_effort:
                    step["reasoning_effort"] = reasoning_effort
                if reasoning := take_reasoning():
                    step["reasoning_content"] = reasoning
                steps.append(step)
            elif item_type == "toolExecution":
                call_id = str(item.get("tool_call_id") or item.get("id") or f"call-{len(steps)+1}")
                if call_id in emitted_tool_ids:
                    continue
                emitted_tool_ids.add(call_id)
                fallback_name, fallback_args = started_tools.get(call_id, ("tool", {}))
                tool_name = str(item.get("tool_name") or fallback_name)
                args = (
                    _normalize_arguments(item.get("payload"))
                    if item.get("payload") is not None
                    else fallback_args
                )
                output_text = str(item.get("text") or "")
                step = {
                    "step_id": len(steps) + 1,
                    "source": "agent",
                    "message": "",
                    "tool_calls": [
                        {
                            "tool_call_id": call_id,
                            "function_name": tool_name,
                            "arguments": args,
                        }
                    ],
                    "observation": {
                        "results": [
                            {
                                "source_call_id": call_id,
                                "content": output_text,
                            }
                        ]
                    },
                }
                if active_model:
                    step["model_name"] = active_model
                if reasoning_effort:
                    step["reasoning_effort"] = reasoning_effort
                if reasoning := take_reasoning():
                    step["reasoning_content"] = reasoning
                steps.append(step)

    if not steps:
        return None

    final_metrics: dict[str, Any] = {"total_steps": len(steps)}
    if saw_usage:
        final_metrics["total_prompt_tokens"] = total_prompt
        final_metrics["total_completion_tokens"] = total_output
        final_metrics["total_cached_tokens"] = total_cached
        for step in reversed(steps):
            if step.get("source") == "agent":
                step["metrics"] = {
                    "prompt_tokens": total_prompt,
                    "completion_tokens": total_output,
                    "cached_tokens": total_cached,
                }
                break

    agent_info: dict[str, Any] = {
        "name": "roder-cli",
        "version": agent_version,
    }
    if model_name or active_model:
        agent_info["model_name"] = model_name or active_model
    if reasoning_effort:
        agent_info["extra"] = {"reasoning_effort": reasoning_effort}

    return {
        "schema_version": SCHEMA_VERSION,
        "session_id": session_id,
        "agent": agent_info,
        "steps": steps,
        "final_metrics": final_metrics,
    }


def validate_and_serialize_trajectory(traj_dict: dict[str, Any]) -> tuple[dict[str, Any], Any]:
    """Validate against Harbor's ``Trajectory`` Pydantic model when installed."""
    try:
        from harbor.models.trajectories import Trajectory

        traj_obj = Trajectory.model_validate(traj_dict)
        if hasattr(traj_obj, "to_json_dict"):
            return traj_obj.to_json_dict(), traj_obj
        return traj_obj.model_dump(mode="json", exclude_none=True), traj_obj
    except ImportError:
        return traj_dict, None


def populate_post_run_trajectory(
    logs_dir: Path,
    context: Any,
    *,
    source_dir: Path,
    model_name: str | None,
    reasoning_effort: str | None,
) -> Path | None:
    """Write ``logs_dir / 'trajectory.json'`` and populate ``AgentContext`` usage fields."""
    events_path = logs_dir / "roder-events.jsonl"
    version = resolve_roder_version(logs_dir, source_dir)
    traj_dict = build_atif_trajectory(
        events_path,
        agent_version=version,
        model_name=model_name,
        reasoning_effort=reasoning_effort,
    )
    if traj_dict is None:
        return None

    serialized, traj_obj = validate_and_serialize_trajectory(traj_dict)
    trajectory_path = logs_dir / "trajectory.json"
    trajectory_path.write_text(
        json.dumps(serialized, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )

    metrics = serialized.get("final_metrics") or {}
    if context is not None:
        if "total_prompt_tokens" in metrics:
            context.n_input_tokens = metrics["total_prompt_tokens"]
        if "total_cached_tokens" in metrics:
            context.n_cache_tokens = metrics["total_cached_tokens"]
        if "total_completion_tokens" in metrics:
            context.n_output_tokens = metrics["total_completion_tokens"]
        if traj_obj is not None:
            try:
                from harbor.utils.trajectory_utils import compute_model_usage

                context.model_usage = compute_model_usage(traj_obj) or None
            except ImportError:
                pass
    return trajectory_path


def backfill_job_trajectories(job_dirs: list[Path], *, source_dir: Path) -> tuple[int, int]:
    """Generate and validate ``agent/trajectory.json`` for every trial in ``job_dirs``."""
    converted = 0
    skipped = 0
    for job_dir in job_dirs:
        if not job_dir.is_dir():
            continue
        for trial_dir in sorted(p for p in job_dir.iterdir() if p.is_dir()):
            agent_dir = trial_dir / "agent"
            events_path = agent_dir / "roder-events.jsonl"
            if not events_path.exists() or events_path.stat().st_size == 0:
                skipped += 1
                continue
            model_name: str | None = None
            reasoning_effort: str | None = None
            summary_path = agent_dir / "roder-run-summary.json"
            if summary_path.exists():
                try:
                    summary = json.loads(summary_path.read_text(encoding="utf-8"))
                    if summary.get("provider") and summary.get("model"):
                        model_name = (
                            "auto"
                            if summary["provider"] == "auto"
                            else f"{summary['provider']}/{summary['model']}"
                        )
                    if summary.get("reasoning"):
                        reasoning_effort = str(summary["reasoning"])
                except (OSError, json.JSONDecodeError):
                    pass
            written = populate_post_run_trajectory(
                agent_dir,
                None,
                source_dir=source_dir,
                model_name=model_name,
                reasoning_effort=reasoning_effort,
            )
            if written is not None:
                converted += 1
            else:
                skipped += 1
    return converted, skipped


if __name__ == "__main__":
    repo_root = Path(__file__).resolve().parents[2]
    targets = [Path(arg) for arg in sys.argv[1:]]
    if not targets:
        raise SystemExit("Usage: python roder_atif_trajectory.py <job_dir> [more_job_dirs...]")
    ok_count, skip_count = backfill_job_trajectories(targets, source_dir=repo_root)
    print(f"Validated and wrote ATIF trajectory.json for {ok_count} trials (skipped {skip_count}).")
