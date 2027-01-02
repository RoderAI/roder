use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use roder_api::dynamic_workflows::*;
use roder_api::events::{RoderEvent, ThreadId};
use roder_api::inference::TokenUsage;
use roder_dynamic_workflows::*;
use serde_json::{Value, json};

/// Answers each prompt with a function, after an optional delay in the prompt
/// (`"slow:"`), and records every prompt it was sent.
struct FakeHost {
    answer: fn(&str) -> Result<String, AgentError>,
    asked: Mutex<Vec<String>>,
    events: Mutex<Vec<RoderEvent>>,
    finished: Mutex<Vec<WorkflowRun>>,
}

struct FakeAgent(Arc<FakeHost>);

impl FakeHost {
    fn new(answer: fn(&str) -> Result<String, AgentError>) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: Mutex::default(),
            events: Mutex::default(),
            finished: Mutex::default(),
        })
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    async fn was_asked(&self, prompt: &str) {
        for _ in 0..1000 {
            if self.asked().iter().any(|asked| asked == prompt) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("no agent was asked {prompt:?}; asked: {:?}", self.asked());
    }

    fn kinds(&self) -> Vec<&'static str> {
        let events = self.events.lock().unwrap();
        events.iter().map(|event| event.kind()).collect()
    }
}

struct Host(Arc<FakeHost>);

#[async_trait::async_trait]
impl WorkflowHost for Host {
    async fn start_agent(
        &self,
        _run: &WorkflowRun,
        _request: &AgentRequest,
    ) -> anyhow::Result<Box<dyn WorkflowAgent>> {
        Ok(Box::new(FakeAgent(self.0.clone())))
    }

    async fn emit(&self, event: RoderEvent) {
        self.0.events.lock().unwrap().push(event);
    }

    async fn finished(&self, run: &WorkflowRun) {
        self.0.finished.lock().unwrap().push(run.clone());
    }
}

#[async_trait::async_trait]
impl WorkflowAgent for FakeAgent {
    fn thread_id(&self) -> Option<ThreadId> {
        Some("child".into())
    }

    fn model(&self) -> Option<String> {
        Some("fake".into())
    }

    async fn ask(&mut self, message: &str) -> Result<AgentReply, AgentError> {
        self.0.asked.lock().unwrap().push(message.to_string());
        if message.starts_with("slow") {
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        if message.starts_with("hang") {
            std::future::pending::<()>().await;
        }
        Ok(AgentReply {
            text: (self.0.answer)(message)?,
            usage: Some(TokenUsage::new(10, 5, 15)),
        })
    }
}

fn script(body: &str) -> WorkflowScript {
    let source = format!(
        "/**\n * ---\n * name: test\n * description: A test\n * phase: One\n * phase: Two\n * ---\n */\n\
         export default async function test(args) {{\n{body}\n}}\n"
    );
    parse_workflow_script(&source, WorkflowScriptSourceKind::Generated, None).unwrap()
}

fn new_run(body: &str, arguments: Value, limits: WorkflowRunLimits) -> WorkflowRun {
    NewWorkflowRun {
        thread_id: Some("parent".into()),
        turn_id: None,
        workspace: "/repo".into(),
        script: script(body),
        arguments,
        limits,
    }
    .into_run()
    .unwrap()
}

async fn finish(host: &Arc<FakeHost>, body: &str, limits: WorkflowRunLimits) -> WorkflowRun {
    let dir = tempfile::tempdir().unwrap();
    let manager = WorkflowManager::new(dir.path().into());
    let run = new_run(body, json!({ "n": 2 }), limits);
    let run = manager
        .start(Arc::new(Host(host.clone())), run, true)
        .unwrap();
    manager.wait(&run.run_id).await.unwrap()
}

async fn until(manager: &WorkflowManager, run_id: &str, status: WorkflowRunStatus) -> WorkflowRun {
    for _ in 0..200 {
        let run = manager.get(run_id).unwrap();
        if run.status == status {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never {status:?}: {:?}", manager.get(run_id));
}

#[tokio::test]
async fn scripts_see_real_answers_and_can_act_on_them() {
    let host = FakeHost::new(|prompt| {
        Ok(match prompt {
            "what is 19 * 23?" => "437".into(),
            other => format!("[{other}]"),
        })
    });
    let run = finish(
        &host,
        r#"const first = await host.agent("what is 19 * 23?", { label: "One/sum" }).wait();
           const next = first.text === "437" ? "right" : "wrong";
           const rest = await Promise.all(
             ["slow " + next, first.text + args.n].map((prompt) =>
               host.agent(prompt, { label: "Two/" + prompt, readonly: true }).wait()));
           return rest.map((answer) => answer.text).join();"#,
        WorkflowRunLimits::default(),
    )
    .await;

    assert_eq!(run.status, WorkflowRunStatus::Completed, "{:?}", run.error);
    assert_eq!(run.report.as_deref(), Some("[slow right],[4372]"));
    let summary = run.summary();
    assert_eq!(summary.completed_agent_count, 3);
    assert_eq!(summary.completed_phase_count, 2);
    assert_eq!(summary.usage.unwrap().total_tokens, 45);
    assert_eq!(run.agents[1].phase_id, "Two");
    assert!(run.agents[1].readonly);
    assert_eq!(run.agents[0].answer.as_deref(), Some("437"));
    assert_eq!(host.finished.lock().unwrap().len(), 1);

    let kinds = host.kinds();
    assert_eq!(
        kinds[..3],
        [
            "workflows/started",
            "workflows/phaseStarted",
            "workflows/agentQueued"
        ]
    );
    assert_eq!(kinds.last(), Some(&"workflows/completed"));
    let phases: Vec<_> = kinds
        .iter()
        .filter_map(|kind| kind.strip_prefix("workflows/phase"))
        .collect();
    assert_eq!(phases, ["Started", "Completed", "Started", "Completed"]);
}

#[tokio::test]
async fn failed_agents_are_reported_to_the_script() {
    let host = FakeHost::new(|_| Err(AgentError::Failed("no credits".into())));
    let run = finish(
        &host,
        r#"const a = await host.agent("x").wait(); return `${a.status}: ${a.text}`;"#,
        WorkflowRunLimits::default(),
    )
    .await;
    assert_eq!(run.report.as_deref(), Some("failed: no credits"));
    assert_eq!(run.summary().failed_agent_count, 1);
    assert!(host.kinds().contains(&"workflows/agentFailed"));
}

#[tokio::test]
async fn script_errors_fail_the_run() {
    for (body, problem) in [
        ("null.missing", "TypeError"),
        ("for (;;) {}", "maximum number of iteration"),
        ("await new Promise(() => {})", "never happens"),
        ("return Date.now()", "repeat the same steps"),
        ("Math.random = () => 4; return 1", "TypeError"),
        ("await import('/etc/hosts')", "Error"),
        ("host.agent('x', { lane: 'scout' })", "no option \"lane\""),
        ("return fetch('https://x.ai')", "fetch is not defined"),
    ] {
        let host = FakeHost::new(|_| Ok("ok".into()));
        let run = finish(&host, body, WorkflowRunLimits::default()).await;
        assert_eq!(
            run.status,
            WorkflowRunStatus::Failed,
            "{body}: {:?}",
            run.report
        );
        let error = run.error.unwrap();
        assert!(error.contains(problem), "{body}: {error}");
        assert!(host.asked().is_empty());
    }
}

#[tokio::test]
async fn structured_answers_get_one_correction() {
    const BODY: &str = r#"const a = await host.agent("rate it", { schema: {
        type: "object", required: ["score"], properties: { score: { type: "integer" } } } }).wait();
        return a.status === "completed" ? a.structured.score + 1 : a.text;"#;
    let host = FakeHost::new(|prompt| {
        Ok(if prompt.starts_with("rate it") {
            "About seven.".into()
        } else {
            "```json\n{\"score\": 7}\n```".into()
        })
    });
    let run = finish(&host, BODY, WorkflowRunLimits::default()).await;
    assert_eq!(run.report.as_deref(), Some("8"));
    assert_eq!(host.asked().len(), 2);
    assert_eq!(run.summary().usage.unwrap().total_tokens, 30);

    let host = FakeHost::new(|_| Ok("{\"score\": \"high\"}".into()));
    let run = finish(&host, BODY, WorkflowRunLimits::default()).await;
    assert!(run.report.unwrap().contains("does not match the schema"));
    assert_eq!(host.asked().len(), 2);
}

#[tokio::test]
async fn a_run_pauses_at_its_budget_until_it_is_raised() {
    let dir = tempfile::tempdir().unwrap();
    let manager = WorkflowManager::new(dir.path().into());
    let host = FakeHost::new(|prompt| Ok(prompt.into()));
    let limits = WorkflowRunLimits {
        max_agents_per_run: 2,
        ..Default::default()
    };
    let run = new_run(
        r#"const all = await Promise.all([1, 2, 3, 4].map((i) => host.agent("job " + i).wait()));
           return all.map((a) => a.text).join();"#,
        Value::Null,
        limits,
    );
    let api: Arc<dyn WorkflowHost> = Arc::new(Host(host.clone()));
    let id = manager.start(api.clone(), run, false).unwrap().run_id;

    let paused = manager.wait_or_pause(&id).await.unwrap();
    assert!(paused.pause_reason.unwrap().contains("budget of 2"));
    until(&manager, &id, WorkflowRunStatus::Paused).await;
    for _ in 0..200 {
        if host.asked().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let mut asked = host.asked();
    asked.sort();
    assert_eq!(
        asked,
        ["job 1", "job 2"],
        "the budget goes to the first calls"
    );
    for budget in [None, Some(2), Some(0), Some(5000)] {
        assert!(
            manager.resume(api.clone(), &id, budget).await.is_err(),
            "{budget:?}"
        );
    }
    manager.resume(api, &id, Some(4)).await.unwrap();
    let run = manager.wait(&id).await.unwrap();
    assert_eq!(run.report.as_deref(), Some("job 1,job 2,job 3,job 4"));
    // Whoever waited was told about the pause, so the end is reported.
    for _ in 0..200 {
        if !host.finished.lock().unwrap().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("the end was never reported");
}

#[tokio::test]
async fn pausing_holds_back_new_agents_and_stopping_ends_running_ones() {
    let dir = tempfile::tempdir().unwrap();
    let manager = WorkflowManager::new(dir.path().into());
    let host = FakeHost::new(|prompt| Ok(prompt.into()));
    let api: Arc<dyn WorkflowHost> = Arc::new(Host(host.clone()));
    let run = new_run(
        r#"await host.agent("slow one").wait(); await host.agent("hang").wait();"#,
        Value::Null,
        Default::default(),
    );
    let id = manager.start(api.clone(), run, true).unwrap().run_id;
    manager.pause(&id, None).await.unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(!host.asked().contains(&"hang".to_string()));
    manager.resume(api, &id, None).await.unwrap();
    host.was_asked("hang").await;
    let run = manager.stop(&id).await.unwrap();
    assert_eq!(run.status, WorkflowRunStatus::Stopped);
    assert_eq!(run.agents[1].status, WorkflowAgentStatus::Cancelled);
    assert!(manager.stop(&id).await.is_err());
}

#[tokio::test]
async fn agents_and_runs_time_out() {
    let limits = |agent, run| WorkflowRunLimits {
        default_agent_timeout_seconds: agent,
        default_run_timeout_seconds: run,
        ..Default::default()
    };
    let body = r#"return (await host.agent("hang").wait()).text;"#;
    let host = FakeHost::new(|_| Ok(String::new()));
    let run = finish(&host, body, limits(1, 60)).await;
    assert!(
        run.report
            .unwrap()
            .contains("did not finish within 1 seconds")
    );
    assert_eq!(run.agents[0].status, WorkflowAgentStatus::Timeout);
    let run = finish(&host, body, limits(60, 1)).await;
    assert_eq!(run.status, WorkflowRunStatus::Failed);
}

/// Copies a live run's files, as a crash would leave them, into a new store.
fn crash(from: &std::path::Path, run_id: &str) -> tempfile::TempDir {
    let to = tempfile::tempdir().unwrap();
    let dir = to.path().join("runs").join(run_id);
    std::fs::create_dir_all(&dir).unwrap();
    for file in ["run.json", "journal.jsonl"] {
        std::fs::copy(from.join("runs").join(run_id).join(file), dir.join(file)).unwrap();
    }
    to
}

#[tokio::test]
async fn an_interrupted_run_replays_its_answers_and_continues() {
    // The chains finish out of order, so a replay that ignored the order of
    // answers would ask for the follow-ups in a different sequence.
    const BODY: &str = r#"const chains = await Promise.all(["slow a", "b"].map(async (name) => {
          const first = await host.agent(name).wait();
          return (await host.agent(first.text + " again").wait()).text;
        }));
        const last = await host.agent("hang").wait();
        return chains.join() + last.text;"#;
    let dir = tempfile::tempdir().unwrap();
    let manager = WorkflowManager::new(dir.path().into());
    let host = FakeHost::new(|prompt| Ok(prompt.to_uppercase()));
    let run = new_run(BODY, Value::Null, Default::default());
    let id = manager
        .start(Arc::new(Host(host.clone())), run, true)
        .unwrap()
        .run_id;
    host.was_asked("hang").await;
    let other = WorkflowManager::new(dir.path().into());
    assert_eq!(other.get(&id).unwrap().status, WorkflowRunStatus::Running);
    assert!(
        other
            .stop(&id)
            .await
            .unwrap_err()
            .to_string()
            .contains("another Roder")
    );

    let copy = crash(dir.path(), &id);
    // A torn last line is an answer the script never saw.
    let journal = copy.path().join("runs").join(&id).join("journal.jsonl");
    let mut text = std::fs::read_to_string(&journal).unwrap();
    assert_eq!(text.lines().count(), 4);
    text.push_str("{\"seq\":4,\"requ");
    std::fs::write(&journal, text).unwrap();

    let manager = WorkflowManager::new(copy.path().into());
    let found = manager.list("/repo");
    assert_eq!(found[0].status, WorkflowRunStatus::Interrupted);
    assert!(manager.list("/elsewhere").is_empty());
    let host = FakeHost::new(|prompt| Ok(prompt.to_uppercase()));
    let api: Arc<dyn WorkflowHost> = Arc::new(Host(host.clone()));
    manager.resume(api, &id, None).await.unwrap();
    host.was_asked("hang").await;
    assert_eq!(host.asked(), ["hang"], "answered agents must not run again");
    let run = manager.get(&id).unwrap();
    assert_eq!(run.agents.len(), 5);
    let ids: HashMap<_, _> = run.agents.iter().map(|a| (&a.agent_id, a)).collect();
    assert_eq!(ids.len(), 5);
    manager.stop(&id).await.unwrap();
}

#[tokio::test]
async fn a_changed_script_cannot_reuse_recorded_answers() {
    let dir = tempfile::tempdir().unwrap();
    let manager = WorkflowManager::new(dir.path().into());
    let host = FakeHost::new(|prompt| Ok(prompt.into()));
    let run = new_run(
        r#"await host.agent("first").wait(); await host.agent("hang").wait();"#,
        Value::Null,
        Default::default(),
    );
    let api: Arc<dyn WorkflowHost> = Arc::new(Host(host.clone()));
    let id = manager.start(api.clone(), run, true).unwrap().run_id;
    host.was_asked("hang").await;
    let copy = crash(dir.path(), &id);
    let path = copy.path().join("runs").join(&id).join("run.json");
    let edited = std::fs::read_to_string(&path)
        .unwrap()
        .replace("first", "other");
    std::fs::write(&path, edited).unwrap();

    let manager = WorkflowManager::new(copy.path().into());
    manager.resume(api, &id, None).await.unwrap();
    let run = manager.wait(&id).await.unwrap();
    assert!(run.error.unwrap().contains("different path"));
}

#[tokio::test]
async fn checks_run_the_script_on_sample_answers() {
    let check = |body: &str| {
        let script = script(body);
        async move { check_workflow(&script, &Value::Null).await }
    };
    let schema = r#"{ type: "object", properties: { items: { type: "array", items: { type: "string" } } } }"#;
    let good = format!(
        r#"const a = await host.agent("x", {{ schema: {schema} }}).wait();
           for (const item of a.structured.items) await host.agent(item).wait();"#
    );
    assert_eq!(check(&good).await.unwrap().agents, 3);
    for (body, problem) in [
        (
            r#"JSON.parse((await host.agent("x").wait()).text)"#,
            "SyntaxError",
        ),
        (
            r#"for (;;) await host.agent("x").wait()"#,
            "at most 1024 agents",
        ),
        (
            r#"await host.agent("x", { schema: { type: "nope" } }).wait()"#,
            "not a valid JSON Schema",
        ),
        ("return (", "SyntaxError"),
    ] {
        let error = check(body).await.unwrap_err().to_string();
        assert!(error.contains(problem), "{body}: {error}");
    }
}

#[tokio::test]
async fn deep_research_reports_only_claims_that_were_verified() {
    let host = FakeHost::new(|prompt| {
        let json = |value: Value| Ok(format!("```json\n{value}\n```"));
        if prompt.starts_with("Split this") {
            json(json!({ "parts": ["speed", "cost"] }))
        } else if prompt.starts_with("Research this") {
            let part = if prompt.contains("\"part\": \"speed\"") {
                "fast"
            } else {
                "cheap"
            };
            json(json!({
                "claims": [
                    { "claim": format!("It is {part}"), "evidence": "e", "sources": [format!("https://{part}.test")] },
                    { "claim": format!("It is magically {part}"), "evidence": "e", "sources": ["https://blog.test"] }
                ],
                "gaps": []
            }))
        } else if prompt.starts_with("Check this") {
            let verdict = if prompt.contains("magically") {
                "unsupported"
            } else {
                "supported"
            };
            json(json!({ "verdict": verdict, "reason": "checked" }))
        } else {
            assert!(prompt.contains("\"supported\""));
            let (supported, rest) = prompt.split_once("\"rejected\"").unwrap();
            assert!(!supported.contains("magically"));
            assert!(rest.contains("magically"));
            Ok("It is fast [1] and cheap [2].".into())
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let manager = WorkflowManager::new(dir.path().into());
    let run = NewWorkflowRun {
        thread_id: None,
        turn_id: None,
        workspace: "/repo".into(),
        script: built_in_workflows().remove(0),
        arguments: workflow_arguments("Is it any good?"),
        limits: Default::default(),
    };
    let run = manager
        .start(Arc::new(Host(host)), run.into_run().unwrap(), false)
        .unwrap();
    let run = manager.wait(&run.run_id).await.unwrap();
    assert_eq!(run.error, None);
    let report = run.report.clone().unwrap();
    assert!(
        report.contains("1. https://fast.test\n2. https://cheap.test"),
        "{report}"
    );
    assert!(!report.contains("blog.test"), "{report}");
    assert!(report.ends_with("2 of 4 claims held up when checked."));
    assert!(run.agents.iter().all(|agent| agent.readonly));
    assert_eq!(run.summary().completed_phase_count, 4);

    let script = built_in_workflows().remove(0);
    check_workflow(&script, &json!({ "query": "q" }))
        .await
        .unwrap();
    let empty = check_workflow(&script, &Value::Null).await.unwrap_err();
    assert!(empty.to_string().contains("Give a question"));
}

#[test]
fn arguments_follow_the_documented_shapes() {
    assert_eq!(workflow_arguments("  "), Value::Null);
    assert_eq!(workflow_arguments("{\"a\": 1}"), json!({ "a": 1 }));
    for text in ["how errors are reported", "42"] {
        assert_eq!(
            workflow_arguments(text),
            json!({ "query": text, "objective": text })
        );
    }
}
