#!/usr/bin/env python3
"""Interactive Claude CLI fixture. tmux and Roder remain real in the scenario."""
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

    def hook(event, **fields):
        payload = json.dumps({
            "hook_event_name": event, "session_id": session_id,
            "transcript_path": str(transcript), "cwd": str(Path.cwd()), **fields,
        }).encode()
        for rule in settings["hooks"][event]:
            for command in rule["hooks"]:
                subprocess.run(command["command"], input=payload, shell=True, check=True)

    info = ""
    if args.resume:
        info = "RESUMED " + json.loads(transcript.read_text())
    draft = ""
    busy_until = None
    bracketed = False
    alive = True
    dirty = True
    tty.setraw(sys.stdin.fileno())
    sys.stdout.write("\x1b[?2004h")
    hook("SessionStart")

    def resized(_signal, _frame):
        nonlocal dirty
        dirty = True

    signal.signal(signal.SIGWINCH, resized)
    while alive:
        if busy_until is not None and time.monotonic() >= busy_until:
            busy_until = None
            info = "FIXTURE_REPLY"
            transcript.write_text(json.dumps(info))
            hook("Stop", last_assistant_message=info)
            dirty = True
        if dirty:
            width = os.get_terminal_size().columns
            border = "─" * width
            status = "esc to interrupt" if busy_until else "? for shortcuts"
            print("\x1b[2J\x1b[H" + "\r\n".join([
                "Claude Code fixture " + args.permission_mode,
                "WORKSPACE " + str(Path.cwd()), info, border,
                "❯ " + draft.replace("\n", "↵"), border, status,
            ]), end="", flush=True)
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
            ch, data = data[0], data[1:]
            if bracketed:
                draft += ch
            elif ch == "\x1b":
                if busy_until:
                    busy_until, info = None, "FIXTURE_INTERRUPTED"
                else:
                    info = ""
            elif ch == "\r":
                prompt, draft = draft, ""
                if prompt == "/exit":
                    alive = False
                elif prompt == "/help":
                    info = "NATIVE_HELP_PICKER"
                elif prompt.startswith("literal"):
                    info = "LITERAL " + prompt.replace("\n", "↵")
                elif prompt:
                    hook("UserPromptSubmit", prompt=prompt)
                    busy_until = time.monotonic() + (20 if "cancel" in prompt else 0.55)
            elif ch == "\x7f":
                draft = draft[:-1]
            elif ch.isprintable():
                draft += ch
        dirty = True


if __name__ == "__main__":
    main()
