//! The compaction threshold is checked against the provider's reported input
//! tokens when a provider reports them, and against the plain chars/4
//! estimate otherwise.
//!
//! The scripted provider counts like a tokenizer on digit-heavy output: two
//! characters per token, plus a fixed cost for instructions and tool schemas
//! that the plain estimate never sees.

use super::*;

const PROVIDER: &str = "custom-responses";
const WINDOW: u32 = 16_384;
/// 90% of the window: the default threshold for a custom provider.
const THRESHOLD: u32 = 14_745;
const REQUEST_OVERHEAD_TOKENS: u32 = 5_000;
const TOOL_ROUNDS: usize = 20;

#[derive(Clone, Copy, PartialEq)]
enum ReportedUsage {
    /// Prompt tokens of the one request, as most providers report.
    PerRequest,
    /// No usage event at all.
    Missing,
    /// An agent-loop provider: one bare usage event per inner request, then
    /// prompt tokens summed over its requests with `context_tokens` set.
    AgentLoop,
}

#[derive(Debug, Clone, Copy)]
struct SampledRequest {
    /// What the scripted provider counts for the request.
    tokens: u32,
    compacted: bool,
}

struct DigitRoundsEngine {
    usage: ReportedUsage,
    sampled: Arc<StdMutex<Vec<SampledRequest>>>,
}

fn provider_tokens(request: &AgentInferenceRequest) -> u32 {
    let chars: usize = request
        .transcript
        .iter()
        .map(crate::compaction::item_text_len)
        .sum();
    REQUEST_OVERHEAD_TOKENS + (chars / 2) as u32
}

#[async_trait::async_trait]
impl InferenceEngine for DigitRoundsEngine {
    fn id(&self) -> String {
        PROVIDER.to_string()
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
        let text = |text: &str| {
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: text.to_string(),
                phase: None,
            }))
        };
        let completed = |stop_reason: &str| {
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some(stop_reason.to_string()),
                provider_response_id: None,
            }))
        };
        if request.metadata["roderCompactionSummary"] == true {
            return Ok(Box::pin(stream::iter(vec![
                text("The digits tool was run repeatedly; nothing else happened."),
                completed("stop"),
            ])));
        }
        let tokens = provider_tokens(&request);
        let round = {
            let mut sampled = self.sampled.lock().unwrap();
            sampled.push(SampledRequest {
                tokens,
                compacted: request
                    .transcript
                    .iter()
                    .any(|item| matches!(item, TranscriptItem::ContextCompaction(_))),
            });
            sampled.len()
        };
        let mut events = if round <= TOOL_ROUNDS {
            vec![Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: format!("digits-{round}"),
                name: "digits".to_string(),
                arguments: "{}".to_string(),
            }))]
        } else {
            vec![text("done")]
        };
        match self.usage {
            ReportedUsage::PerRequest => events.push(Ok(InferenceEvent::Usage(TokenUsage::new(
                tokens,
                20,
                tokens + 20,
            )))),
            ReportedUsage::Missing => {}
            ReportedUsage::AgentLoop => {
                // Each inner request is reported bare, as Claude Code does;
                // only the final summed event carries `context_tokens`.
                events.push(Ok(InferenceEvent::Usage(TokenUsage::new(
                    tokens,
                    20,
                    tokens + 20,
                ))));
                events.push(Ok(InferenceEvent::Usage(
                    TokenUsage::new(tokens * 40, 20, tokens * 40 + 20)
                        .with_context_tokens(Some(tokens + 20)),
                )));
            }
        }
        events.push(completed(if round <= TOOL_ROUNDS {
            "tool_use"
        } else {
            "stop"
        }));
        Ok(Box::pin(stream::iter(events)))
    }
}

struct DigitsContributor;

impl ToolContributor for DigitsContributor {
    fn id(&self) -> String {
        "test-digits".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(DigitsTool))
    }
}

struct DigitsTool;

#[async_trait::async_trait]
impl ToolExecutor for DigitsTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "digits".to_string(),
            description: "Print numbers.".to_string(),
            parameters: serde_json::json!({ "type": "object", "properties": {} }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            // Digit-heavy output: the scripted provider counts twice the
            // plain estimate for it.
            text: "1234567\n".repeat(500),
            data: serde_json::Value::Null,
            is_error: false,
        })
    }
}

struct CalibrationRun {
    sampled: Vec<SampledRequest>,
    calibrated: bool,
}

impl CalibrationRun {
    /// Requests sent before the first compaction.
    fn before_first_compaction(&self) -> &[SampledRequest] {
        let end = self
            .sampled
            .iter()
            .position(|request| request.compacted)
            .expect("the turn compacts");
        &self.sampled[..end]
    }

    fn largest(requests: &[SampledRequest]) -> u32 {
        requests.iter().map(|request| request.tokens).max().unwrap()
    }
}

async fn run_digit_rounds(usage: ReportedUsage) -> CalibrationRun {
    let sampled = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(DigitRoundsEngine {
        usage,
        sampled: sampled.clone(),
    }));
    builder.tool_contributor(Arc::new(DigitsContributor));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-compaction-calibration-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let cfg = RuntimeConfig {
        default_provider: PROVIDER.to_string(),
        default_model: "fake-model".to_string(),
        policy_mode: PolicyMode::Bypass,
        custom_provider_context_windows: HashMap::from([(PROVIDER.to_string(), WINDOW)]),
        ..RuntimeConfig::default()
    };
    assert_eq!(
        crate::model_context_budgets(&cfg, PROVIDER, "fake-model"),
        Some((WINDOW, THRESHOLD))
    );
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), cfg).unwrap());
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    let mut events = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "print numbers until told to stop".into(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let envelope = events.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    let calibrated = runtime
        .prompt_calibration(&thread_id, PROVIDER, "fake-model")
        .is_some();
    // Another model has its own tokenizer and request overhead.
    assert_eq!(
        runtime.prompt_calibration(&thread_id, PROVIDER, "other-model"),
        None
    );
    let _ = std::fs::remove_dir_all(thread_root);
    let sampled = sampled.lock().unwrap().clone();
    assert_eq!(sampled.len(), TOOL_ROUNDS + 1);
    CalibrationRun {
        sampled,
        calibrated,
    }
}

#[tokio::test]
async fn reported_usage_triggers_compaction_before_the_threshold_in_provider_tokens() {
    let run = run_digit_rounds(ReportedUsage::PerRequest).await;
    assert!(run.calibrated);
    let before = run.before_first_compaction();
    assert!(
        CalibrationRun::largest(before) <= THRESHOLD,
        "a request over the threshold was sent before compaction: {before:?}"
    );
    // Not early either: one more round would have crossed the threshold.
    let [.., previous, last] = before else {
        panic!("compacted after fewer than two requests: {before:?}");
    };
    assert!(last.tokens + (last.tokens - previous.tokens) > THRESHOLD);
    // Later compactions keep every request inside the window too.
    assert!(
        CalibrationRun::largest(&run.sampled) <= WINDOW,
        "a request exceeded the window: {:?}",
        run.sampled
    );
    assert!(
        run.sampled
            .iter()
            .filter(|request| request.compacted)
            .count()
            >= 2
    );
}

#[tokio::test]
async fn without_reported_usage_the_plain_estimate_decides() {
    let run = run_digit_rounds(ReportedUsage::Missing).await;
    assert!(!run.calibrated);
    let before = run.before_first_compaction();
    // The plain estimate reaches the threshold only after about 14,745
    // estimated tokens of output, which the provider counts as twice that.
    assert!(CalibrationRun::largest(before) > 2 * THRESHOLD);
}

#[tokio::test]
async fn agent_loop_usage_does_not_calibrate() {
    let calibrated = run_digit_rounds(ReportedUsage::PerRequest).await;
    let plain = run_digit_rounds(ReportedUsage::Missing).await;
    let agent_loop = run_digit_rounds(ReportedUsage::AgentLoop).await;
    assert!(!agent_loop.calibrated);
    let sizes = |run: &CalibrationRun| -> Vec<(u32, bool)> {
        run.sampled
            .iter()
            .map(|request| (request.tokens, request.compacted))
            .collect()
    };
    // Summed prompt tokens would look 40 times larger than one request.
    assert_eq!(sizes(&agent_loop), sizes(&plain));
    assert_ne!(sizes(&agent_loop), sizes(&calibrated));
}
