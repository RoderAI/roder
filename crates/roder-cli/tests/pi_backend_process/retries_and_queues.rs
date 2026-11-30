use crate::harness::Server;
use serde_json::json;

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
