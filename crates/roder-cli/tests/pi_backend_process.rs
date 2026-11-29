//! Exercise the real CLI/app-server bridge with an offline Pi RPC subprocess.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Server {
    child: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    notifications: Vec<Value>,
    deadline: Instant,
    workspace: tempfile::TempDir,
}

impl Server {
    fn start() -> Self {
        Self::start_with_mode("default")
    }

    fn start_with_mode(mode: &str) -> Self {
        let workspace = tempfile::tempdir().unwrap();
        let root = workspace.path();
        let pi = root.join("pi");
        std::fs::write(&pi, FAKE_PI).unwrap();
        std::fs::set_permissions(pi, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(root.join("workspace-marker"), []).unwrap();
        let path = std::env::join_paths(
            std::iter::once(root.to_owned())
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_roder"))
            .args(["app-server", "--backend", "pi", "--mode", mode])
            .current_dir(root)
            .env("PATH", path)
            .env("RODER_CONFIG_DIR", root.join("config"))
            .env("RODER_DATA_DIR", root.join("data"))
            .env("RODER_PROVIDER", "mock")
            .env("PI_CODING_AGENT_DIR", root.join("pi-agent"))
            .env("PI_CODING_AGENT_SESSION_DIR", root.join("pi-sessions"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(root.join("stderr")).unwrap())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, messages) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(serde_json::from_str(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            stdin,
            messages,
            notifications: Vec::new(),
            deadline: Instant::now() + Duration::from_secs(30),
            workspace,
        }
    }

    fn receive(&self) -> Value {
        self.messages
            .recv_timeout(self.deadline.saturating_duration_since(Instant::now()))
            .unwrap_or_else(|error| {
                panic!(
                    "app-server stdout: {error}; stderr: {}",
                    std::fs::read_to_string(self.workspace.path().join("stderr"))
                        .unwrap_or_default()
                )
            })
    }

    fn request(&mut self, id: u32, method: &str, params: Value) -> Value {
        writeln!(
            self.stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
        )
        .unwrap();
        loop {
            let message = self.receive();
            if message["id"] == id {
                return message;
            }
            self.notifications.push(message);
        }
    }

    fn wait_for_completion(&mut self, turn_id: &Value, status: &str) {
        loop {
            if let Some(completion) = self
                .notifications
                .iter()
                .find(|n| n["method"] == "turn/completed" && n["params"]["turn"]["id"] == *turn_id)
            {
                assert_eq!(
                    completion["params"]["turn"]["status"], status,
                    "{completion}"
                );
                return;
            }
            let message = self.receive();
            self.notifications.push(message);
        }
    }
}

const FAKE_PI: &str = r#"#!/usr/bin/env python3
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
"#;

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn pi_backend_applies_native_automation_without_guessing_retry_state() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let read = server.request(2, "thread/automation_settings", json!({"threadId":thread}));
    assert_eq!(
        read["result"]["settings"],
        json!({"autoCompactionEnabled":true,"autoRetryEnabled":null})
    );
    let changed = server.request(
        3,
        "thread/set_automation_settings",
        json!({
            "threadId":thread,"settings":{"autoCompactionEnabled":false,"autoRetryEnabled":false}
        }),
    );
    assert_eq!(
        changed["result"],
        json!({"threadId":thread,"settings":{
            "autoCompactionEnabled":false,"autoRetryEnabled":false
        }}),
        "{changed}"
    );
    let retry = server.request(
        4,
        "thread/set_automation_settings",
        json!({
            "threadId":thread,"settings":{"autoRetryEnabled":true}
        }),
    );
    assert_eq!(
        retry["result"]["settings"],
        json!({"autoCompactionEnabled":false,"autoRetryEnabled":true})
    );
    for (id, settings) in [
        (5, json!({})),
        (6, json!({"autoRetryEnabled":"off"})),
        (7, json!({"retry":false})),
    ] {
        let invalid = server.request(
            id,
            "thread/set_automation_settings",
            json!({"threadId":thread,"settings":settings}),
        );
        assert_eq!(invalid["error"]["code"], -32000, "{invalid}");
    }
    let start = server.request(8, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    let turn = &start["result"]["turnId"];
    let busy = server.request(
        9,
        "thread/set_automation_settings",
        json!({
            "threadId":thread,"settings":{"autoRetryEnabled":false}
        }),
    );
    assert!(
        busy["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("active Pi turn")),
        "{busy}"
    );
    let stop = server.request(
        10,
        "turn/interrupt",
        json!({"threadId":thread,"turnId":turn}),
    );
    assert!(stop["error"].is_null(), "{stop}");
    server.wait_for_completion(turn, "interrupted");
    let read = server.request(11, "thread/automation_settings", json!({"threadId":thread}));
    assert_eq!(read["result"], retry["result"], "{read}");
}

#[test]
fn pi_backend_reads_and_updates_native_queue_modes() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let initial = server.request(2, "thread/queue_modes", json!({"threadId":thread}));
    assert_eq!(
        initial["result"]["modes"],
        json!({
            "steeringMode":"one-at-a-time","followUpMode":"one-at-a-time"
        }),
        "{initial}"
    );
    let set = server.request(
        3,
        "thread/set_queue_modes",
        json!({
            "threadId":thread,"modes":{"followUpMode":"all"}
        }),
    );
    assert_eq!(
        set["result"],
        json!({
            "threadId":thread,"modes":{"steeringMode":"one-at-a-time","followUpMode":"all"}
        }),
        "{set}"
    );
    for (id, modes) in [
        (4, json!({})),
        (5, json!({"steeringMode":"invalid"})),
        (6, json!({"steerMode":"all"})),
    ] {
        let invalid = server.request(
            id,
            "thread/set_queue_modes",
            json!({"threadId":thread,"modes":modes}),
        );
        assert_eq!(invalid["error"]["code"], -32000, "{invalid}");
    }
    let set = server.request(
        7,
        "thread/set_queue_modes",
        json!({
            "threadId":thread,"modes":{"steeringMode":"all","followUpMode":"one-at-a-time"}
        }),
    );
    assert_eq!(
        set["result"]["modes"],
        json!({
            "steeringMode":"all","followUpMode":"one-at-a-time"
        }),
        "{set}"
    );
    let start = server.request(8, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    let turn = &start["result"]["turnId"];
    let busy = server.request(
        9,
        "thread/set_queue_modes",
        json!({
            "threadId":thread,"modes":{"steeringMode":"one-at-a-time"}
        }),
    );
    assert!(
        busy["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("active Pi turn")),
        "{busy}"
    );
    let stop = server.request(
        10,
        "turn/interrupt",
        json!({"threadId":thread,"turnId":turn}),
    );
    assert!(stop["error"].is_null(), "{stop}");
    server.wait_for_completion(turn, "interrupted");
    let state = server.request(11, "thread/queue_modes", json!({"threadId":thread}));
    assert_eq!(state["result"], set["result"], "{state}");
}

#[test]
fn pi_backend_expires_timed_dialogs_without_blocking_later_input() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let started = server.request(
        2,
        "turn/start",
        json!({"threadId":thread,"prompt":"/timed-dialogs"}),
    );
    let turn = &started["result"]["turnId"];
    assert!(turn.is_string(), "{started}");
    let mut dialogs = Vec::new();
    while dialogs.len() < 3 {
        let message = server.receive();
        if matches!(
            message["method"].as_str(),
            Some("thread/userInputRequested" | "thread/userInputResolved")
        ) {
            dialogs.push(message);
        }
    }
    assert_eq!(dialogs[0]["method"], "thread/userInputRequested");
    assert_eq!(dialogs[0]["params"]["requestId"], "timed");
    assert_eq!(dialogs[1]["method"], "thread/userInputResolved");
    assert_eq!(dialogs[1]["params"]["requestId"], "timed");
    assert_eq!(dialogs[1]["params"]["answers"], json!({}));
    assert_eq!(dialogs[2]["method"], "thread/userInputRequested");
    assert_eq!(dialogs[2]["params"]["requestId"], "next");
    assert!(
        dialogs
            .iter()
            .all(|event| event["params"]["turnId"] == *turn)
    );
    let late = server.request(
        3,
        "thread/resolve_user_input",
        json!({"requestId":"timed","answers":{"answer":"Yes"}}),
    );
    assert!(
        late["error"]["message"]
            .as_str()
            .unwrap()
            .contains("expired"),
        "{late}"
    );
    let answer = server.request(
        4,
        "thread/resolve_user_input",
        json!({"requestId":"next","answers":{"answer":"answer"}}),
    );
    assert_eq!(answer["result"]["resolved"], true, "{answer}");
    server.wait_for_completion(turn, "completed");
}

#[test]
fn pi_backend_projects_extension_ui_without_polluting_the_transcript() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let started = server.request(2, "turn/start", json!({"threadId":thread,"prompt":"/ui"}));
    let turn = &started["result"]["turnId"];
    assert!(turn.is_string(), "{started}");
    server.wait_for_completion(turn, "completed");

    let updates: Vec<_> = server
        .notifications
        .iter()
        .filter(|notification| notification["method"] == "thread/backendUiUpdated")
        .map(|notification| &notification["params"])
        .collect();
    let actions: Vec<_> = updates
        .iter()
        .map(|params| params["action"].clone())
        .collect();
    assert_eq!(
        actions,
        vec![
            json!({"kind":"notice","level":"warning","message":"Pi extension notice"}),
            json!({"kind":"status","key":"test","text":"working"}),
            json!({"kind":"widget","key":"test","lines":["first","second"],"placement":"belowEditor"}),
            json!({"kind":"title","title":"Test title"}),
            json!({"kind":"composerText","text":"unsent draft"}),
            json!({"kind":"status","key":"test","text":null}),
            json!({"kind":"widget","key":"test","lines":null,"placement":"aboveEditor"}),
        ]
    );
    assert!(
        updates
            .iter()
            .all(|params| params["threadId"] == *thread && params["turnId"] == *turn)
    );
    assert!(
        !server
            .notifications
            .iter()
            .any(|event| event["method"] == "item/agentMessage/delta")
    );
    let read = server.request(
        3,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    assert!(!read.to_string().contains("unsent draft"), "{read}");
}

#[test]
fn pi_backend_exports_html_without_a_client_supplied_server_path() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let output = cwd.join("ignored.html");
    let reply = server.request(
        2,
        "thread/export",
        json!({"threadId":thread,"outputPath":output}),
    );
    assert_eq!(
        reply["result"],
        json!({"threadId":thread,"html":"<!doctype html><title>Pi export</title>"})
    );
    assert!(!output.exists());
    for (id, message) in [(3, "exceeds 4 MiB"), (4, "unexpected export path")] {
        let rejected = server.request(id, "thread/export", json!({"threadId":thread}));
        assert_eq!(rejected["error"]["code"], -32000, "{rejected}");
        assert!(
            rejected["error"]["message"]
                .as_str()
                .unwrap()
                .contains(message),
            "{rejected}"
        );
    }
    let started = server.request(5, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    let turn = &started["result"]["turnId"];
    assert!(turn.is_string(), "{started}");
    let busy = server.request(6, "thread/export", json!({"threadId":thread}));
    assert!(
        busy["error"]["message"]
            .as_str()
            .unwrap()
            .contains("active Pi turn"),
        "{busy}"
    );
    let interrupted = server.request(
        7,
        "turn/interrupt",
        json!({"threadId":thread,"turnId":turn}),
    );
    assert!(interrupted["error"].is_null(), "{interrupted}");
    server.wait_for_completion(turn, "interrupted");
}

#[test]
fn pi_backend_exposes_session_stats_separately_from_context_usage() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let reply = server.request(2, "thread/stats", json!({"threadId":thread}));
    assert_eq!(
        reply["result"],
        json!({
            "threadId":thread, "stats":{
                "userMessages":5,"assistantMessages":8,"toolCalls":7,"toolResults":7,"totalMessages":20,
                "tokens":{"input":50000,"output":10000,"cacheRead":40000,"cacheWrite":5000,"total":105000},
                "cost":0.45,"contextUsage":{"tokens":60000,"contextWindow":200000,"percent":30.0}
            }
        })
    );
    let compact = server.request(
        3,
        "thread/compact",
        json!({
            "threadId":thread,"turnId":"manual","preserveHint":"keep decisions"
        }),
    );
    assert_eq!(compact["result"]["compacted"], true, "{compact}");
    let reply = server.request(4, "thread/stats", json!({"threadId":thread}));
    assert_eq!(
        reply["result"]["stats"]["contextUsage"],
        json!({"tokens":null,"contextWindow":200000,"percent":null})
    );
    assert_eq!(reply["result"]["stats"]["tokens"]["total"], 105000);

    let start = server.request(5, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    let turn = &start["result"]["turnId"];
    assert!(turn.is_string(), "{start}");
    let busy = server.request(6, "thread/stats", json!({"threadId":thread}));
    assert!(
        busy["error"]["message"]
            .as_str()
            .unwrap()
            .contains("active Pi turn"),
        "{busy}"
    );
    let interrupt = server.request(
        7,
        "turn/interrupt",
        json!({"threadId":thread,"turnId":turn}),
    );
    assert!(interrupt["error"].is_null(), "{interrupt}");
    server.wait_for_completion(turn, "interrupted");
}

#[test]
fn pi_backend_reports_exhausted_retries_as_failures_not_answer_text() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let started = server.request(
        2,
        "turn/start",
        json!({"threadId":thread,"prompt":"exhausted"}),
    );
    server.wait_for_completion(&started["result"]["turnId"], "failed");
    let read = server.request(
        3,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    let turn = &read["result"]["thread"]["turns"][0];
    assert_eq!(
        turn["error"], "Pi turn failed: retry budget exhausted",
        "{read}"
    );
    assert!(
        !server
            .notifications
            .iter()
            .any(|event| event["method"] == "item/agentMessage/delta"),
        "{:?}",
        server.notifications
    );
}

#[test]
fn pi_backend_cancels_only_the_expected_provider_retry() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let started = server.request(
        2,
        "turn/start",
        json!({"threadId":thread,"prompt":"retry-delay"}),
    );
    let turn_id = &started["result"]["turnId"];
    assert!(turn_id.is_string(), "{started}");
    let queued = server.request(
        3,
        "turn/follow_up",
        json!({"threadId":thread,"expectedTurnId":turn_id,"input":[
            {"type":"text","text":"follow with image"},
            {"type":"image","imageUrl":"data:image/png;base64,aW1hZ2U="}
        ]}),
    );
    assert_eq!(queued["result"]["disposition"], "queued", "{queued}");
    let stale = server.request(
        4,
        "turn/abort_retry",
        json!({"threadId":thread,"expectedTurnId":"stale"}),
    );
    assert_eq!(stale["error"]["code"], -32000, "{stale}");
    let aborted = server.request(
        5,
        "turn/abort_retry",
        json!({"threadId":thread,"expectedTurnId":turn_id}),
    );
    assert_eq!(aborted["result"]["turnId"], *turn_id, "{aborted}");
    server.wait_for_completion(turn_id, "completed");
    let retry = server
        .notifications
        .iter()
        .find(|event| event["method"] == "thread/retryRecorded")
        .expect("retry is visible to app-server clients");
    assert_eq!(retry["params"]["context"]["turnId"], *turn_id);
    assert_eq!(retry["params"]["attempt"], 1);
    let read = server.request(
        6,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    assert!(read.to_string().contains("follow with image"), "{read}");
    let idle = server.request(
        7,
        "turn/abort_retry",
        json!({"threadId":thread,"expectedTurnId":turn_id}),
    );
    assert_eq!(idle["error"]["code"], -32000, "{idle}");
}

#[test]
fn pi_backend_finishes_disconnected_turns_and_reconnects_saved_sessions() {
    let mut server = Server::start_with_mode("bypass");
    let root = server.workspace.path();
    let sessions = root.join("pi-sessions");
    std::fs::create_dir(&sessions).unwrap();
    let header = json!({"type":"session","version":3,"id":"disconnect-session","cwd":root,
        "timestamp":"2026-11-01T00:00:00.000Z"});
    std::fs::write(sessions.join("disconnect.jsonl"), format!("{header}\n")).unwrap();
    let thread = "disconnect-session";
    let resumed = server.request(1, "thread/resume", json!({"threadId":thread}));
    assert_eq!(resumed["result"]["thread"]["id"], thread, "{resumed}");
    let started = server.request(
        2,
        "turn/start",
        json!({"threadId":thread,"prompt":"disconnect"}),
    );
    let turn_id = &started["result"]["turnId"];
    assert!(turn_id.is_string(), "{started}");
    server.wait_for_completion(turn_id, "failed");
    let tool = server.notifications.iter().find(|event| {
        event["method"] == "item/completed" && event["params"]["event"]["item"]["id"] == "open-tool"
    });
    assert_eq!(
        tool.expect("the disconnect ends the open tool in the live stream")["params"]["event"]["item"]
            ["status"],
        "failed"
    );
    let dialog = server
        .notifications
        .iter()
        .find(|event| event["method"] == "thread/userInputRequested")
        .expect("Pi opened a dialog before disconnecting");
    let request_id = dialog["params"]["requestId"].clone();
    let answer = server.request(
        3,
        "thread/resolve_user_input",
        json!({"requestId":request_id,"answers":{}}),
    );
    assert_eq!(
        answer["error"]["message"], "question request expired",
        "{answer}"
    );
    let read = server.request(
        4,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    let thread_data = &read["result"]["thread"];
    assert_eq!(thread_data["status"]["type"], "idle", "{read}");
    assert!(thread_data["status"]["activeTurnId"].is_null(), "{read}");
    let turn = &thread_data["turns"][0];
    assert_eq!(turn["id"], *turn_id, "{read}");
    assert_eq!(turn["status"], "failed", "{read}");
    assert!(turn["completedAt"].is_number(), "{read}");
    assert_eq!(turn["items"][1]["text"], "Partial reply", "{read}");
    assert_eq!(turn["items"][2]["status"], "failed", "{read}");
    let rejected = server.request(
        5,
        "turn/start",
        json!({"threadId":thread,"prompt":"stream"}),
    );
    assert!(
        rejected["error"]["message"]
            .as_str()
            .unwrap()
            .contains("thread/resume"),
        "{rejected}"
    );

    let resumed = server.request(6, "thread/resume", json!({"threadId":thread}));
    assert_eq!(resumed["result"]["thread"]["id"], thread, "{resumed}");
    assert_eq!(
        std::fs::read_to_string(server.workspace.path().join("resumed")).unwrap(),
        "disconnect-session\ndisconnect-session\n"
    );
    let started = server.request(
        7,
        "turn/start",
        json!({"threadId":thread,"prompt":"stream"}),
    );
    server.wait_for_completion(&started["result"]["turnId"], "completed");
}

#[test]
fn pi_backend_renames_idle_sessions_and_persists_the_title() {
    let mut server = Server::start();
    let cwd = server.workspace.path();
    let sessions = cwd.join("pi-sessions");
    std::fs::create_dir(&sessions).unwrap();
    let path = sessions.join("rename.jsonl");
    let original = [
        json!({"type":"session","version":3,"id":"rename-session","cwd":cwd,"timestamp":"2026-11-01T00:00:00.000Z"}),
        json!({"type":"message","id":"first","parentId":null,"message":{"role":"user","content":"Initial prompt"}}),
    ].into_iter().map(|entry| format!("{entry}\n")).collect::<String>();
    std::fs::write(&path, &original).unwrap();
    let thread = "rename-session";
    let resume = server.request(1, "thread/resume", json!({"threadId":thread}));
    assert!(resume["error"].is_null(), "{resume}");
    for (id, name) in [(2, " "), (3, "bad\nname")] {
        let invalid = server.request(id, "thread/rename", json!({"threadId":thread,"name":name}));
        assert_eq!(invalid["error"]["code"], -32000, "{invalid}");
    }
    let started = server.request(
        4,
        "turn/start",
        json!({"threadId":thread,"prompt":"wait","policyMode":"bypass"}),
    );
    let turn = &started["result"]["turnId"];
    let busy = server.request(
        5,
        "thread/rename",
        json!({"threadId":thread,"name":"Release planning"}),
    );
    assert!(
        busy["error"]["message"]
            .as_str()
            .unwrap()
            .contains("active Pi turn"),
        "{busy}"
    );
    let interrupt = server.request(
        6,
        "turn/interrupt",
        json!({"threadId":thread,"turnId":turn}),
    );
    assert!(interrupt["error"].is_null(), "{interrupt}");
    server.wait_for_completion(turn, "interrupted");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    for id in [7, 8] {
        let renamed = server.request(
            id,
            "thread/rename",
            json!({"threadId":thread,"name":" Release planning "}),
        );
        assert_eq!(
            renamed["result"],
            json!({"threadId":thread,"name":"Release planning"})
        );
    }
    let live = server.request(9, "thread/read", json!({"threadId":thread}));
    assert_eq!(live["result"]["thread"]["name"], "Release planning");
    let unload = server.request(10, "thread/unload", json!({"threadId":thread}));
    assert!(unload["error"].is_null(), "{unload}");
    let saved = server.request(11, "thread/read", json!({"threadId":thread}));
    assert_eq!(saved["result"]["thread"]["name"], "Release planning");
    assert_eq!(saved["result"]["thread"]["preview"], "Initial prompt");
    assert_eq!(
        std::fs::read_to_string(path)
            .unwrap()
            .matches("\"session_info\"")
            .count(),
        1
    );
}

#[test]
fn pi_backend_queues_follow_ups_under_the_existing_turn() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let idle = server.request(
        2,
        "turn/follow_up",
        json!({"threadId":thread,"expectedTurnId":"idle","prompt":"never sent"}),
    );
    assert_eq!(idle["error"]["code"], -32000, "{idle}");
    let started = server.request(3, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    let turn = &started["result"]["turnId"];
    let stale = server.request(
        4,
        "turn/follow_up",
        json!({"threadId":thread,"expectedTurnId":"stale","prompt":"never sent"}),
    );
    assert_eq!(stale["error"]["code"], -32000, "{stale}");
    let handled = server.request(
        5,
        "turn/follow_up",
        json!({"threadId":thread,"expectedTurnId":turn,"prompt":"handled"}),
    );
    assert_eq!(
        handled["result"],
        json!({"turnId":turn,"disposition":"handled"})
    );
    let queued = server.request(6, "turn/follow_up", json!({
        "threadId":thread,"expectedTurnId":turn,
        "input":[{"type":"text","text":"follow with image"},{"type":"image","imageUrl":"data:image/png;base64,aW1hZ2U="}]
    }));
    assert_eq!(
        queued["result"],
        json!({"turnId":turn,"disposition":"queued"})
    );
    let before = server.request(
        61,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    assert!(
        !before.to_string().contains("follow with image"),
        "{before}"
    );
    let finish = server.request(
        7,
        "turn/follow_up",
        json!({"threadId":thread,"expectedTurnId":turn,"prompt":"finish"}),
    );
    assert_eq!(
        finish["result"],
        json!({"turnId":turn,"disposition":"queued"})
    );
    server.wait_for_completion(turn, "completed");
    assert!(
        server
            .notifications
            .iter()
            .any(|event| event["method"] == "item/agentMessage/delta"
                && event.to_string().contains("Follow-up processed"))
    );
    let after = server.request(
        71,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    let turns = after["result"]["thread"]["turns"].as_array().unwrap();
    assert_eq!(turns.len(), 1, "{after}");
    let items = turns[0]["items"].as_array().unwrap();
    assert_eq!(items[0]["text"], "wait", "{after}");
    assert_eq!(items[1]["text"], "follow with image", "{after}");
    assert_ne!(items[0]["id"], items[1]["id"]);
    assert_eq!(
        items[1]["images"][0]["image_url"],
        "data:image/png;base64,aW1hZ2U="
    );
    assert!(!after.to_string().contains("handled"), "{after}");

    let started = server.request(8, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    let turn = &started["result"]["turnId"];
    let queued = server.request(9, "turn/follow_up", json!({
        "threadId":thread,"expectedTurnId":turn,
        "input":[{"type":"text","text":"follow with image"},{"type":"image","imageUrl":"data:image/png;base64,aW1hZ2U="}]
    }));
    assert_eq!(queued["result"]["disposition"], "queued", "{queued}");
    let steer = server.request(91, "turn/steer", json!({
        "threadId":thread,"expectedTurnId":turn,
        "input":[{"type":"text","text":"redirect"},{"type":"image","imageUrl":"data:image/png;base64,aW1hZ2U="}]
    }));
    assert_eq!(steer["result"]["turnId"], *turn, "{steer}");
    let interrupted = server.request(
        10,
        "turn/interrupt",
        json!({"threadId":thread,"turnId":turn}),
    );
    assert!(interrupted["error"].is_null(), "{interrupted}");
    assert_eq!(
        interrupted["result"],
        json!({
            "turnId":turn,"clearedQueue":{"steering":["redirect"],"followUp":["follow with image"]}
        })
    );
    server.wait_for_completion(turn, "interrupted");
    let after = server.request(
        11,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    let turns = after["result"]["thread"]["turns"].as_array().unwrap();
    assert_eq!(turns[1]["items"].as_array().unwrap().len(), 1, "{after}");
}

#[test]
fn pi_backend_clears_native_queues_without_interrupting_the_turn() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let started = server.request(2, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    let turn = &started["result"]["turnId"];
    assert!(turn.is_string(), "{started}");
    let input = |text| {
        json!([
            {"type":"text","text":text},
            {"type":"image","imageUrl":"data:image/png;base64,aW1hZ2U="}
        ])
    };
    let follow_up =
        json!({"threadId":thread,"expectedTurnId":turn,"input":input("follow with image")});
    let queued = server.request(3, "turn/follow_up", follow_up.clone());
    assert_eq!(queued["result"]["disposition"], "queued", "{queued}");
    let steered = server.request(
        4,
        "turn/steer",
        json!({"threadId":thread,"expectedTurnId":turn,"input":input("redirect")}),
    );
    assert_eq!(steered["result"]["turnId"], *turn, "{steered}");
    let stale = server.request(
        5,
        "turn/clear_queue",
        json!({"threadId":thread,"expectedTurnId":"stale"}),
    );
    assert_eq!(stale["error"]["code"], -32000, "{stale}");
    let params = json!({"threadId":thread,"expectedTurnId":turn});
    let cleared = server.request(6, "turn/clear_queue", params.clone());
    assert_eq!(
        cleared["result"],
        json!({
            "turnId":turn,"clearedQueue":{"steering":["redirect"],"followUp":["follow with image"]}
        }),
        "{cleared}"
    );
    let empty = server.request(7, "turn/clear_queue", params.clone());
    assert_eq!(
        empty["result"]["clearedQueue"],
        json!({"steering":[],"followUp":[]}),
        "{empty}"
    );
    let queued_again = server.request(8, "turn/follow_up", follow_up);
    assert_eq!(
        queued_again["result"]["disposition"], "queued",
        "{queued_again}"
    );
    let finish = server.request(
        9,
        "turn/follow_up",
        json!({"threadId":thread,"expectedTurnId":turn,"prompt":"finish"}),
    );
    assert_eq!(finish["result"]["turnId"], *turn, "{finish}");
    server.wait_for_completion(turn, "completed");
    let pending: Vec<_> = server
        .notifications
        .iter()
        .filter(|event| event["method"] == "turn/backendQueueUpdated")
        .map(|event| {
            assert_eq!(event["params"]["threadId"], *thread);
            assert_eq!(event["params"]["turnId"], *turn);
            assert!(!event.to_string().contains("follow with image"));
            assert!(!event.to_string().contains("redirect"));
            event["params"]["pending"].clone()
        })
        .collect();
    assert_eq!(
        pending,
        vec![
            json!({"steering":0,"followUp":1}),
            json!({"steering":1,"followUp":1}),
            json!({"steering":0,"followUp":0}),
            json!({"steering":0,"followUp":1}),
            json!({"steering":0,"followUp":0}),
        ]
    );
    let idle = server.request(10, "turn/clear_queue", params);
    assert_eq!(idle["error"]["code"], -32000, "{idle}");
}

#[test]
fn pi_backend_streams_and_only_steers_the_active_turn() {
    let mut server = Server::start();
    assert_eq!(
        server.request(1, "initialize", json!({}))["result"]["provider"],
        "pi"
    );
    let models = server.request(2, "model/list", json!({}));
    assert_eq!(models["result"]["models"][0]["id"], "example/initial");
    assert_eq!(
        models["result"]["models"][1]["reasoningEfforts"],
        json!(["off", "low", "medium", "high", "xhigh", "max"])
    );
    let providers = server.request(21, "providers/list", json!({}));
    let models = &providers["result"]["providers"][0]["models"];
    assert_eq!(models[0]["context_window"], 32768, "{providers}");
    assert_eq!(models[1]["context_window"], 196608, "{providers}");
    let cwd = server.workspace.path().to_owned();
    let thread = server.request(3, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    assert_eq!(thread["result"]["modelProvider"], "pi", "{thread}");
    let id = &thread["result"]["thread"]["id"];
    assert_eq!(id, "pi-test");

    let rejected = server.request(
        4,
        "turn/start",
        json!({"threadId":id,"prompt":"not forwarded"}),
    );
    assert_eq!(rejected["error"]["code"], -32000, "{rejected}");
    let start = server.request(
        5,
        "turn/start",
        json!({"threadId":id,"prompt":"stream","policyMode":"bypass"}),
    );
    assert!(start["result"]["turnId"].is_string(), "{start}");
    server.wait_for_completion(&start["result"]["turnId"], "completed");
    assert!(
        server
            .notifications
            .iter()
            .any(|n| n["method"] == "item/agentMessage/delta" && n.to_string().contains("Hello"))
    );
    assert!(server.notifications.iter().any(|n| {
        n["method"] == "item/reasoning/textDelta" && n.to_string().contains("Separate reasoning")
    }));
    assert!(!server.notifications.iter().any(|n| {
        n["method"] == "item/agentMessage/delta" && n.to_string().contains("Separate reasoning")
    }));
    let compaction = server.notifications.iter().find(|n| {
        n["method"] == "item/completed" && n["params"]["event"]["item"]["type"] == "compaction"
    });
    let compaction = compaction
        .unwrap_or_else(|| panic!("missing compaction completion: {:?}", server.notifications));
    assert!(
        compaction["params"]["event"]["item"]["summary"]
            .as_str()
            .is_some_and(|summary| summary.contains("1K") && summary.contains("300")),
        "{compaction}"
    );
    let read = server.request(
        51,
        "thread/read",
        json!({"threadId":id,"includeTurns":true}),
    );
    assert_eq!(read["result"]["thread"]["name"], "Current Pi session");
    assert_eq!(read["result"]["thread"]["preview"], "stream");
    assert!(
        read["result"]["thread"]["turns"][0]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["type"] == "reasoning"
                && item["content"] == json!(["Separate reasoning"])),
        "{read}"
    );
    assert_eq!(
        read["result"]["thread"]["turns"][0]["usage"]["total_tokens"], 63,
        "{read}"
    );
    assert!(
        server
            .notifications
            .iter()
            .any(|n| n["method"] == "thread/toolOutputDelta")
    );
    let stale = server.request(
        6,
        "turn/steer",
        json!({
            "threadId":id,"expectedTurnId":start["result"]["turnId"],"prompt":"not forwarded"
        }),
    );
    assert!(
        stale["error"]["message"]
            .as_str()
            .unwrap()
            .contains("no active turn")
    );

    let wait = server.request(
        7,
        "turn/start",
        json!({"threadId":id,"prompt":"wait","policyMode":"bypass"}),
    );
    let turn_id = &wait["result"]["turnId"];
    assert!(turn_id.is_string(), "{wait}");
    let stale_interrupt = server.request(
        71,
        "turn/interrupt",
        json!({"threadId":id,"turnId":start["result"]["turnId"]}),
    );
    assert!(
        stale_interrupt["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("active backend turn changed")),
        "{stale_interrupt}"
    );
    let steer = server.request(
        8,
        "turn/steer",
        json!({
            "threadId":id,"expectedTurnId":turn_id,
            "input":[{"type":"text","text":"redirect"},{"type":"image","imageUrl":"data:image/png;base64,aW1hZ2U="}]
        }),
    );
    assert_eq!(steer["result"]["turnId"], *turn_id, "{steer}");
    let interrupt = server.request(9, "turn/interrupt", json!({"threadId":id,"turnId":turn_id}));
    assert!(interrupt["error"].is_null(), "{interrupt}");
    server.wait_for_completion(turn_id, "interrupted");
    let read = server.request(
        10,
        "thread/read",
        json!({"threadId":id,"includeTurns":true}),
    );
    assert_eq!(
        read["result"]["thread"]["turns"].as_array().map(Vec::len),
        Some(2),
        "{read}"
    );
    let cleared = server.request(
        52,
        "turn/start",
        json!({"threadId":id,"prompt":"/clear-name","policyMode":"bypass"}),
    );
    server.wait_for_completion(&cleared["result"]["turnId"], "completed");
    let read = server.request(53, "thread/read", json!({"threadId":id}));
    assert!(read["result"]["thread"].get("name").is_none(), "{read}");
    assert_eq!(read["result"]["thread"]["preview"], "stream");
    let archive = server.request(11, "thread/archive", json!({"threadId":id}));
    assert!(archive["error"].is_null(), "{archive}");
}

#[test]
fn pi_backend_uses_current_default_policy_for_an_existing_session() {
    let mut server = Server::start();
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let policy = server.request(2, "thread/set_mode", json!({"mode":"bypass"}));
    assert_eq!(policy["result"]["mode"], "bypass", "{policy}");
    let turn = server.request(
        3,
        "turn/start",
        json!({"threadId":thread,"prompt":"stream"}),
    );
    assert!(turn["result"]["turnId"].is_string(), "{turn}");
    server.wait_for_completion(&turn["result"]["turnId"], "completed");
    let policy = server.request(4, "thread/set_mode", json!({"mode":"default"}));
    assert_eq!(policy["result"]["mode"], "default", "{policy}");
    let rejected = server.request(
        5,
        "turn/start",
        json!({"threadId":thread,"prompt":"never forwarded"}),
    );
    assert!(
        rejected["error"]["message"]
            .as_str()
            .is_some_and(|message| message.contains("select Bypass")),
        "{rejected}"
    );
}

#[test]
fn pi_backend_reconciles_model_settings_after_an_extension_command() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    assert_eq!(started["result"]["model"], "example/initial", "{started}");
    let thread = &started["result"]["thread"]["id"];
    let started = server.request(
        2,
        "turn/start",
        json!({"threadId":thread,"prompt":"/switch-model"}),
    );
    let turn = &started["result"]["turnId"];
    server.wait_for_completion(turn, "completed");
    let updates: Vec<_> = server
        .notifications
        .iter()
        .filter(|event| event["method"] == "thread/backendModelUpdated")
        .map(|event| event["params"].clone())
        .collect();
    assert_eq!(
        updates,
        vec![json!({
            "threadId":thread,"turnId":turn,"modelProvider":"pi","model":"example/reasoning","reasoning":"max"
        })]
    );
    let read = server.request(3, "thread/read", json!({"threadId":thread}));
    assert_eq!(
        read["result"]["thread"]["model"], "example/reasoning",
        "{read}"
    );
    assert_eq!(
        read["result"]["thread"]["selectionMode"]["reasoning"], "max",
        "{read}"
    );
}

#[test]
fn pi_backend_paginates_native_tree_entries_without_exposing_payloads() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &started["result"]["thread"]["id"];
    let first = server.request(
        2,
        "thread/session_entries",
        json!({"threadId":thread,"limit":2}),
    );
    let page = &first["result"];
    assert_eq!(page["threadId"], *thread, "{first}");
    assert_eq!(page["leafId"], "drop-label");
    assert_eq!(page["nextCursor"], "left");
    assert_eq!(
        page["entries"][0],
        json!({"id":"root","parentId":null,"kind":"message","timestamp":null,"role":"user"})
    );
    assert_eq!(page["entries"][1]["id"], "left");
    assert_eq!(page["entries"][1]["parentId"], "root");
    assert!(!first.to_string().contains("private trace"));
    assert!(!first.to_string().contains("not in the tree"));
    let second = server.request(
        3,
        "thread/session_entries",
        json!({"threadId":thread,"cursor":page["nextCursor"]}),
    );
    let page = &second["result"];
    assert_eq!(page["entries"][0]["id"], "right", "{second}");
    assert_eq!(page["entries"][0]["parentId"], "root");
    assert_eq!(
        page["entries"][1]["labelUpdate"],
        json!({"targetId":"left","label":"checkpoint"})
    );
    assert_eq!(
        page["entries"][2]["labelUpdate"],
        json!({"targetId":"left","label":null})
    );
    assert!(page["nextCursor"].is_null());
    let invalid = server.request(
        4,
        "thread/session_entries",
        json!({"threadId":thread,"cursor":"missing"}),
    );
    assert_eq!(invalid["error"]["code"], -32000, "{invalid}");
    let started = server.request(5, "turn/start", json!({"threadId":thread,"prompt":"wait"}));
    assert!(started["result"]["turnId"].is_string(), "{started}");
    let busy = server.request(6, "thread/session_entries", json!({"threadId":thread}));
    assert_eq!(busy["error"]["code"], -32000, "{busy}");
    assert!(
        busy["error"]["message"]
            .as_str()
            .unwrap()
            .contains("active Pi turn"),
        "{busy}"
    );
}

#[test]
fn pi_backend_ephemeral_threads_stream_but_do_not_store_turns() {
    fn contains_text(path: &std::path::Path, text: &str) -> bool {
        if path.is_dir() {
            return std::fs::read_dir(path)
                .unwrap()
                .any(|entry| contains_text(&entry.unwrap().path(), text));
        }
        std::fs::read(path).is_ok_and(|bytes| {
            bytes
                .windows(text.len())
                .any(|piece| piece == text.as_bytes())
        })
    }

    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let started = server.request(
        1,
        "thread/start",
        json!({"workspaceId":"test","cwd":cwd,"ephemeral":true}),
    );
    let thread = &started["result"]["thread"]["id"];
    assert_eq!(thread, "pi-ephemeral", "{started}");
    let prompt = "ephemeral-transcript-fixture";
    let started = server.request(2, "turn/start", json!({"threadId":thread,"prompt":prompt}));
    server.wait_for_completion(&started["result"]["turnId"], "completed");
    let read = server.request(
        3,
        "thread/read",
        json!({"threadId":thread,"includeTurns":true}),
    );
    assert!(read.to_string().contains(prompt), "{read}");
    assert!(
        server
            .notifications
            .iter()
            .any(|event| event["method"] == "item/agentMessage/delta")
    );
    let cloned = server.request(4, "thread/branch", json!({"threadId":thread}));
    assert_eq!(cloned["error"]["code"], -32000, "{cloned}");
    let unloaded = server.request(5, "thread/unload", json!({"threadId":thread}));
    assert!(unloaded.get("result").is_some(), "{unloaded}");
    let resume = server.request(6, "thread/resume", json!({"threadId":thread}));
    assert_eq!(resume["error"]["code"], -32000, "{resume}");
    let list = server.request(7, "thread/list", json!({}));
    assert!(
        !list.to_string().contains(thread.as_str().unwrap()),
        "{list}"
    );
    for root in ["data", "pi-sessions"] {
        let path = server.workspace.path().join(root);
        assert!(
            !contains_text(&path, prompt),
            "ephemeral prompt was persisted under {path:?}"
        );
        assert!(
            !contains_text(&path, thread.as_str().unwrap()),
            "ephemeral thread was persisted under {path:?}"
        );
    }
}

#[test]
fn pi_backend_applies_model_settings_only_to_the_selected_session() {
    let mut server = Server::start_with_mode("bypass");
    let first = server.workspace.path().join("model-thread-first");
    let second = server.workspace.path().join("model-thread-second");
    for cwd in [&first, &second] {
        std::fs::create_dir(cwd).unwrap();
        std::fs::write(cwd.join("workspace-marker"), []).unwrap();
    }
    let first = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":first}));
    let first = &first["result"]["thread"]["id"];
    assert_eq!(first, "model-thread-first");
    let second = server.request(
        2,
        "thread/start",
        json!({"workspaceId":"test","cwd":second}),
    );
    let second = &second["result"]["thread"]["id"];
    assert_eq!(second, "model-thread-second");

    let selected = server.request(
        3,
        "model/select",
        json!({
            "threadId":first,"selection":{"type":"manual","provider":"pi","model":"example/reasoning","reasoning":"xhigh"}
        }),
    );
    assert_eq!(
        selected["result"]["model"], "example/reasoning",
        "{selected}"
    );
    assert_eq!(selected["result"]["reasoning"], "xhigh", "{selected}");
    let confirmed = server.request(
        4,
        "providers/select",
        json!({
            "thread_id":second,"provider":"pi","reasoning":"high"
        }),
    );
    assert_eq!(
        confirmed["result"]["model"], "example/initial",
        "{confirmed}"
    );
    assert_eq!(confirmed["result"]["reasoning"], "off", "{confirmed}");

    for (index, thread, model, level) in [
        (10, first, "example/reasoning", "xhigh"),
        (20, second, "example/initial", "off"),
    ] {
        let read = server.request(index, "thread/read", json!({"threadId":thread}));
        assert_eq!(read["result"]["thread"]["model"], model, "{read}");
        assert_eq!(
            read["result"]["thread"]["selectionMode"]["reasoning"], level,
            "{read}"
        );
        let start = server.request(
            index + 1,
            "turn/start",
            json!({"threadId":thread,"prompt":"wait"}),
        );
        let turn = &start["result"]["turnId"];
        assert!(turn.is_string(), "{start}");
        let busy = server.request(
            index + 2,
            "providers/select",
            json!({
                "thread_id":thread,"provider":"pi","model":"example/reasoning","reasoning":"low"
            }),
        );
        assert!(
            busy["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("active Pi turn")),
            "{busy}"
        );
        let interrupted = server.request(
            index + 3,
            "turn/interrupt",
            json!({"threadId":thread,"turnId":turn}),
        );
        assert!(interrupted["error"].is_null(), "{interrupted}");
        server.wait_for_completion(turn, "interrupted");
    }
}

#[test]
fn pi_backend_validates_and_sends_inline_images() {
    let mut server = Server::start();
    let cwd = server.workspace.path().to_owned();
    let start = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let id = &start["result"]["thread"]["id"];
    let rejected = server.request(2, "turn/start", json!({
        "threadId":id, "policyMode":"bypass",
        "input":[{"type":"text","text":"not forwarded"},{"type":"image","imageUrl":"https://example.com/example.png"}]
    }));
    assert!(
        rejected["error"]["message"]
            .as_str()
            .unwrap()
            .contains("inline base64")
    );
    let sent = server.request(3, "turn/start", json!({
        "threadId":id, "policyMode":"bypass",
        "input":[{"type":"text","text":"look"},{"type":"image","imageUrl":"data:image/png;base64,aW1hZ2U="}]
    }));
    let turn_id = &sent["result"]["turnId"];
    assert!(turn_id.is_string(), "{sent}");
    server.wait_for_completion(turn_id, "completed");
    let read = server.request(4, "thread/read", json!({"threadId":id,"includeTurns":true}));
    assert_eq!(
        read["result"]["thread"]["turns"][0]["items"][0]["images"][0]["image_url"],
        "data:image/png;base64,aW1hZ2U=",
        "{read}"
    );
}

#[test]
fn pi_backend_recovers_saved_history_and_loads_only_on_resume() {
    let mut server = Server::start();
    let root = server.workspace.path().to_owned();
    let project = root.join("saved-project");
    std::fs::create_dir(&project).unwrap();
    std::fs::write(project.join("workspace-marker"), []).unwrap();
    let session_dir = root.join("pi-sessions");
    std::fs::create_dir(&session_dir).unwrap();
    let path = session_dir.join("saved.jsonl");
    let entries = [
        json!({"type":"session","version":3,"id":"saved-session","cwd":project,"timestamp":"2026-11-01T00:00:00.000Z"}),
        json!({"type":"model_change","id":"model","parentId":null,"provider":"example","modelId":"initial"}),
        json!({"type":"message","id":"first","parentId":"model","message":{"role":"user","content":[{"type":"text","text":"first prompt"},{"type":"image","mimeType":"image/png","data":"aW1hZ2U="}]}}),
        json!({"type":"message","id":"reply","parentId":"first","message":{"role":"assistant","content":[{"type":"thinking","thinking":"saved reasoning","thinkingSignature":"opaque-signature"},{"type":"thinking","thinking":"hidden reasoning","redacted":true},{"type":"text","text":"first reply"}],"stopReason":"stop"}}),
        json!({"type":"message","id":"abandoned","parentId":"reply","message":{"role":"user","content":"abandoned prompt"}}),
        json!({"type":"session_info","id":"name","parentId":"abandoned","name":"Pi feature session"}),
        json!({"type":"message","id":"second","parentId":"reply","message":{"role":"user","content":"second prompt"}}),
        json!({"type":"message","id":"tool","parentId":"second","message":{"role":"assistant","stopReason":"toolUse","content":[{"type":"toolCall","id":"call","name":"read","arguments":{"path":"README.md"}}]}}),
        json!({"type":"message","id":"result","parentId":"tool","message":{"role":"toolResult","toolCallId":"call","toolName":"read","content":[{"type":"text","text":"saved output"}]}}),
        json!({"type":"message","id":"last","parentId":"result","message":{"role":"assistant","stopReason":"stop","content":[{"type":"text","text":"second reply"}],"usage":{"input":10,"output":2,"totalTokens":12}}}),
        json!({"type":"compaction","id":"compact","parentId":"last","summary":"Pi session summary","firstKeptEntryId":"second","tokensBefore":12,"usage":{"input":7,"output":3,"totalTokens":10}}),
    ];
    let mut body = entries
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    body.push_str("\n{\"type\":");
    std::fs::write(&path, &body).unwrap();

    let list = server.request(1, "thread/list", json!({"limit":1}));
    let listed = &list["result"]["data"][0];
    assert_eq!(listed["id"], "saved-session", "{list}");
    assert_eq!(listed["preview"], "first prompt");
    assert_eq!(listed["name"], "Pi feature session");
    assert_eq!(listed["model"], "example/initial");
    let read = server.request(
        2,
        "thread/read",
        json!({"threadId":"saved-session","includeTurns":true}),
    );
    let turns = read["result"]["thread"]["turns"].as_array().unwrap();
    assert_eq!(read["result"]["thread"]["name"], "Pi feature session");
    assert_eq!(turns.len(), 2, "{read}");
    assert_eq!(
        turns[0]["items"][0]["images"][0]["image_url"],
        "data:image/png;base64,aW1hZ2U="
    );
    assert_eq!(turns[0]["items"][1]["type"], "reasoning");
    assert_eq!(turns[0]["items"][1]["content"], json!(["saved reasoning"]));
    assert!(!read.to_string().contains("hidden reasoning"));
    assert!(!read.to_string().contains("opaque-signature"));
    assert_eq!(turns[1]["items"][1]["output"], "saved output");
    assert_eq!(turns[1]["usage"]["total_tokens"], 22);
    assert_eq!(turns[1]["usage"]["context_tokens"], 12);
    assert_eq!(turns[1]["items"][2]["text"], "second reply");
    assert_eq!(
        turns[1]["items"][3],
        json!({
            "type":"compaction","id":"compact","summary":"Pi session summary","status":"completed"
        })
    );
    assert!(!read.to_string().contains("abandoned prompt"));
    assert!(!project.join("resumed").exists(), "reading started Pi");

    let resumed = server.request(
        3,
        "thread/resume",
        json!({"threadId":"saved-session","limit":1}),
    );
    let history = &resumed["result"];
    assert_eq!(history["thread"]["id"], "saved-session", "{resumed}");
    assert_eq!(history["thread"]["name"], "Pi feature session");
    assert_eq!(history["thread"]["turns"][0]["id"], "second");
    assert_eq!(
        history["thread"]["turns"][0]["items"][3]["type"],
        "compaction"
    );
    assert_eq!(history["before"], "second");
    assert_eq!(
        std::fs::read_to_string(project.join("resumed")).unwrap(),
        "saved-session\n"
    );
    let older = server.request(
        4,
        "thread/history/read",
        json!({"threadId":"saved-session","before":"second","limit":1}),
    );
    assert_eq!(
        older["result"]["thread"]["turns"][0]["id"], "first",
        "{older}"
    );
    assert_eq!(older["result"]["hasMore"], false);

    let sent = server.request(
        5,
        "turn/start",
        json!({"threadId":"saved-session","prompt":"stream","policyMode":"bypass"}),
    );
    server.wait_for_completion(&sent["result"]["turnId"], "completed");
    let unload = server.request(6, "thread/unload", json!({"threadId":"saved-session"}));
    assert!(unload["error"].is_null(), "{unload}");
    assert_eq!(std::fs::read_to_string(path).unwrap(), body);
}

#[test]
fn pi_backend_branches_saved_turns_without_replacing_the_source() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path();
    let sessions = cwd.join("pi-sessions");
    std::fs::create_dir(&sessions).unwrap();
    let path = sessions.join("source.jsonl");
    let original = [
        json!({"type":"session","version":3,"id":"branch-source","cwd":cwd,"timestamp":"2026-11-01T00:00:00.000Z"}),
        json!({"type":"message","id":"first","parentId":null,"message":{"role":"user","content":"first prompt"}}),
        json!({"type":"message","id":"second","parentId":"first","message":{"role":"user","content":[
            {"type":"text","text":"second prompt"},
            {"type":"image","mimeType":"image/png","data":"aW1hZ2U="}
        ]}}),
    ].into_iter().map(|entry| format!("{entry}\n")).collect::<String>();
    std::fs::write(&path, &original).unwrap();

    let resume = server.request(1, "thread/resume", json!({"threadId":"branch-source"}));
    assert!(resume["error"].is_null(), "{resume}");
    let points = server.request(
        101,
        "thread/branch_points",
        json!({"threadId":"branch-source"}),
    );
    assert_eq!(
        points["result"],
        json!({"points":[
            {"turnId":"first","text":"first prompt"},
            {"turnId":"second","text":"second prompt"}
        ]}),
        "{points}"
    );
    let started = server.request(
        2,
        "turn/start",
        json!({"threadId":"branch-source","prompt":"wait"}),
    );
    let rejected = server.request(3, "thread/branch", json!({"threadId":"branch-source"}));
    assert!(
        rejected["error"]["message"]
            .as_str()
            .unwrap()
            .contains("active turn"),
        "{rejected}"
    );
    let busy = server.request(
        102,
        "thread/branch_points",
        json!({"threadId":"branch-source"}),
    );
    assert_eq!(busy["error"]["code"], -32000, "{busy}");
    let interrupt = server.request(
        4,
        "turn/interrupt",
        json!({"threadId":"branch-source","turnId":started["result"]["turnId"]}),
    );
    assert!(interrupt["error"].is_null(), "{interrupt}");
    server.wait_for_completion(&started["result"]["turnId"], "interrupted");

    for (index, entry, child, turns, prompt) in [
        (5, Value::Null, "branch-clone", 2, Value::Null),
        (
            6,
            json!("second"),
            "branch-second",
            1,
            json!("second prompt"),
        ),
        (7, json!("first"), "branch-first", 0, json!("first prompt")),
    ] {
        let result = server.request(
            index,
            "thread/branch",
            json!({"threadId":"branch-source","fromTurnId":entry}),
        );
        let thread = &result["result"]["thread"];
        assert_eq!(thread["id"], child, "{result}");
        assert_eq!(thread["parentThreadId"], "branch-source");
        assert_eq!(thread["turns"].as_array().unwrap().len(), turns);
        assert_eq!(result["result"]["prompt"], prompt);
        if child == "branch-second" {
            assert_eq!(
                result["result"]["images"],
                json!([{"image_url":"data:image/png;base64,aW1hZ2U="}]),
                "{result}"
            );
            assert!(!thread.to_string().contains("aW1hZ2U="), "{result}");
        } else {
            assert!(result["result"].get("images").is_none(), "{result}");
        }
    }
    let missing = server.request(
        8,
        "thread/branch",
        json!({"threadId":"branch-source","fromTurnId":"missing"}),
    );
    assert!(
        missing["error"]["message"]
            .as_str()
            .unwrap()
            .contains("invalid branch entry"),
        "{missing}"
    );
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
    let source = server.request(
        9,
        "turn/start",
        json!({"threadId":"branch-source","prompt":"stream"}),
    );
    server.wait_for_completion(&source["result"]["turnId"], "completed");
    let unload = server.request(10, "thread/unload", json!({"threadId":"branch-clone"}));
    assert!(unload["error"].is_null(), "{unload}");
    let list = server.request(11, "thread/list", json!({}));
    assert!(
        list["result"]["data"]
            .as_array()
            .unwrap()
            .iter()
            .any(|thread| thread["id"] == "branch-clone"
                && thread["parentThreadId"] == "branch-source"),
        "{list}"
    );
    let read = server.request(12, "thread/read", json!({"threadId":"branch-clone"}));
    assert_eq!(
        read["result"]["thread"]["parentThreadId"], "branch-source",
        "{read}"
    );
    let resumed = server.request(13, "thread/resume", json!({"threadId":"branch-clone"}));
    assert_eq!(
        resumed["result"]["thread"]["parentThreadId"], "branch-source",
        "{resumed}"
    );

    let outside = sessions.with_file_name("outside.jsonl");
    std::fs::write(
        &outside,
        format!(
            "{}\n",
            json!({
                "type":"session","version":3,"id":"outside","cwd":server.workspace.path()
            })
        ),
    )
    .unwrap();
    std::fs::write(
        sessions.join("isolated.jsonl"),
        format!(
            "{}\n",
            json!({
                "type":"session","version":3,"id":"isolated","cwd":server.workspace.path(),
                "parentSession":outside
            })
        ),
    )
    .unwrap();
    let isolated = server.request(14, "thread/read", json!({"threadId":"isolated"}));
    assert_eq!(isolated["result"]["thread"]["id"], "isolated", "{isolated}");
    assert!(
        isolated["result"]["thread"].get("parentThreadId").is_none(),
        "{isolated}"
    );
}

#[test]
fn pi_backend_routes_extension_dialogs_before_prompt_acknowledgment() {
    let mut server = Server::start();
    let cwd = server.workspace.path().to_owned();
    let thread = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let id = &thread["result"]["thread"]["id"];
    let unscoped = server.request(50, "commands/list", json!({}));
    assert!(!unscoped.to_string().contains("pi:extension"), "{unscoped}");
    let commands = server.request(51, "commands/list", json!({"threadId":id}));
    let entries = commands["result"]["commands"]
        .as_array()
        .expect("command list");
    for (name, source) in [
        ("dialogs", "pi:extension"),
        ("pi-check", "pi:prompt"),
        ("skill:pi-check", "pi:skill"),
    ] {
        assert!(
            entries
                .iter()
                .any(|entry| entry["name"] == name && entry["source"] == source),
            "{commands}"
        );
    }
    assert!(!commands.to_string().contains("not a command"));
    let start = server.request(
        2,
        "turn/start",
        json!({"threadId":id,"prompt":"/dialogs","policyMode":"bypass"}),
    );
    let turn_id = &start["result"]["turnId"];
    assert!(turn_id.is_string(), "{start}");
    let cached = server.request(52, "commands/list", json!({"threadId":id}));
    assert!(cached.to_string().contains("pi:extension"), "{cached}");
    for (index, (id, expected, answers)) in [
        (
            "select",
            json!({"options":[{"label":"A","description":""},{"label":"B","description":""}]}),
            json!({"answer":"B"}),
        ),
        (
            "confirm",
            json!({"question":"Confirm\nAre you sure?"}),
            json!({"answer":"No"}),
        ),
        (
            "input",
            json!({"textInput":{"placeholder":"name","prefill":"","multiline":false}}),
            json!({}),
        ),
        (
            "editor",
            json!({"textInput":{"placeholder":"","prefill":"a\nb","multiline":true}}),
            json!({"answer":"a\nB"}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let notification = loop {
            if let Some(n) = server.notifications.iter().find(|n| {
                n["method"] == "thread/userInputRequested" && n["params"]["requestId"] == id
            }) {
                break n.clone();
            }
            let message = server.receive();
            server.notifications.push(message);
        };
        assert_eq!(notification["params"]["turnId"], *turn_id, "{notification}");
        let question = &notification["params"]["questions"][0];
        for (key, value) in expected.as_object().unwrap() {
            assert_eq!(&question[key], value, "{question}");
        }
        let response = server.request(
            3 + index as u32,
            "thread/resolve_user_input",
            json!({"requestId":id,"answers":answers}),
        );
        assert_eq!(response["result"]["resolved"], true, "{response}");
    }
    server.wait_for_completion(turn_id, "completed");
}

#[test]
fn pi_backend_compacts_only_idle_sessions_in_bypass() {
    for mode in ["default", "bypass"] {
        let mut server = Server::start_with_mode(mode);
        let cwd = server.workspace.path().to_owned();
        let thread = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
        let id = &thread["result"]["thread"]["id"];
        assert!(id.is_string(), "{thread}");
        let start = server.request(
            2,
            "turn/start",
            json!({
                "threadId":id,"prompt":"wait","policyMode":"bypass"
            }),
        );
        let turn = &start["result"]["turnId"];
        let active = server.request(
            3,
            "thread/compact",
            json!({
                "threadId":id,"turnId":turn,"preserveHint":"not forwarded"
            }),
        );
        assert_eq!(active["result"]["compacted"], false, "{active}");
        assert_eq!(active["result"]["reason"], "turn_active");
        let stop = server.request(4, "turn/interrupt", json!({"threadId":id,"turnId":turn}));
        assert!(stop["error"].is_null(), "{stop}");
        server.wait_for_completion(turn, "interrupted");
        let idle = server.request(
            5,
            "thread/compact",
            json!({
                "threadId":id,"turnId":"manual","preserveHint":"keep decisions"
            }),
        );
        if mode == "bypass" {
            assert_eq!(
                idle["result"],
                json!({
                    "compacted":true,"estimatedTokensBefore":1800,"estimatedTokensAfter":250
                }),
                "{idle}"
            );
        } else {
            assert_eq!(idle["error"]["code"], -32000, "{idle}");
            assert!(
                idle["error"]["message"]
                    .as_str()
                    .unwrap()
                    .contains("Bypass")
            );
        }
    }
}

#[test]
fn pi_backend_closes_skipped_compaction_items_before_continuing() {
    let mut server = Server::start_with_mode("bypass");
    let cwd = server.workspace.path().to_owned();
    let start = server.request(1, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    let thread = &start["result"]["thread"]["id"];
    let start = server.request(
        2,
        "turn/start",
        json!({"threadId":thread,"prompt":"skipped compaction"}),
    );
    server.wait_for_completion(&start["result"]["turnId"], "completed");
    let compaction = |method| {
        server
            .notifications
            .iter()
            .enumerate()
            .find(|(_, event)| {
                event["method"] == method
                    && event["params"]["event"]["item"]["type"] == "compaction"
            })
            .expect("compaction notification")
    };
    let (_, started) = compaction("item/started");
    let (index, completed) = compaction("item/completed");
    let item = &completed["params"]["event"]["item"];
    assert_eq!(item["id"], started["params"]["event"]["item"]["id"]);
    assert_eq!(item["status"], "failed");
    assert_eq!(item["summary"], "Context compaction skipped: cancelled");
    let continuation = server
        .notifications
        .iter()
        .position(|event| {
            event["method"] == "item/agentMessage/delta" && event.to_string().contains("Continued")
        })
        .expect("continuation");
    assert!(index < continuation);
}
