use crate::harness::Server;
use serde_json::json;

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
