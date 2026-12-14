"""Check live and restored per-turn progress disclosures in Flash on macOS."""
import argparse
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import signal
import tempfile
import uuid

from gpui_long_history import seed, start, tree
from gpui_resume import act, call, key, until


def command(name, output):
    return dict(type="toolExecution", toolCallId=str(uuid.uuid4()), toolName="shell",
                input={"command": name}, output=output)


def update(text):
    return dict(type="agentMessage", phase="commentary", text=text)


TURNS = [
    ("Add push to talk for voice chat.", [
        update("I’ll check that the new shortcut builds."),
        command("cargo check", "Build succeeded."),
        update("I’ll check that releasing the key mutes the microphone."),
        command("cargo test", "Release and focus tests passed."),
    ], "Hold V to talk. Release it to mute.", 75),
    ("Does voice chat start muted?", [], "Yes, voice chat starts muted.", 2),
    ("Limit voice chat to nearby players.", [
        update("I’ll review the server changes for tracking nearby players."),
        command("git diff", "Player positions are available."),
        update("I’ll test players on either side of the distance limit."),
        command("make test", "Both distance checks passed."),
    ], "Players can hear each other within 18 metres.", 615),
]


def transcript(root, cli, turns):
    # Keep the mock thread's real metadata. Rebuild its disposable history index
    # from both logs, since completed items alone don't make a turn terminal.
    thread = seed(root, cli, 0, 0)
    for index in thread.glob("history.sqlite*"):
        index.unlink()
    now = datetime.now(timezone.utc) - timedelta(hours=1)
    seq = 0
    with (thread / "events.jsonl").open("w") as events, \
            (thread / "item_events.jsonl").open("w") as items:
        for prompt, progress, answer, seconds in turns:
            turn = str(uuid.uuid4())
            end = now + timedelta(seconds=seconds)
            for kind, name, when in [("turn.started", "TurnStarted", now),
                                     ("turn.completed", "TurnCompleted", end)]:
                seq += 1
                fields = dict(turn_id=turn, thread_id=thread.name, timestamp=when.isoformat())
                record = dict(seq=seq, event_id=str(uuid.uuid4()), source="Core", kind=kind,
                              event={name: fields}, **fields)
                events.write(json.dumps(record) + "\n")
            rows = [dict(type="userMessage", text=prompt), *progress,
                    dict(type="agentMessage", phase="final_answer", text=answer)]
            for offset, item in enumerate(rows):
                seq += 1
                timestamp = now + timedelta(seconds=offset)
                row = dict(id=str(uuid.uuid4()), status="completed", **item)
                record = dict(seq=seq, eventId=str(uuid.uuid4()), threadId=thread.name,
                              turnId=turn, timestamp=timestamp.isoformat(),
                              event=dict(type="itemCompleted", item=row))
                items.write(json.dumps(record) + "\n")
            now = end + timedelta(seconds=15)
    return thread


def check(win, *expanded):
    def ready():
        view = tree(win)
        if (view.count('AXButton "Show all progress"') == 2 - len(expanded)
                and view.count('AXButton "Hide progress"') == len(expanded)
                and TURNS[-1][2] in view):
            return view

    view = until(ready, f"expanded turns {expanded}")
    for i, (prompt, progress, answer, _) in enumerate(TURNS):
        assert prompt in view and answer in view, view
        for item in progress:
            if item["type"] == "agentMessage":
                label = item["text"]
            else:
                label = f'AXButton "Ran {item["input"]["command"]}"'
            assert (label in view) == (i in expanded), (label, view)


def check_live(win, seeded):
    # The local mock pauses for a real tool response before its final answer.
    prompt = "FAKE_REQUEST_USER_INPUT"
    answer = 'AXStaticText "hello from roder"'
    tool = 'AXButton "Request User Input'
    show = 'AXButton "Show all progress"'
    hide = 'AXButton "Hide progress"'
    key(win, "super+t")
    until(lambda: show not in tree(win), "fresh thread")
    act(win, "Message", "type_text", text=prompt, delay_ms=10)
    key(win, "Return")
    act(win, "fix-first", "click")

    def running():
        view = tree(win)
        assert show not in view and hide not in view and answer not in view, view
        return tool in view and 'AXButton "Queue"' in view

    until(running, "visible tool while the answer is pending")
    until(lambda: show in tree(win), "automatic fold after completion")
    view = tree(win)
    assert prompt in view and answer in view and tool not in view, view
    assert "user input requested" not in view and "user input resolved" not in view, view
    act(win, "Show all progress", "click")
    until(lambda: tool in tree(win), "live turn's tool restored")
    act(win, "Hide progress", "click")
    until(lambda: show in tree(win), "live turn folded again")
    # Confirm a separate, timed turn actually ran through the daemon.
    log, = [path for path in seeded.parent.glob("*/events.jsonl") if path.parent != seeded]
    events = [json.loads(line) for line in log.read_text().splitlines()]
    start, = [event for event in events if event["kind"] == "turn.started"]
    end, = [event for event in events if event["kind"] == "turn.completed"]
    assert start["turn_id"] == end["turn_id"]
    elapsed = datetime.fromisoformat(end["timestamp"]) - datetime.fromisoformat(start["timestamp"])
    assert elapsed >= timedelta(seconds=2), elapsed


def check_long_turn(win):
    # The input is well outside the first page, even after normal prefetch.
    def folded():
        view = tree(win)
        return ('AXButton "Show all progress"' in view and "Long prompt" in view
                and "Final report" in view and "Progress step" not in view)

    until(folded, "automatically fold a turn spanning multiple history pages")
    act(win, "Show all progress", "click")
    until(lambda: "Progress step 0" in tree(win), "first step of long turn")
    key(win, "super+End")
    until(lambda: "Progress step 1199" in tree(win), "last step of long turn")
    key(win, "super+Home")
    act(win, "Hide progress", "click")
    until(folded, "collapse long turn after jumping back to its prompt")
    print("Passed 1,200 progress updates with keyboard jumps and automatic paging.")


def run(binary, cli, root, evidence, long_turn):
    config = root / "config"
    os.environ["RODER_DATA_DIR"] = str(config)
    os.environ["RODER_FLASH_BACKGROUND"] = "1"
    turns = TURNS
    if long_turn:
        turns = [("Long prompt", [update(f"Progress step {i}") for i in range(1200)],
                  "Final report", 1600)]
    thread = transcript(root, cli, turns)
    os.environ["RODER_MOCK_RESPONSE_DELAY_MS"] = "2000"
    proc, win = start(binary, root, thread)

    def capture(name):
        if evidence:
            evidence.mkdir(parents=True, exist_ok=True)
            call("get_window_state", **win, include_accessibility_tree=False,
                 screenshot_out_file=str(evidence / name))

    try:
        until(lambda: "AXWindow" in tree(win), "native Flash window")
        call("set_window_frame", **win, x=16, y=50, width=920, height=840)
        if long_turn:
            return check_long_turn(win)
        check(win)
        view = tree(win)
        assert "Worked for 10m 15s" in view and "Worked for 1m 15s" in view, view
        capture("progress-collapsed.png")
        # Each click selects the first disclosure with the given label.
        act(win, "Show all progress", "click")
        check(win, 0)
        act(win, "Show all progress", "click")
        check(win, 0, 2)
        act(win, "Hide progress", "click")
        check(win, 2)
        capture("progress-expanded.png")
        act(win, "Ran make test", "click")
        until(lambda: "Both distance checks passed." in tree(win), "nested command output")
        act(win, "Hide progress", "click")
        check(win)
        assert "Both distance checks passed." not in tree(win)
        check_live(win, thread)
        print("Passed live and restored progress, independent disclosures, direct answers and nested tools.")
    finally:
        proc.terminate()
        proc.wait(timeout=15)
        call("end_session", session=win["session"])
        for endpoint in config.glob("desktop/*/*/endpoint.json"):
            os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
            until(lambda: not endpoint.exists(), "daemon shutdown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--evidence", type=Path)
    args = parser.parse_args()
    cli = args.cli or args.binary.with_name("roder")
    for long_turn in (False, True):
        with tempfile.TemporaryDirectory(prefix="flash-progress-") as tmp:
            run(args.binary.resolve(), cli.resolve(), Path(tmp).resolve(), args.evidence, long_turn)
