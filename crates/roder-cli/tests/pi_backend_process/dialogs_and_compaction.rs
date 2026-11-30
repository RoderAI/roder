use crate::harness::Server;
use serde_json::json;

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
