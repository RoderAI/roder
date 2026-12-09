//! Bounds on runtime-injected nudges: the eval verification gate and the
//! tool-failure-streak notice. Each scenario drives a real turn with a scripted
//! engine and measures the user messages the runtime injected. Set
//! `NUDGE_DUMP_DIR` to write the injected messages out for token counting.

use std::sync::{Arc, Mutex};

use futures::stream;
use roder_api::catalog::PROVIDER_MOCK;
use roder_api::events::RoderEvent;
use roder_api::extension::{ExtensionRegistryBuilder, InferenceEngineId, ToolProviderId};
use roder_api::inference::{
    AgentInferenceRequest, CompletionMetadata, HostedWebSearchConfig, InferenceCapabilities,
    InferenceEngine, InferenceEvent, InferenceEventStream, InferenceProviderContext,
    InferenceTurnContext, MessageDelta, ModelDescriptor, RuntimeProfile, ToolCallCompleted,
};
use roder_api::policy_mode::PolicyMode;
use roder_api::tools::{
    ToolCall, ToolContributor, ToolExecutionContext, ToolExecutor, ToolResult, ToolSpec,
};
use roder_api::transcript::TranscriptItem;
use roder_core::{
    Runtime, RuntimeConfig, RuntimeReliabilityConfig, StartTurnRequest, default_instructions,
};
use serde_json::json;

const TASK: &str = "Fix the failing parser tests in crates/parser and make sure cargo test passes.";
const GATE_MARKER: &str = "Verification gate blocked final completion";
const SCRIPTED_TOOL_CALLS: usize = 200;
const FAILING_CALLS: usize = 100;

/// Bytes of runtime-injected user messages carried by one request.
fn nudge_bytes(request: &AgentInferenceRequest) -> usize {
    request
        .transcript
        .iter()
        .map(|item| match item {
            TranscriptItem::UserMessage(message)
                if message.text != TASK && !message.text.starts_with('<') =>
            {
                message.text.len()
            }
            _ => 0,
        })
        .sum()
}

fn dump(name: &str, messages: &[String]) {
    if let Ok(dir) = std::env::var("NUDGE_DUMP_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            format!("{dir}/{name}.json"),
            serde_json::to_string(messages).unwrap(),
        )
        .unwrap();
    }
}

#[tokio::test]
async fn eval_gate_prompts_are_capped_and_bounded_over_a_scripted_200_call_turn() {
    let engine = Arc::new(GateIgnoringEngine::default());
    // The reliability settings the CLI's eval profile applies
    // (`resolve_reliability_config`), so the eval-only empty-tool-call nudge
    // is counted too once the gate stops blocking.
    let runtime = runtime(
        engine.clone(),
        RuntimeProfile::Eval,
        RuntimeReliabilityConfig {
            continue_on_failure_limit: Some(true),
            empty_tool_call_nudges: 1,
            ..RuntimeReliabilityConfig::default()
        },
    );
    let outcome = run_turn(&runtime, "thread-gate-budget").await;
    assert_eq!(outcome.failure, None);

    let injected = &outcome.injected;
    let gates: Vec<&String> = injected
        .iter()
        .filter(|text| text.contains(GATE_MARKER))
        .collect();
    let total: usize = injected.iter().map(String::len).sum();
    let resent = *engine.resent_bytes.lock().unwrap();
    let tool_calls = engine.progress.lock().unwrap().0;
    eprintln!(
        "GATE_RUNTIME injections={} gate_prompts={} total_bytes={total} max_bytes={} resent_bytes={resent} tool_calls={tool_calls}",
        injected.len(),
        gates.len(),
        injected.iter().map(String::len).max().unwrap_or(0),
    );
    dump("gate-runtime", injected);

    // Before the cap: 20 gate prompts, 569,441 bytes (150,786 o200k tokens),
    // and 31.2 MB of them re-sent across the turn's requests; the gate always
    // pre-empted the empty-tool-call nudge. Now the gate prompts twice, the
    // third unverified answer gets the one eval nudge, and the fourth ends
    // the turn.
    assert_eq!(gates.len(), 2);
    assert_eq!(injected.len(), 3);
    assert!(!injected[2].contains(GATE_MARKER));
    assert!(total < 4_500, "injected messages used {total} bytes");
    assert!(resent < 120_000, "injected messages re-sent {resent} bytes");
    assert_eq!(tool_calls, 40);
}

#[tokio::test]
async fn interactive_100_failure_turn_gets_one_streak_notice() {
    let engine = Arc::new(FailingCallsEngine::default());
    let runtime = runtime(
        engine.clone(),
        RuntimeProfile::Interactive,
        RuntimeReliabilityConfig::default(),
    );
    let outcome = run_turn(&runtime, "thread-failure-budget").await;
    assert_eq!(outcome.failure, None);

    let injected = &outcome.injected;
    let resent = *engine.resent_bytes.lock().unwrap();
    eprintln!(
        "RELIABILITY_RUNTIME injections={} total_bytes={} resent_bytes={resent}",
        injected.len(),
        injected.iter().map(String::len).sum::<usize>(),
    );
    dump("reliability-runtime", injected);

    // Before: 20 copies of the 54-token continuation prompt (5,560 bytes,
    // 269,660 bytes re-sent). Now one factual notice for the single streak.
    assert_eq!(
        injected,
        &vec![
            "[tool failures] The last 5 tool calls failed. 5 of 128 allowed tool failures used this turn."
                .to_string()
        ]
    );
    assert_eq!(*engine.calls.lock().unwrap(), FAILING_CALLS);
    assert!(resent < 10_000, "notices re-sent {resent} bytes");
}

#[tokio::test]
async fn interactive_turn_stops_at_failure_limit_when_continuation_is_off() {
    let engine = Arc::new(FailingCallsEngine::default());
    let runtime = runtime(
        engine.clone(),
        RuntimeProfile::Interactive,
        RuntimeReliabilityConfig {
            continue_on_failure_limit: Some(false),
            ..RuntimeReliabilityConfig::default()
        },
    );
    let outcome = run_turn(&runtime, "thread-failure-stop").await;
    assert_eq!(outcome.failure.as_deref(), Some("reliability_limit"));
    assert!(outcome.injected.is_empty());
    assert_eq!(*engine.calls.lock().unwrap(), 5);
}

struct TurnOutcome {
    /// Every user message the runtime appended during the turn, except the
    /// task and context blocks.
    injected: Vec<String>,
    /// `error_kind` of a failed turn.
    failure: Option<String>,
}

/// Runs one turn until it completes or fails.
async fn run_turn(runtime: &Arc<Runtime>, thread_id: &str) -> TurnOutcome {
    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.to_string(),
            message: TASK.to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: std::env::current_dir().unwrap().display().to_string(),
            instructions: default_instructions(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();
    let mut injected = Vec::new();
    loop {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(30), events.recv())
            .await
            .expect("turn did not finish")
            .expect("event stream lagged");
        match envelope.event {
            RoderEvent::TranscriptItemAppended(appended) if appended.thread_id == thread_id => {
                if let Some(TranscriptItem::UserMessage(message)) = appended.item
                    && message.text != TASK
                    && !message.text.starts_with('<')
                {
                    injected.push(message.text);
                }
            }
            RoderEvent::TurnFailed(failed) if failed.thread_id == thread_id => {
                return TurnOutcome {
                    injected,
                    failure: Some(failed.error_kind.unwrap_or_default()),
                };
            }
            RoderEvent::TurnCompleted(completed) if completed.thread_id == thread_id => {
                return TurnOutcome {
                    injected,
                    failure: None,
                };
            }
            _ => {}
        }
    }
}

fn runtime(
    engine: Arc<dyn InferenceEngine>,
    runtime_profile: RuntimeProfile,
    reliability: RuntimeReliabilityConfig,
) -> Arc<Runtime> {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.tool_contributor(Arc::new(ScriptedTools));
    Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                hosted_web_search: HostedWebSearchConfig::disabled(),
                runtime_profile,
                reliability,
                policy_mode: PolicyMode::Bypass,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    )
}

fn final_message(text: &str) -> InferenceEventStream {
    Box::pin(stream::iter(vec![
        Ok(InferenceEvent::MessageDelta(MessageDelta {
            text: text.to_string(),
            phase: None,
        })),
        Ok(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some("stop".to_string()),
            provider_response_id: None,
        })),
    ]))
}

fn tool_call(id: String, name: &str, arguments: serde_json::Value) -> InferenceEventStream {
    Box::pin(stream::iter(vec![
        Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
            id,
            name: name.to_string(),
            arguments: arguments.to_string(),
        })),
        Ok(InferenceEvent::Completed(CompletionMetadata {
            stop_reason: Some("tool_calls".to_string()),
            provider_response_id: None,
        })),
    ]))
}

/// Works through 200 tool calls (an edit every fifth call, commands otherwise),
/// tries to finish after every tenth call without verifying, and only calls
/// `verification_review` once all 200 calls are done.
#[derive(Default)]
struct GateIgnoringEngine {
    /// (tool calls made, tool-call count at the last attempt to finish)
    progress: Mutex<(usize, usize)>,
    /// Injected-message bytes summed over every request of the turn.
    resent_bytes: Mutex<usize>,
}

#[async_trait::async_trait]
impl InferenceEngine for GateIgnoringEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        *self.resent_bytes.lock().unwrap() += nudge_bytes(&request);
        let mut progress = self.progress.lock().unwrap();
        let (done, attempted_at) = *progress;
        match request.transcript.last() {
            Some(TranscriptItem::ToolResult(result))
                if result.name.as_deref() == Some("verification_review") =>
            {
                return Ok(final_message("verified and done"));
            }
            Some(TranscriptItem::UserMessage(message))
                if done >= SCRIPTED_TOOL_CALLS && message.text.contains(GATE_MARKER) =>
            {
                return Ok(tool_call(
                    "verify".to_string(),
                    "verification_review",
                    json!({"status": "completed"}),
                ));
            }
            _ => {}
        }
        if done >= SCRIPTED_TOOL_CALLS
            || (done > 0 && done.is_multiple_of(10) && attempted_at != done)
        {
            progress.1 = done;
            return Ok(final_message("done"));
        }
        let next = done + 1;
        progress.0 = next;
        if next.is_multiple_of(5) {
            Ok(tool_call(
                format!("call-{next}"),
                "write_file",
                json!({"path": format!("crates/parser/src/file_{}.rs", next % 7), "content": "x"}),
            ))
        } else {
            let cmd = if next.is_multiple_of(4) {
                "cargo test -p parser"
            } else {
                "cargo build -p parser"
            };
            Ok(tool_call(
                format!("call-{next}"),
                "exec_command",
                json!({"cmd": cmd}),
            ))
        }
    }
}

/// Calls a failing tool 100 times in a row, then answers.
#[derive(Default)]
struct FailingCallsEngine {
    calls: Mutex<usize>,
    resent_bytes: Mutex<usize>,
}

#[async_trait::async_trait]
impl InferenceEngine for FailingCallsEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(Vec::new())
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        *self.resent_bytes.lock().unwrap() += nudge_bytes(&request);
        let mut calls = self.calls.lock().unwrap();
        if *calls >= FAILING_CALLS {
            return Ok(final_message("giving up"));
        }
        *calls += 1;
        Ok(tool_call(format!("fail-{calls}"), "unstable", json!({})))
    }
}

struct ScriptedTools;

impl ToolContributor for ScriptedTools {
    fn id(&self) -> ToolProviderId {
        "test-scripted-tools".to_string()
    }

    fn contribute(&self, registry: &mut roder_api::tools::ToolRegistry) -> anyhow::Result<()> {
        for name in [
            "write_file",
            "exec_command",
            "verification_review",
            "unstable",
        ] {
            registry.register(Arc::new(ScriptedTool(name)))?;
        }
        Ok(())
    }
}

struct ScriptedTool(&'static str);

#[async_trait::async_trait]
impl ToolExecutor for ScriptedTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: self.0.to_string(),
            description: format!("scripted {}", self.0),
            parameters: json!({"type": "object", "additionalProperties": true}),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let args = &call.arguments;
        let (text, is_error) = match self.0 {
            "write_file" => (
                format!("Wrote {}", args["path"].as_str().unwrap_or_default()),
                false,
            ),
            "exec_command" if args["cmd"].as_str() == Some("cargo test -p parser") => (
                format!(
                    "running 12 tests\n{}test result: ok. 12 passed; 0 failed",
                    "test parser::tests::case ... ok\n".repeat(12)
                ),
                false,
            ),
            "exec_command" => (
                format!(
                    "   Compiling parser v0.1.0\n{}    Finished dev profile",
                    "warning: unused variable `x` --> crates/parser/src/lib.rs:12:9\n".repeat(6)
                ),
                false,
            ),
            "verification_review" => ("Verification completed".to_string(), false),
            _ => ("simulated failure".to_string(), true),
        };
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text,
            data: json!({}),
            is_error,
        })
    }
}
