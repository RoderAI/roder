use crate::harness::Server;
use serde_json::json;

#[test]
fn pi_backend_streams_and_only_steers_the_active_turn() {
    let mut server = Server::start();
    let initialized = server.request(1, "initialize", json!({}));
    assert_eq!(initialized["result"]["backend"], "pi", "{initialized}");
    assert_eq!(
        initialized["result"]["provider"], "example",
        "{initialized}"
    );
    let models = server.request(2, "model/list", json!({}));
    assert_eq!(models["result"]["models"][0]["backend"], "pi", "{models}");
    assert_eq!(
        models["result"]["models"][0]["modelProvider"], "example",
        "{models}"
    );
    assert_eq!(models["result"]["models"][0]["id"], "initial", "{models}");
    assert_eq!(
        models["result"]["models"][1]["reasoningEfforts"],
        json!(["off", "low", "medium", "high", "xhigh", "max"])
    );
    let providers = server.request(21, "providers/list", json!({}));
    assert_eq!(providers["result"]["active_backend"], "pi", "{providers}");
    assert_eq!(
        providers["result"]["active_provider"], "example",
        "{providers}"
    );
    let models = &providers["result"]["providers"][0]["models"];
    assert_eq!(models[0]["context_window"], 32768, "{providers}");
    assert_eq!(models[1]["context_window"], 196608, "{providers}");
    let cwd = server.workspace.path().to_owned();
    let thread = server.request(3, "thread/start", json!({"workspaceId":"test","cwd":cwd}));
    assert_eq!(thread["result"]["modelProvider"], "example", "{thread}");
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
    assert_eq!(started["result"]["modelProvider"], "example", "{started}");
    assert_eq!(started["result"]["model"], "initial", "{started}");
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
            "threadId":thread,"turnId":turn,"modelProvider":"example","model":"reasoning","reasoning":"max"
        })]
    );
    let read = server.request(3, "thread/read", json!({"threadId":thread}));
    assert_eq!(
        read["result"]["thread"]["modelProvider"], "example",
        "{read}"
    );
    assert_eq!(read["result"]["thread"]["model"], "reasoning", "{read}");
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
            "threadId":first,"selection":{"type":"manual","backend":"pi","provider":"example","model":"reasoning","reasoning":"xhigh"}
        }),
    );
    assert_eq!(selected["result"]["backend"], "pi", "{selected}");
    assert_eq!(selected["result"]["provider"], "example", "{selected}");
    assert_eq!(selected["result"]["model"], "reasoning", "{selected}");
    assert_eq!(selected["result"]["reasoning"], "xhigh", "{selected}");
    let confirmed = server.request(
        4,
        "providers/select",
        json!({
            "thread_id":second,"backend":"pi","provider":"example","reasoning":"high"
        }),
    );
    assert_eq!(confirmed["result"]["backend"], "pi", "{confirmed}");
    assert_eq!(confirmed["result"]["provider"], "example", "{confirmed}");
    assert_eq!(confirmed["result"]["model"], "initial", "{confirmed}");
    assert_eq!(confirmed["result"]["reasoning"], "off", "{confirmed}");

    for (index, thread, model, level) in [
        (10, first, "reasoning", "xhigh"),
        (20, second, "initial", "off"),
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
                "thread_id":thread,"backend":"pi","provider":"example","model":"reasoning","reasoning":"low"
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
