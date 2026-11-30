#!/usr/bin/env python3
import json
import os
import sys

assert os.path.isfile("workspace-marker")
assert sys.argv[1:3] == ["--mode", "rpc"]
initial = {"provider": "example", "id": "initial", "name": "Example", "reasoning": False,
           "contextWindow":32768}
thinking = {"provider":"example", "id":"reasoning", "name":"Reasoning", "reasoning":True,
            "contextWindow":196608,
            "thinkingLevelMap":{"minimal":None,"xhigh":"extra","max":"maximum"}}
model = initial
level = "off"
session_id = os.path.basename(os.getcwd()) if os.path.basename(os.getcwd()).startswith("model-thread-") else "pi-test"
if sys.argv[3:] == ["--no-session"]:
    session_id = "pi-ephemeral"
session_file = None
session_name = None
session_entries = []
queued = []
follow_ups = []
streaming = False
compacted = False
exports = 0
steering_mode = "one-at-a-time"
follow_up_mode = "one-at-a-time"
auto_compaction = True
if sys.argv[3:4] == ["--session"]:
    session_file = sys.argv[4]
    with open(session_file) as file:
        header = json.loads(file.readline())
        session_id = header["id"]
        if session_id.startswith("branch-") or session_id == "rename-session":
            session_entries = [json.loads(line) for line in file]
            session_name = next((entry.get("name") for entry in reversed(session_entries)
                                 if entry["type"] == "session_info"), None)
    with open("resumed", "a") as file:
        file.write(session_id + "\n")

def emit(type, **fields):
    print(json.dumps({"type": type, **fields}), flush=True)

def dialog(method, id, **fields):
    emit("extension_ui_request", method=method, id=id, **fields)
    response = json.loads(sys.stdin.readline())
    assert response.pop("type") == "extension_ui_response", response
    assert response.pop("id") == id, response
    return response

for line in sys.stdin:
    command = json.loads(line)
    kind = command["type"]
    result = None
    if kind == "get_state":
        result = {"sessionId":session_id, "model":model, "thinkingLevel":level,
                  "sessionFile":session_file, "messageCount":len(session_entries), "isStreaming":streaming,
                  "sessionName":session_name,"steeringMode":steering_mode,"followUpMode":follow_up_mode,
                  "autoCompactionEnabled":auto_compaction}
    elif kind == "set_auto_compaction":
        assert not streaming and type(command["enabled"]) is bool, command
        auto_compaction = command["enabled"]
    elif kind == "set_auto_retry":
        assert not streaming and type(command["enabled"]) is bool, command
    elif kind in ("set_steering_mode", "set_follow_up_mode"):
        assert not streaming, command
        assert command["mode"] in ("all", "one-at-a-time"), command
        if kind == "set_steering_mode":
            steering_mode = command["mode"]
        else:
            follow_up_mode = command["mode"]
    elif kind == "set_session_name":
        assert session_id == "rename-session" and not streaming, command
        assert command["name"] == "Release planning", command
        session_name = command["name"]
        renamed = {"type":"session_info","id":"renamed","parentId":session_entries[-1]["id"],"name":session_name}
        session_entries.append(renamed)
        with open(session_file, "a") as file:
            file.write(json.dumps(renamed) + "\n")
        emit("session_info_changed", name=session_name)
    elif kind == "get_session_stats":
        assert not streaming, command
        result = {
            "sessionId":session_id, "sessionFile":"/private/session.jsonl",
            "userMessages":5, "assistantMessages":8, "toolCalls":7, "toolResults":7,
            "totalMessages":20, "tokens":{"input":50000,"output":10000,"cacheRead":40000,
                                           "cacheWrite":5000,"total":105000},
            "cost":0.45,
            "contextUsage":{"tokens":None if compacted else 60000,
                            "contextWindow":200000,"percent":None if compacted else 30},
        }
    elif kind == "export_html":
        assert not streaming, command
        path = command["outputPath"]
        assert os.path.isabs(path) and os.path.basename(path) == "session.html", command
        exports += 1
        with open(path, "wb") as file:
            file.write(b"<!doctype html><title>Pi export</title>" if exports != 2 else b"x" * (4 * 1024 * 1024 + 1))
        result = {"path":path if exports != 3 else "/unrelated.html"}
    elif kind == "get_entries":
        assert not streaming, command
        entries = [
            {"id":"root","parentId":None,"type":"message","message":{"role":"user","content":"not in the tree"}},
            {"id":"left","parentId":"root","type":"message","message":{"role":"assistant","content":[{"type":"thinking","thinking":"private trace","thinkingSignature":"do not forward"}]}},
            {"id":"right","parentId":"root","type":"message","message":{"role":"user","content":"active branch"}},
            {"id":"add-label","parentId":"right","type":"label","targetId":"left","label":"checkpoint"},
            {"id":"drop-label","parentId":"add-label","type":"label","targetId":"left"},
        ]
        cursor = command.get("since")
        if cursor is not None:
            index = next((i for i, item in enumerate(entries) if item["id"] == cursor), None)
            if index is None:
                emit("response", command=kind, id=command["id"], success=False, error="unknown entry")
                continue
            entries = entries[index+1:]
        result = {"entries":entries, "leafId":"drop-label"}
    elif kind == "get_fork_messages":
        assert session_id == "branch-source" and not streaming, command
        result = {"messages":[{"entryId":"first","text":"first prompt"},
                              {"entryId":"second","text":"second prompt"}]}
    elif kind in ("clone", "fork"):
        assert session_id == "branch-source", command
        parent_session = session_file
        fork = kind == "fork"
        entry = command.get("entryId")
        if fork and entry not in ("first", "second"):
            emit("response", command=kind, id=command["id"], success=False, error="invalid branch entry")
            continue
        with open(session_file) as file:
            header, *entries = [json.loads(line) for line in file]
        session_id = "branch-clone" if not fork else "branch-" + entry
        result = {"cancelled":False}
        if fork:
            index = next(i for i, saved in enumerate(entries) if saved["id"] == entry)
            content = entries[index]["message"]["content"]
            result["text"] = content if isinstance(content, str) else "\n".join(
                block["text"] for block in content if block["type"] == "text")
            entries = entries[:index]
        session_entries = entries
        session_file = os.path.join(os.path.dirname(session_file), session_id + ".jsonl")
        if entries:
            header["id"] = session_id
            header["parentSession"] = parent_session
            with open(session_file, "w") as file:
                for saved in [header] + entries:
                    file.write(json.dumps(saved) + "\n")
    elif kind == "get_available_models":
        result = {"models":[initial, thinking]}
    elif kind == "set_model":
        assert not streaming, command
        assert command["provider"] == "example", command
        model = {"initial":initial, "reasoning":thinking}[command["modelId"]]
        if model == initial:
            level = "off"
        result = model
    elif kind == "set_thinking_level":
        assert not streaming, command
        level = command["level"] if model == thinking else "off"
    elif kind == "get_commands":
        result = {"commands":[
            {"name":"dialogs", "source":"extension", "description":"Ask for input"},
            {"name":"pi-check", "source":"prompt", "description":"Check the workspace"},
            {"name":"skill:pi-check", "source":"skill"},
            {"name":"not a command", "source":"skill"}
        ]}
    elif kind == "prompt":
        assert command["message"] in ("stream", "wait", "look", "exhausted", "skipped compaction", "/dialogs", "/timed-dialogs", "/clear-name", "/ui", "/switch-model", "disconnect", "retry-delay", "ephemeral-transcript-fixture"), command
        result = {"disposition":"started"}
        if session_id == "model-thread-first":
            assert model == thinking and level == "xhigh", (model, level)
        if session_id == "model-thread-second":
            assert model == initial and level == "off", (model, level)
        streaming = command["message"] in ("wait", "retry-delay")
        if streaming:
            emit("message_start", message={"role":"user","content":command["message"]})
        if command["message"] == "retry-delay":
            emit("message_end", message={"role":"assistant","stopReason":"error","errorMessage":"transient"})
            emit("auto_retry_start", attempt=1, maxAttempts=3, delayMs=60000, errorMessage="transient")
        if command["message"] == "disconnect":
            emit("response", command=kind, id=command["id"], success=True, data=result)
            emit("message_update", assistantMessageEvent={"type":"text_delta","delta":"Partial reply"})
            emit("tool_execution_start", toolCallId="open-tool", toolName="read", args={"path":"README.md"})
            emit("extension_ui_request", method="confirm", id="disconnected-dialog", title="Pending")
            sys.exit(42)
        if command["message"] == "/clear-name":
            emit("session_info_changed")
            result = {"disposition":"handled"}
        if command["message"] == "/switch-model":
            model = thinking
            level = "max"
            emit("thinking_level_changed", level=level)
            result = {"disposition":"handled"}
        if command["message"] == "/ui":
            emit("extension_ui_request", method="notify", id="notice", message="Pi extension notice", notifyType="warning")
            emit("extension_ui_request", method="setStatus", id="status", statusKey="test", statusText="working")
            emit("extension_ui_request", method="setWidget", id="widget", widgetKey="test", widgetLines=["first", "second"], widgetPlacement="belowEditor")
            emit("extension_ui_request", method="setTitle", id="title", title="Test title")
            emit("extension_ui_request", method="set_editor_text", id="editor-text", text="unsent draft")
            emit("extension_ui_request", method="setStatus", id="status-clear", statusKey="test")
            emit("extension_ui_request", method="setWidget", id="widget-clear", widgetKey="test")
            result = {"disposition":"handled"}
        if command["message"] == "/dialogs":
            assert dialog("select", "select", title="Pick", options=["A", "B"]) == {"value":"B"}
            assert dialog("confirm", "confirm", title="Confirm", message="Are you sure?") == {"confirmed":False}
            assert dialog("input", "input", title="Name", placeholder="name") == {"cancelled":True}
            assert dialog("editor", "editor", title="Edit", prefill="a\nb") == {"value":"a\nB"}
            result = {"disposition":"handled"}
        if command["message"] == "/timed-dialogs":
            emit("extension_ui_request", method="confirm", id="timed", title="Expires", timeout=150)
            assert dialog("input", "next", title="Next question") == {"value":"answer"}
            result = {"disposition":"handled"}
        if command["message"] == "look":
            assert command["images"] == [{"type":"image","data":"aW1hZ2U=","mimeType":"image/png"}], command
        if command["message"] == "exhausted":
            emit("message_end", message={"role":"assistant","stopReason":"error","errorMessage":"transient"})
            emit("agent_end", willRetry=True)
            emit("auto_retry_start", attempt=1, maxAttempts=1, delayMs=10, errorMessage="transient")
            emit("message_end", message={"role":"assistant","stopReason":"error","errorMessage":"provider error"})
            emit("auto_retry_end", attempt=1, success=False, finalError="retry budget exhausted")
            emit("agent_settled", aborted=False)
        if command["message"] == "skipped compaction":
            emit("compaction_start", reason="threshold")
            emit("compaction_end", reason="threshold", aborted=True, willRetry=False)
            emit("message_update", assistantMessageEvent={"type":"text_delta","delta":"Continued"})
            emit("agent_settled", aborted=False)
        if command["message"] in ("stream", "look", "ephemeral-transcript-fixture"):
            if command["message"] == "stream":
                emit("session_info_changed", name="Current Pi session")
                emit("compaction_start", reason="threshold")
                emit("compaction_end", reason="threshold", result={
                    "summary":"earlier context", "tokensBefore":1200, "estimatedTokensAfter":300,
                    "usage":{"input":55,"output":8,"totalTokens":63}
                }, aborted=False, willRetry=False)
                emit("message_update", assistantMessageEvent={"type":"thinking_delta","delta":"Separate reasoning"})
            emit("message_update", assistantMessageEvent={"type":"text_delta","delta":"Hello"})
            emit("tool_execution_start", toolCallId="1", toolName="read", args={"path":"README.md"})
            emit("tool_execution_end", toolCallId="1", toolName="read", isError=False,
                 result={"content":[{"type":"text","text":"ok"}]})
            emit("agent_settled", aborted=False)
    elif kind == "steer":
        assert command["message"] == "redirect", command
        assert command["images"] == [{"type":"image","data":"aW1hZ2U=","mimeType":"image/png"}], command
        queued.append(command["message"])
        emit("queue_update", steering=queued, followUp=[entry[0]["text"] for entry in follow_ups])
    elif kind == "follow_up":
        assert streaming, command
        if command["message"] == "handled":
            result = {"disposition":"handled"}
        elif command["message"] == "follow with image":
            assert command["images"] == [{"type":"image","data":"aW1hZ2U=","mimeType":"image/png"}], command
            follow_ups.append([{"type":"text","text":command["message"]}, *command["images"]])
            emit("queue_update", steering=queued, followUp=[entry[0]["text"] for entry in follow_ups])
            result = {"disposition":"queued"}
        else:
            assert command["message"] == "finish", command
            assert len(follow_ups) == 1, follow_ups
            result = {"disposition":"queued"}
            emit("agent_end", willRetry=False)
            emit("message_start", message={"role":"user","content":follow_ups.pop()})
            emit("message_update", assistantMessageEvent={"type":"text_delta","delta":"Follow-up processed"})
            emit("agent_settled", aborted=False)
            streaming = False
    elif kind == "clear_queue":
        result = {"steering":queued,"followUp":[entry[0]["text"] for entry in follow_ups]}
        emit("response", command=kind, id=command["id"], success=True, data=result)
        queued.clear()
        follow_ups.clear()
        emit("queue_update", steering=[], followUp=[])
        continue
    elif kind == "abort_retry":
        assert streaming and len(follow_ups) == 1, "retry cancellation must leave queued input intact"
        emit("auto_retry_end", attempt=1, success=False, finalError="retry cancelled")
        emit("message_start", message={"role":"user","content":follow_ups.pop()})
        emit("message_end", message={"role":"assistant","stopReason":"stop"})
        emit("agent_settled", aborted=False)
        streaming = False
    elif kind == "abort":
        assert not queued and not follow_ups, "abort must not resume queued input"
        emit("agent_settled", aborted=True)
        streaming = False
    elif kind == "compact":
        assert command["customInstructions"] == "keep decisions", command
        emit("compaction_start", reason="manual")
        result = {"summary":"decisions", "firstKeptEntryId":"kept", "tokensBefore":1800, "estimatedTokensAfter":250}
        emit("compaction_end", reason="manual", result=result, aborted=False)
        compacted = True
    else:
        raise AssertionError(command)
    emit("response", command=kind, id=command["id"], success=True, data=result)
