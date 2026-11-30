use crate::harness::Server;
use serde_json::{Value, json};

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
    assert_eq!(listed["modelProvider"], "example");
    assert_eq!(listed["model"], "initial");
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
