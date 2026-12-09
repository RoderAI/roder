"""Metrics from one run's isolated Roder data dir (threads/*/events.jsonl)
and the `roder exec --json` stdout files.

Usage (ad hoc): python3 -I extract.py DATA_DIR [EXEC_STDOUT.jsonl ...]
Prints aggregate numbers only, never message or tool content.
"""

import collections
import json
import pathlib
import re
import statistics
import sys

_WALL = re.compile(r"^Wall time: ([0-9.]+) seconds", re.M)
_USAGE_SKIP = {"cache_hit_rate", "service_tier"}


def _events(path):
    with open(path, errors="replace") as fh:
        for line in fh:
            try:
                env = json.loads(line)
            except ValueError:
                continue
            ev = env.get("event")
            if isinstance(ev, dict) and ev:
                kind, body = next(iter(ev.items()))
                yield env, kind, body if isinstance(body, dict) else {}


def _is_empty_input(args):
    for key in ("chars", "input"):
        value = args.get(key)
        if value not in (None, "", []):
            return False
    return True


def _thread_metrics(path):
    """Per-thread pass: inference calls with their final usage, tool calls,
    tool results and lifecycle events."""
    calls = []  # {"turn": id, "usage": {...}}
    current = None
    turns = []  # turn ids in TurnStarted order
    out = collections.Counter()
    tools = collections.Counter()
    hosted = collections.Counter()
    yields = []
    result_chars = []
    wall_total = 0.0
    finish = collections.Counter()
    compactions = []  # one dict per ContextCompactionRecorded, in order
    skips = collections.Counter()
    thresholds = set()
    streak = 0
    for env, kind, body in _events(path):
        if kind == "TurnStarted":
            turns.append(env.get("turn_id") or body.get("turn_id"))
        elif kind == "TurnCompleted":
            out["turns_completed"] += 1
            finish[str(body.get("finish_reason"))] += 1
        elif kind == "InferenceStarted":
            current = {"turn": env.get("turn_id") or body.get("turn_id"), "usage": None}
            calls.append(current)
        elif kind == "InferenceEventReceived":
            inner = body.get("event") or {}
            if "Usage" in inner:
                if current is None:  # usage without a start: count it on its own
                    current = {"turn": env.get("turn_id"), "usage": None}
                    calls.append(current)
                current["usage"] = inner["Usage"]  # streams repeat usage; keep the last
            elif "HostedToolCallCompleted" in inner:
                hosted[str((inner["HostedToolCallCompleted"] or {}).get("name"))] += 1
        elif kind == "TranscriptItemAppended":
            item = body.get("item")
            if not isinstance(item, dict):
                continue
            if "UserMessage" in item:
                blob = json.dumps(item["UserMessage"])
                # Round 2+ notice, or base's prescriptive continuation prompt.
                if "[tool failures]" in blob or "Verify the task is fully complete." in blob:
                    out["failure_notice_messages"] += 1
            if "ToolCall" in item:
                call = item["ToolCall"] or {}
                name = call.get("name") or "?"
                tools[name] += 1
                try:
                    args = json.loads(call.get("arguments") or "{}")
                except ValueError:
                    args = {}
                if not isinstance(args, dict):
                    args = {}
                if name == "write_stdin":
                    out["write_stdin_empty_polls" if _is_empty_input(args) else "write_stdin_with_input"] += 1
                elif name == "unified_exec" and args.get("session_id") is not None:
                    out["unified_exec_empty_polls" if _is_empty_input(args) else "unified_exec_with_input"] += 1
                if name in ("exec_command", "write_stdin", "unified_exec"):
                    if isinstance(args.get("yield_time_ms"), (int, float)):
                        yields.append(args["yield_time_ms"])
                if name == "shell" and isinstance(args.get("timeout_ms"), (int, float)):
                    out["shell_timeout_ms_sum"] += args["timeout_ms"]
            elif "ToolResult" in item:
                res = item["ToolResult"] or {}
                text = res.get("result") or ""
                if not isinstance(text, str):
                    text = json.dumps(text)
                result_chars.append(len(text))
                if res.get("is_error"):
                    out["tool_errors"] += 1
                    streak += 1
                    out["max_consecutive_tool_errors"] = max(out["max_consecutive_tool_errors"], streak)
                else:
                    streak = 0
                if compactions:
                    out["post_compaction_tool_results"] += 1
                    out["post_compaction_tool_errors"] += bool(res.get("is_error"))
                if "\nStatus: running" in text or text.startswith("Status: running"):
                    out["results_still_running"] += 1
                if re.search(r"^Timeout:", text, re.M) or "timed out" in text[:400].lower():
                    out["results_timeout"] += 1
                for match in _WALL.finditer(text[:300]):
                    wall_total += float(match.group(1))
        elif kind == "ContextCompactionRecorded":
            out["compactions"] += 1
            compactions.append({
                "turn_id": env.get("turn_id") or body.get("turn_id"),
                "calls_before": len(calls),
                "strategy": body.get("strategy"),
                "estimated_tokens_before": body.get("original_estimated_tokens"),
                "estimated_tokens_after": body.get("compacted_estimated_tokens"),
                "items_before": body.get("original_item_count"),
                "items_after": body.get("compacted_item_count"),
                "duration_ms": body.get("duration_ms"),
            })
        elif kind == "ContextCompactionSkipped":
            skips[str(body.get("reason"))] += 1
            if body.get("threshold") is not None:
                thresholds.add(body["threshold"])
        elif kind == "ReliabilityRetryRecorded":
            out["retries"] += 1
        elif kind == "ReliabilityLimitRecorded":
            out["reliability_limits"] += 1
            if str(body.get("decision")) in ("RequestContinuation", "request_continuation"):
                out["failure_continuations"] += 1
    return {
        "calls": calls,
        "turns": turns,
        "counts": out,
        "tools": tools,
        "hosted": hosted,
        "yields": yields,
        "result_chars": result_chars,
        "tool_wall_s": wall_total,
        "finish": finish,
        "compactions": compactions,
        "skips": skips,
        "thresholds": thresholds,
    }


def _compaction_events(tid, m, main_thread_id):
    """One row per compaction: where it happened and the provider-reported
    prompt size of the model calls on either side of it."""
    rows = []
    calls = m["calls"]
    for c in m["compactions"]:
        index = c["calls_before"]
        before = (calls[index - 1]["usage"] or {}).get("prompt_tokens") if 0 < index <= len(calls) else None
        after = (calls[index]["usage"] or {}).get("prompt_tokens") if index < len(calls) else None
        row = {k: v for k, v in c.items() if k != "turn_id"}
        row.update({
            "main_thread": tid == main_thread_id,
            "turn": m["turns"].index(c["turn_id"]) + 1 if c["turn_id"] in m["turns"] else None,
            "prompt_tokens_before": before,
            "prompt_tokens_after": after,
        })
        rows.append(row)
    return rows


def _usage_sum(calls):
    total = collections.Counter()
    for call in calls:
        for key, value in (call["usage"] or {}).items():
            if key not in _USAGE_SKIP and isinstance(value, (int, float)):
                total[key] += value
    return total


def exec_json_usage(stdout_paths):
    """Sum `turn.completed` usage across the exec JSONL stdout files."""
    total = collections.Counter()
    thread_ids = []
    turns = 0
    for path in stdout_paths:
        path = pathlib.Path(path)
        if not path.is_file():
            continue
        for line in path.read_text(errors="replace").splitlines():
            try:
                ev = json.loads(line)
            except ValueError:
                continue
            if ev.get("type") == "thread.started":
                thread_ids.append(ev.get("thread_id"))
            elif ev.get("type") == "turn.completed":
                turns += 1
                for key, value in (ev.get("usage") or {}).items():
                    if key != "cache_hit_rate" and isinstance(value, (int, float)):
                        total[key] += value
    return {"turns_completed": turns, "thread_ids": thread_ids, "usage": dict(total)}


def extract(data_dir, main_thread_id=None):
    """Aggregate metrics over every thread in the run's data dir (subagents
    included), plus a per-turn breakdown of the main thread."""
    threads_dir = pathlib.Path(data_dir) / "threads"
    paths = sorted(threads_dir.glob("*/events.jsonl")) if threads_dir.is_dir() else []
    per_thread = {p.parent.name: _thread_metrics(p) for p in paths}

    calls = [c for m in per_thread.values() for c in m["calls"]]
    usage = _usage_sum(calls)
    counts = collections.Counter()
    tools = collections.Counter()
    hosted = collections.Counter()
    finish = collections.Counter()
    yields, result_chars, tool_wall = [], [], 0.0
    for m in per_thread.values():
        counts.update(m["counts"])
        tools.update(m["tools"])
        hosted.update(m["hosted"])
        finish.update(m["finish"])
        yields += m["yields"]
        result_chars += m["result_chars"]
        tool_wall += m["tool_wall_s"]

    prompt = usage.get("prompt_tokens", 0)
    cached = usage.get("cached_prompt_tokens", 0)
    prompts = [(c["usage"] or {}).get("prompt_tokens", 0) for c in calls]
    metrics = {
        "threads": len(per_thread),
        "model_calls": len(calls),
        "model_calls_without_usage": sum(1 for c in calls if not c["usage"]),
        "input_tokens": prompt,
        "cached_input_tokens": cached,
        "uncached_input_tokens": prompt - cached,
        "cache_share": round(cached / prompt, 4) if prompt else None,
        "output_tokens": usage.get("completion_tokens", 0),
        "usage_extra": {k: v for k, v in usage.items() if k not in ("prompt_tokens", "cached_prompt_tokens", "completion_tokens", "total_tokens")},
        "peak_prompt_tokens": max(prompts) if prompts else 0,
        "tool_calls": sum(tools.values()),
        "tool_calls_by_name": dict(tools.most_common()),
        "hosted_tool_calls": dict(hosted),
        "exec_command_calls": tools.get("exec_command", 0),
        "shell_calls": tools.get("shell", 0),
        "write_stdin_calls": tools.get("write_stdin", 0),
        "write_stdin_empty_polls": counts.get("write_stdin_empty_polls", 0),
        "unified_exec_empty_polls": counts.get("unified_exec_empty_polls", 0),
        "poll_calls": counts.get("write_stdin_empty_polls", 0) + counts.get("unified_exec_empty_polls", 0),
        "results_still_running": counts.get("results_still_running", 0),
        "results_timeout": counts.get("results_timeout", 0),
        "yield_time_ms_median": statistics.median(yields) if yields else None,
        "tool_reported_wall_s": round(tool_wall, 3),
        "tool_result_chars_total": sum(result_chars),
        "tool_result_chars_max": max(result_chars) if result_chars else 0,
        "compactions": counts.get("compactions", 0),
        "compaction_events": [row for tid, m in per_thread.items() for row in _compaction_events(tid, m, main_thread_id)],
        "compaction_skips": dict(sum((m["skips"] for m in per_thread.values()), collections.Counter())),
        "compaction_thresholds_seen": sorted(set().union(*[m["thresholds"] for m in per_thread.values()])),
        "post_compaction_tool_results": counts.get("post_compaction_tool_results", 0),
        "post_compaction_tool_errors": counts.get("post_compaction_tool_errors", 0),
        "max_consecutive_tool_errors": max([m["counts"].get("max_consecutive_tool_errors", 0) for m in per_thread.values()], default=0),
        "retries": counts.get("retries", 0),
        "reliability_limits": counts.get("reliability_limits", 0),
        "failure_continuations": counts.get("failure_continuations", 0),
        "failure_notice_messages": counts.get("failure_notice_messages", 0),
        "tool_errors": counts.get("tool_errors", 0),
        "turns_completed_events": counts.get("turns_completed", 0),
        "finish_reasons": dict(finish),
    }

    metrics["calls"] = [
        {"main_thread": tid == main_thread_id, "turn": m["turns"].index(c["turn"]) + 1 if c["turn"] in m["turns"] else None,
         "prompt_tokens": (c["usage"] or {}).get("prompt_tokens"),
         "cached_prompt_tokens": (c["usage"] or {}).get("cached_prompt_tokens"),
         "completion_tokens": (c["usage"] or {}).get("completion_tokens")}
        for tid, m in per_thread.items() for c in m["calls"]
    ]

    main = per_thread.get(main_thread_id) if main_thread_id else None
    if main is not None:
        per_turn = []
        for index, turn in enumerate(main["turns"], start=1):
            tcalls = [c for c in main["calls"] if c["turn"] == turn]
            tusage = _usage_sum(tcalls)
            first = (tcalls[0]["usage"] or {}) if tcalls else {}
            fp = first.get("prompt_tokens", 0)
            per_turn.append({
                "turn": index,
                "model_calls": len(tcalls),
                "input_tokens": tusage.get("prompt_tokens", 0),
                "cached_input_tokens": tusage.get("cached_prompt_tokens", 0),
                "output_tokens": tusage.get("completion_tokens", 0),
                "first_call_prompt_tokens": fp,
                "first_call_cached_tokens": first.get("cached_prompt_tokens", 0),
                "first_call_cache_share": round(first.get("cached_prompt_tokens", 0) / fp, 4) if fp else None,
            })
        metrics["per_turn"] = per_turn
    return metrics


if __name__ == "__main__":
    result = extract(sys.argv[1])
    if len(sys.argv) > 2:
        result["exec_json"] = exec_json_usage(sys.argv[2:])
    print(json.dumps(result, indent=1))
