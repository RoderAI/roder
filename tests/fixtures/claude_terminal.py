#!/usr/bin/env python3
"""A Claude CLI fixture that emits real PTY bytes and runs Roder's native hooks."""
import argparse
import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
import time
import tty


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", required=True)
    parser.add_argument("--permission-mode", required=True)
    session = parser.add_mutually_exclusive_group(required=True)
    session.add_argument("--session-id")
    session.add_argument("--resume")
    parser.add_argument("--settings", required=True)
    args = parser.parse_args()
    session_id = args.resume or args.session_id
    transcript = Path.cwd() / f"{session_id}.fixture.json"
    settings = json.loads(args.settings)
    state = Path(os.environ["RODER_CLAUDE_TERMINAL_STATE"])
    (state / "fixture.pid").write_text(str(os.getpid()))

    def hook(event, **fields):
        payload = json.dumps({
            "hook_event_name": event, "session_id": session_id,
            "transcript_path": str(transcript), "cwd": str(Path.cwd()), **fields,
        }).encode()
        answer = {}
        for rule in settings["hooks"][event]:
            if rule.get("matcher") not in (None, fields.get("tool_name")):
                continue
            for command in rule["hooks"]:
                proc = subprocess.run(command["command"], input=payload, shell=True, check=True, capture_output=True)
                if proc.stdout:
                    answer.update(json.loads(proc.stdout)["hookSpecificOutput"])
        return answer

    info = "RESUMED" if args.resume else ""
    draft = ""
    prompt_suggestions = os.environ.get("CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION") != "false"
    busy_until = None
    bracketed = False
    trusted = bool(args.resume)
    trust_chosen = False
    trust_moves = 0
    menu = None
    dirty = True
    tty.setraw(sys.stdin.fileno())
    sys.stdout.write("\x1b[?2004h")
    hook("SessionStart")

    def resized(_signal, _frame):
        nonlocal dirty
        dirty = True

    signal.signal(signal.SIGWINCH, resized)

    def usage(request, input_tokens, output_tokens, cache_read, cache_write):
        record = {"type": "assistant", "isSidechain": False, "message": {
            "id": request, "usage": {
                "input_tokens": input_tokens, "output_tokens": output_tokens,
                "cache_read_input_tokens": cache_read, "cache_creation_input_tokens": cache_write,
            },
        }}
        with transcript.open("a") as file:
            file.write(json.dumps(record) + "\n")

    def run_prompt(prompt):
        nonlocal busy_until
        hook("UserPromptSubmit", prompt=prompt)
        if "cancel" in prompt:
            busy_until = time.monotonic() + 50
            return
        hook("MessageDisplay", message_id="fixture-reply", index=0, delta="Fixture first line.\n", final=False)
        tool = {"tool_name": "Read", "tool_use_id": "fixture-read", "tool_input": {"file_path": "sample.txt"}}
        usage("fixture-read", 8, 3, 6, 2)
        hook("PreToolUse", **tool)
        if "approval" in prompt:
            decision = hook("PermissionRequest", tool_name=tool["tool_name"], tool_input=tool["tool_input"])
            assert decision["decision"]["behavior"] == "allow"
        hook("PostToolUse", **tool, tool_response="sample file contents")
        if "question" in prompt:
            question = "Which color?"
            result = hook("PreToolUse", tool_name="AskUserQuestion", tool_use_id="fixture-question", tool_input={
                "questions": [{"question": question, "options": [{"label": "Blue"}, {"label": "Green"}]}],
            })
            assert result["updatedInput"]["answers"][question] == "Blue"
            hook("PostToolUse", tool_name="AskUserQuestion", tool_use_id="fixture-question", tool_response="Blue")
        busy_until = time.monotonic() + 0.75

    while True:
        if busy_until is not None and time.monotonic() >= busy_until:
            busy_until = None
            info = "FIXTURE_REPLY"
            usage("fixture-answer", 10, 5, 7, 0)
            usage("fixture-answer", 10, 5, 7, 0)
            hook("MessageDisplay", message_id="fixture-reply", index=1, delta=info, final=True)
            hook("Stop", last_assistant_message="Fixture first line.\n" + info)
            dirty = True
        if dirty:
            width = os.get_terminal_size().columns
            border = "─" * width
            status = "esc to interrupt" if busy_until else "? for shortcuts"
            if menu:
                lines = ["Claude Code fixture", "▔" * width, menu]
                if menu == "Background":
                    lines.append("❯ Earlier in this session (1)")
                elif menu == "Earlier in this session":
                    lines.append("Finished fixture subagent")
                lines.append("Esc to close")
            elif trusted:
                composer = draft.replace("\n", "↵")
                if prompt_suggestions and not draft and busy_until is None:
                    composer = '\x1b[2mTry "fix lint errors"\x1b[0m'
                lines = [
                    "Claude Code fixture " + args.permission_mode,
                    "WORKSPACE " + str(Path.cwd()), info,
                    "✻ Combobulating… (thinking)" if busy_until else "",
                    border,
                    "❯ " + composer, border, status,
                ]
            else:
                lines = [
                    "Accessing workspace:", str(Path.cwd()),
                    "  No, exit" if trust_chosen else "❯ No, exit",
                    "❯ Yes, I trust this folder" if trust_chosen else "  Yes, I trust this folder",
                ]
            print("\x1b[2J\x1b[H" + "\r\n".join(lines), end="", flush=True)
            dirty = False
        readable, _, _ = select.select([sys.stdin], [], [], 0.05)
        if not readable:
            continue
        data = os.read(sys.stdin.fileno(), 65536).decode()
        if not data:
            break
        while data:
            if data.startswith("\x1b[200~"):
                bracketed, data = True, data[6:]
                continue
            if data.startswith("\x1b[201~"):
                bracketed, data = False, data[6:]
                continue
            if not trusted and data.startswith("\x1b[B"):
                trust_moves += 1
                trust_chosen, data = trust_moves >= 2, data[3:]
                continue
            ch, data = data[0], data[1:]
            if not trusted:
                if ch == "\r" and trust_chosen:
                    trusted = True
                elif ch == "\x1b" or ch == "\r":
                    return
            elif bracketed:
                draft += ch
            elif ch == "\x1b":
                if menu:
                    menu = None
                elif busy_until:
                    busy_until, info = None, "FIXTURE_INTERRUPTED"
            elif ch == "\r":
                if menu == "Background":
                    menu = "Earlier in this session"
                    continue
                prompt, draft = draft, ""
                if prompt == "/exit":
                    return
                if prompt == "/help":
                    info = "NATIVE_HELP_PICKER"
                elif prompt == "/workflows":
                    menu = "Dynamic workflows"
                elif prompt == "/tasks":
                    menu = "Background"
                elif prompt:
                    run_prompt(prompt)
            elif ch == "\x7f":
                draft = draft[:-1]
            elif ch.isprintable():
                draft += ch
        dirty = True


if __name__ == "__main__":
    main()
