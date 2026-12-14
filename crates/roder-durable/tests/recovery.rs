#![cfg(unix)]

use std::io::Write;
use std::process::{Command, Stdio};

use rusqlite::Connection;
use serde_json::{Value, json};
use tempfile::TempDir;

struct Run(TempDir);

impl Run {
    fn invoke(&self, args: &[&str], data: Value) -> Result<Value, String> {
        let mut child = Command::new(env!("CARGO_BIN_EXE_roder-durable"))
            .arg(self.0.path().join("turn.db"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(data.to_string().as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        if !output.status.success() {
            return Err(String::from_utf8(output.stderr).unwrap());
        }
        Ok(serde_json::from_slice(&output.stdout).unwrap())
    }

    fn new() -> Self {
        let run = Self(tempfile::tempdir().unwrap());
        run.invoke(
            &["start", "one"],
            json!({
                "model":{"provider":"mock","model":"test"},
                "prompt":"look up a record",
                "tools":[{"name":"lookup","description":"lookup","parameters":{"type":"object"}}]
            }),
        )
        .unwrap();
        run
    }

    fn db(&self) -> Connection {
        Connection::open(self.0.path().join("turn.db")).unwrap()
    }

    fn claim(&self) -> Value {
        self.invoke(&["claim"], Value::Null).unwrap()
    }

    fn complete(&self, job: &Value, event: Value) -> Result<Value, String> {
        self.invoke(&["complete"], json!({"lease":job["lease"],"event":event}))
    }
}

fn finish() -> Value {
    json!({"inference":[
        {"MessageDelta":{"text":"done"}},
        {"Usage":{"prompt_tokens":2,"completion_tokens":1,"total_tokens":3}},
        {"Usage":{"prompt_tokens":2,"completion_tokens":2,"total_tokens":4}},
        {"Completed":{"stop_reason":"stop"}}
    ]})
}

#[test]
fn json_checkpoint_resumes_and_is_replaced_with_binary() {
    let run = Run::new();
    run.db().pragma_update(None, "user_version", 4).unwrap();
    let status = run.invoke(&["status", "one"], Value::Null).unwrap();
    run.db()
        .execute("UPDATE runs SET state=?", [status["state"].to_string()])
        .unwrap();
    let job = run.claim();
    assert_eq!(run.complete(&job, finish()).unwrap()["revision"], 1);
    let bytes: Vec<u8> = run
        .db()
        .query_row("SELECT state FROM runs", [], |row| row.get(0))
        .unwrap();
    assert_eq!(bytes[0], 0x10);
}

#[test]
fn tenant_settlement_is_atomic_and_retryable() {
    let run = Run::new();
    let status = run.complete(&run.claim(), finish()).unwrap();
    let args = ["settle-cpu", "default", "a", "1000000000"];
    let other = run
        .invoke(&["settle-cpu", "other", "a", "1"], Value::Null)
        .unwrap();
    assert_eq!(other["transitions"], 0);
    run.db().execute_batch("CREATE TRIGGER fail BEFORE INSERT ON roder_cpu_batches BEGIN SELECT RAISE(ABORT,'no receipt'); END;").unwrap();
    assert!(run.invoke(&args, Value::Null).is_err());
    run.db().execute_batch("DROP TRIGGER fail").unwrap();
    let receipt = run.invoke(&args, Value::Null).unwrap();
    assert_eq!(receipt["transitions"], 1);
    assert_eq!(receipt["micro_usd"], status["cpu_ns"]);
    assert_eq!(receipt["transition_only_ns"], status["cpu_ns"]);
    assert_eq!(run.invoke(&args, Value::Null).unwrap(), receipt);
    assert!(
        run.invoke(&["settle-cpu", "default", "a", "1"], Value::Null)
            .is_err()
    );
    assert_eq!(
        run.invoke(&["settle-cpu", "default", "b", "1"], Value::Null)
            .unwrap()["transitions"],
        0
    );
}

#[test]
fn cold_resume_orders_tools_and_persists_final_usage_once() {
    let run = Run::new();
    let first = run.claim();
    assert!(run.claim().is_null());
    run.complete(
        &first,
        json!({"inference":[
            {"MessageDelta":{"text":"looking ","phase":"commentary"}},
            {"MessageDelta":{"text":"up"}},
            {"ToolCallCompleted":{"id":"a","name":"lookup","arguments":"{}"}},
            {"ToolCallCompleted":{"id":"b","name":"lookup","arguments":"{}"}},
            {"Completed":{"stop_reason":"tool_calls"}}
        ]}),
    )
    .unwrap();
    for id in ["a", "b"] {
        let job = run.claim();
        assert_eq!(job["effect"]["Tool"]["id"], id);
        assert!(
            run.complete(
                &job,
                json!({"tool":{"id":"wrong","result":"","is_error":false}})
            )
            .is_err()
        );
        run.complete(&job, json!({"tool":{"id":id,"result":id,"is_error":false}}))
            .unwrap();
    }
    let last = run.claim();
    let transcript = last["effect"]["Infer"]["transcript"].as_array().unwrap();
    assert_eq!(transcript.len(), 6);
    assert_eq!(transcript[1]["AssistantMessage"]["text"], "looking up");
    assert_eq!(transcript[1]["AssistantMessage"]["phase"], "commentary");
    assert_eq!(transcript[2]["ToolCall"]["id"], "a");
    assert_eq!(transcript[3]["ToolCall"]["id"], "b");
    assert_eq!(transcript[5]["ToolResult"]["result"], "b");
    let status = run.complete(&last, finish()).unwrap();
    assert_eq!(status["state"]["outcome"]["Completed"]["text"], "done");
    assert_eq!(status["revision"], 4);
    assert!(run.complete(&last, finish()).is_err());
    assert!(run.claim().is_null());
    assert_eq!(run.invoke(&["status", "one"], Value::Null).unwrap(), status);
    let total: i64 = run
        .db()
        .query_row(
            "SELECT sum(json_extract(usage,'$.total_tokens')) FROM transitions",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(total, 4);
    let items: String = run
        .db()
        .query_row("SELECT items FROM transitions WHERE revision=3", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&items).unwrap(),
        json!([{"AssistantMessage":{"text":"done"}}])
    );
    // Mimic a mixed settlement across the original and narrower meter scopes.
    run.db()
        .execute(
            "UPDATE transitions SET meter_version=1, cpu_ns=42 WHERE revision=0",
            [],
        )
        .unwrap();
    let receipt = run
        .invoke(&["settle-cpu", "default", "mixed", "1"], Value::Null)
        .unwrap();
    assert_eq!(
        receipt["cpu_ns"].as_i64().unwrap() - receipt["transition_only_ns"].as_i64().unwrap(),
        42
    );
}

#[test]
fn lost_worker_can_be_replaced_but_not_commit_late() {
    let run = Run::new();
    let lost = run.claim();
    run.invoke(&["reserve"], lost["lease"].clone()).unwrap();
    run.invoke(&["renew", "60"], lost["lease"].clone()).unwrap();
    run.db().execute("UPDATE runs SET ready_at=0", []).unwrap();
    let fresh = run.claim();
    assert!(run.invoke(&["reserve"], fresh["lease"].clone()).is_err());
    assert_eq!(fresh["lease"]["revision"], lost["lease"]["revision"]);
    assert_ne!(fresh["lease"]["token"], lost["lease"]["token"]);
    assert!(run.complete(&lost, finish()).is_err());
    assert!(run.invoke(&["renew", "60"], lost["lease"].clone()).is_err());
    run.complete(&fresh, finish()).unwrap();
}

#[test]
fn rollback_on_usage_failure_and_reject_incomplete_or_unauthorized_rounds() {
    let run = Run::new();
    let job = run.claim();
    assert!(run.complete(&job, json!({"inference":[]})).is_err());
    assert!(
        run.complete(
            &job,
            json!({"inference":[
                {"ToolCallCompleted":{"name":"other","id":"no","arguments":"{}"}},
                {"Completed":{"stop_reason":"tool_calls"}}
            ]})
        )
        .is_err()
    );
    run.db().execute_batch("CREATE TRIGGER fail BEFORE INSERT ON transitions BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    assert!(run.complete(&job, finish()).unwrap_err().contains("test"));
    let status = run.invoke(&["status", "one"], Value::Null).unwrap();
    assert_eq!(status["revision"], 0);
    assert_eq!(status["cpu_ns"], 0);
    run.db().execute_batch("DROP TRIGGER fail").unwrap();
    run.complete(&job, finish()).unwrap();
}
