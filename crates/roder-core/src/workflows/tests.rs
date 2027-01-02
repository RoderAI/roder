//! Workflows end to end: real threads and turns on a scripted model.

use std::sync::Mutex as StdMutex;
use std::time::Duration;

use futures::stream;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, InferenceCapabilities, InferenceEngine,
    InferenceEvent, InferenceEventStream, InferenceProviderContext, InferenceTurnContext,
    MessageDelta, ToolCallCompleted,
};
use roder_api::policy_mode::PolicyMode;
use roder_api::transcript::TranscriptItem;
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use serde_json::json;

use super::*;
use crate::runtime::RuntimeConfig;

const SCRIPT: &str = r#"/**
 * ---
 * name: sum
 * description: Work something out, then use the answer
 * phase: Ask
 * phase: Use
 * ---
 */
export default async function sum(args) {
  const first = await host.agent("AGENT what is 19 * 23?", { label: "Ask/sum", readonly: true }).wait();
  const second = await host.agent(`AGENT use ${first.text}`, { label: "Use/sum" }).wait();
  return `report: ${second.text} (${args?.query ?? "none"})`;
}
"#;

/// Agents get a fixed answer. Any other conversation calls the `workflow` tool
/// when its message is that call's JSON, and otherwise echoes what it was told.
#[derive(Default)]
struct ScriptedEngine {
    requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for ScriptedEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<roder_api::inference::ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_MOCK,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let last = request.transcript.last().cloned();
        self.requests.lock().unwrap().push(request);
        let text = match last {
            Some(TranscriptItem::UserMessage(message)) => message.text,
            Some(TranscriptItem::ToolResult(result)) => format!("tool said: {}", result.result),
            other => format!("{other:?}"),
        };
        if text.starts_with("AGENT hang") {
            std::future::pending::<()>().await;
        }
        let event = if text.starts_with('{') {
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: uuid::Uuid::new_v4().to_string(),
                name: "workflow".into(),
                arguments: text,
            })
        } else if text.starts_with("AGENT what") {
            message("437")
        } else if let Some(task) = text.strip_prefix("AGENT use ") {
            message(&format!("used {task}"))
        } else {
            message(&text)
        };
        let completed = InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some("stop".into()),
            provider_response_id: None,
        });
        Ok(Box::pin(stream::iter([Ok(event), Ok(completed)])))
    }
}

fn message(text: &str) -> InferenceEvent {
    InferenceEvent::MessageDelta(MessageDelta {
        text: text.to_string(),
        phase: None,
    })
}

struct Harness {
    runtime: Arc<Runtime>,
    requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
    dir: tempfile::TempDir,
}

impl Harness {
    fn new(mode: PolicyMode, configure: impl FnOnce(&mut RuntimeDynamicWorkflowConfig)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let engine = ScriptedEngine::default();
        let requests = engine.requests.clone();
        let mut builder = ExtensionRegistryBuilder::new();
        builder.inference_engine(Arc::new(engine));
        builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
            base_path: dir.path().join("threads"),
        }));
        std::fs::create_dir_all(dir.path().join("repo")).unwrap();
        let mut config = RuntimeConfig {
            workspace: Some(dir.path().join("repo").display().to_string()),
            policy_mode: mode,
            ..RuntimeConfig::default()
        };
        config.dynamic_workflows.data_dir = Some(dir.path().join("data"));
        configure(&mut config.dynamic_workflows);
        Self {
            runtime: Arc::new(Runtime::new(builder.build().unwrap(), config).unwrap()),
            requests,
            dir,
        }
    }

    fn save_script(&self, folder: &str) {
        let dir = self.dir.path().join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sum.js"), SCRIPT).unwrap();
    }

    async fn thread(&self) -> ThreadId {
        self.runtime.create_thread(None).await.unwrap().thread_id
    }

    /// Runs one turn and returns its final answer.
    async fn say(&self, thread_id: &ThreadId, message: &str) -> String {
        let mut events = self.runtime.subscribe_events();
        let turn_id = self.start(thread_id, message).await;
        let answer = self
            .runtime
            .turn_answer(&mut events, thread_id, &turn_id)
            .await
            .unwrap();
        answer.text
    }

    async fn start(&self, thread_id: &ThreadId, message: &str) -> TurnId {
        let request = StartTurnRequest {
            thread_id: thread_id.clone(),
            message: message.to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: self.runtime.workspace().display().to_string(),
            instructions: crate::default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        };
        self.runtime.start_turn(request).await.unwrap()
    }

    fn asked(&self, text: &str) -> Vec<AgentInferenceRequest> {
        let requests = self.requests.lock().unwrap();
        requests
            .iter()
            .filter(|request| {
                matches!(request.transcript.last(),
                    Some(TranscriptItem::UserMessage(message)) if message.text.starts_with(text))
            })
            .cloned()
            .collect()
    }
}

async fn eventually<T>(mut check: impl FnMut() -> Option<T>) -> T {
    for _ in 0..500 {
        if let Some(value) = check() {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never happened");
}

fn named(name: &str) -> StartWorkflowRequest {
    StartWorkflowRequest {
        thread_id: None,
        turn_id: None,
        workspace: None,
        script: WorkflowSelection::Named(name.into()),
        arguments: serde_json::Value::Null,
        agent_budget: None,
    }
}

#[tokio::test]
async fn a_background_run_reports_back_to_its_conversation() {
    let harness = Harness::new(PolicyMode::Bypass, |_| {});
    let parent = harness.thread().await;
    let call = json!({ "action": "run", "script": SCRIPT, "arguments": "why" }).to_string();

    let reply = harness.say(&parent, &call).await;
    assert!(reply.contains("Started workflow `sum`"), "{reply}");

    // The report starts a turn of its own, in the same conversation.
    let report = eventually(|| harness.asked("[Workflow sum finished").pop()).await;
    let Some(TranscriptItem::UserMessage(message)) = report.transcript.last() else {
        panic!("expected a message");
    };
    assert!(
        message.text.ends_with("report: used 437 (why)"),
        "{}",
        message.text
    );

    let runs = harness
        .runtime
        .workflows
        .list(&harness.runtime.workspace().display().to_string());
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].thread_id.as_ref(), Some(&parent));

    let agents = &runs[0].agents;
    let child = agents[0].thread_id.clone().unwrap();
    let metadata = harness
        .runtime
        .load_thread_metadata(&child)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(metadata.parent_thread_id.as_ref(), Some(&parent));
    assert!(metadata.tool_allowlist.contains(&"grep".to_string()));
    assert!(
        metadata
            .developer_instructions
            .unwrap()
            .contains("one agent in a workflow")
    );
    let child = agents[1].thread_id.clone().unwrap();
    let metadata = harness
        .runtime
        .load_thread_metadata(&child)
        .await
        .unwrap()
        .unwrap();
    assert!(
        metadata.tool_allowlist.is_empty(),
        "only readonly agents are limited"
    );
}

#[tokio::test]
async fn one_shot_sessions_wait_for_the_report() {
    let harness = Harness::new(PolicyMode::Bypass, |config| config.background = false);
    let parent = harness.thread().await;
    let call = json!({ "action": "run", "script": SCRIPT }).to_string();
    let reply = harness.say(&parent, &call).await;
    assert_eq!(reply, "tool said: report: used 437 (none)");
    assert!(
        harness.asked("[Workflow").is_empty(),
        "the turn already has the report"
    );
}

#[tokio::test]
async fn waiting_ends_when_the_run_pauses_at_its_budget() {
    let harness = Harness::new(PolicyMode::Bypass, |config| config.background = false);
    let parent = harness.thread().await;
    let call = json!({ "action": "run", "script": SCRIPT, "agent_budget": 1 }).to_string();
    let reply = harness.say(&parent, &call).await;
    assert!(reply.contains("budget of 1 agents"), "{reply}");
    assert!(reply.contains("/workflows resume"), "{reply}");
}

#[tokio::test]
async fn the_model_needs_approval_to_run_but_not_to_read_or_check() {
    let harness = Harness::new(PolicyMode::Default, |_| {});
    let parent = harness.thread().await;
    let guide = harness
        .say(&parent, &json!({ "action": "guide" }).to_string())
        .await;
    assert!(guide.contains("export default async function"));
    let call = json!({ "action": "check", "script": SCRIPT }).to_string();
    assert!(
        harness
            .say(&parent, &call)
            .await
            .contains("starting 2 agents")
    );
    let list = harness
        .say(&parent, &json!({ "action": "list" }).to_string())
        .await;
    assert!(list.contains("deep-research"));

    let mut events = harness.runtime.subscribe_events();
    let call = json!({ "action": "run", "script": SCRIPT }).to_string();
    let turn = harness.start(&parent, &call).await;
    let approval = loop {
        if let RoderEvent::ApprovalRequested(approval) = events.recv().await.unwrap().event {
            break approval;
        }
    };
    assert_eq!(approval.tool_name, "workflow");
    harness
        .runtime
        .resolve_tool_approval(&approval.approval_id, false)
        .await
        .unwrap();
    let answer = harness
        .runtime
        .turn_answer(&mut events, &parent, &turn)
        .await
        .unwrap();
    assert!(answer.text.contains("approval denied"), "{}", answer.text);
    assert!(harness.asked("AGENT").is_empty());
}

#[tokio::test]
async fn bad_scripts_are_refused_before_any_agent_starts() {
    let harness = Harness::new(PolicyMode::Bypass, |_| {});
    let parent = harness.thread().await;
    let broken = SCRIPT.replace("first.text", "first.nope.text");
    let call = json!({ "action": "run", "script": broken }).to_string();
    let reply = harness.say(&parent, &call).await;
    assert!(
        reply.contains("dry run") && reply.contains("TypeError"),
        "{reply}"
    );
    assert!(harness.asked("AGENT").is_empty());
}

#[tokio::test]
async fn project_workflows_ask_first_and_remember_always() {
    let harness = Harness::new(PolicyMode::Default, |_| {});
    harness.save_script("repo/.agents/workflows");
    let runtime = &harness.runtime;

    let run = runtime.start_workflow(named("sum")).await.unwrap();
    assert_eq!(run.status, WorkflowRunStatus::AwaitingApproval);
    let denied = runtime
        .approve_workflow(&run.run_id, WorkflowApprovalDecision::Deny, None)
        .await
        .unwrap();
    assert_eq!(denied.status, WorkflowRunStatus::Stopped);

    let run = runtime.start_workflow(named("sum")).await.unwrap();
    let always = WorkflowApprovalDecision::AlwaysForScriptAndWorkspace;
    runtime
        .approve_workflow(&run.run_id, always, None)
        .await
        .unwrap();
    let run = runtime.workflows.wait(&run.run_id).await.unwrap();
    assert_eq!(run.report.as_deref(), Some("report: used 437 (none)"));

    let run = runtime.start_workflow(named("sum")).await.unwrap();
    assert_eq!(run.status, WorkflowRunStatus::Running, "approved for good");
    runtime.workflows.wait(&run.run_id).await.unwrap();

    // An edited script is a different script.
    let path = harness.dir.path().join("repo/.agents/workflows/sum.js");
    std::fs::write(path, SCRIPT.replace("report:", "edited:")).unwrap();
    let run = runtime.start_workflow(named("sum")).await.unwrap();
    assert_eq!(run.status, WorkflowRunStatus::AwaitingApproval);
}

#[tokio::test]
async fn a_run_that_could_not_start_can_be_approved_again() {
    let harness = Harness::new(PolicyMode::Default, |_| {});
    harness.save_script("repo/.agents/workflows");
    let runtime = &harness.runtime;
    let run = runtime.start_workflow(named("sum")).await.unwrap();

    // A file where the data folder belongs, so nothing can be recorded.
    let data = harness.dir.path().join("data");
    let _ = std::fs::remove_dir_all(&data);
    std::fs::write(&data, "").unwrap();
    let once = WorkflowApprovalDecision::RunOnce;
    let mut events = runtime.subscribe_events();
    let failed = runtime.approve_workflow(&run.run_id, once, None).await;
    assert!(failed.is_err());

    std::fs::remove_file(&data).unwrap();
    runtime
        .approve_workflow(&run.run_id, once, None)
        .await
        .unwrap();
    let run = runtime.workflows.wait(&run.run_id).await.unwrap();
    assert_eq!(run.status, WorkflowRunStatus::Completed);

    let mut kinds = Vec::new();
    while let Ok(envelope) = events.try_recv() {
        kinds.push(envelope.event.kind());
    }
    kinds.retain(|kind| {
        ["approved", "approvalRequested", "started"]
            .iter()
            .any(|name| *kind == format!("workflows/{name}"))
    });
    assert_eq!(
        kinds,
        [
            "workflows/approved",
            "workflows/approvalRequested",
            "workflows/approved",
            "workflows/started"
        ]
    );
}

#[tokio::test]
async fn your_own_workflows_start_at_once() {
    let harness = Harness::new(PolicyMode::Default, |_| {});
    harness.save_script("data/workflows");
    let run = harness.runtime.start_workflow(named("sum")).await.unwrap();
    assert_eq!(run.status, WorkflowRunStatus::Running);
}

#[tokio::test]
async fn stopping_a_run_interrupts_its_agents() {
    let harness = Harness::new(PolicyMode::Bypass, |_| {});
    let hanging = SCRIPT.replace("what is 19 * 23?", "hang");
    let run = harness
        .runtime
        .start_workflow(StartWorkflowRequest {
            script: WorkflowSelection::Source(hanging),
            ..named("")
        })
        .await
        .unwrap();
    let always = WorkflowApprovalDecision::RunOnce;
    harness
        .runtime
        .approve_workflow(&run.run_id, always, None)
        .await
        .unwrap();
    eventually(|| harness.asked("AGENT hang").pop()).await;
    assert_eq!(harness.runtime.active_turn_count().await, 1);
    harness.runtime.workflows.stop(&run.run_id).await.unwrap();
    for _ in 0..200 {
        if harness.runtime.active_turn_count().await == 0 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the agent kept running");
}

#[tokio::test]
async fn shutting_down_leaves_a_run_to_resume_instead_of_recording_cancelled_answers() {
    let harness = Harness::new(PolicyMode::Bypass, |_| {});
    harness.save_script("data/workflows");
    let path = harness.dir.path().join("data/workflows/sum.js");
    std::fs::write(path, SCRIPT.replace("AGENT use", "AGENT hang")).unwrap();
    let run = harness.runtime.start_workflow(named("sum")).await.unwrap();
    eventually(|| harness.asked("AGENT hang").pop()).await;
    harness
        .runtime
        .drain_active_turns(Duration::from_secs(5))
        .await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let run = harness.runtime.workflows.get(&run.run_id).unwrap();
    assert_eq!(run.status, WorkflowRunStatus::Running);
    let journal = harness.dir.path().join("data/dynamic-workflows/runs");
    let journal = std::fs::read_to_string(journal.join(&run.run_id).join("journal.jsonl")).unwrap();
    assert_eq!(journal.lines().count(), 1, "{journal}");
}

#[tokio::test]
async fn turning_workflows_off_removes_the_tool() {
    let harness = Harness::new(PolicyMode::Bypass, |config| config.enabled = false);
    assert!(
        harness
            .runtime
            .start_workflow(named("deep-research"))
            .await
            .is_err()
    );
    let specs = harness.runtime.tool_specs().await;
    assert!(specs.iter().all(|spec| spec.name != "workflow"));
}
