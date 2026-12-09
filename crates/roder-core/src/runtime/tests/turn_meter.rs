use super::super::turn_meter::{METER_PREFIX, MeterReading, format_meter, strip_turn_meters};
use super::*;

/// Scripted three-round turn: one tool call, then two tool calls, then text.
/// Every tool round reports usage so the meter has real numbers to describe.
struct MeterScriptEngine {
    provider: String,
    requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

fn write_call(id: &str, path: &str) -> anyhow::Result<InferenceEvent> {
    Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
        id: id.to_string(),
        name: "write_file".to_string(),
        arguments: serde_json::json!({ "path": path, "content": "x" }).to_string(),
    }))
}

fn usage(prompt: u32, cached: u32, completion: u32) -> anyhow::Result<InferenceEvent> {
    Ok(InferenceEvent::Usage(
        TokenUsage::new(prompt, completion, prompt + completion).with_cached_prompt_tokens(cached),
    ))
}

fn completed(stop_reason: &str) -> anyhow::Result<InferenceEvent> {
    Ok(InferenceEvent::Completed(CompletionMetadata {
        stop_reason: Some(stop_reason.to_string()),
        provider_response_id: None,
    }))
}

#[async_trait::async_trait]
impl InferenceEngine for MeterScriptEngine {
    fn id(&self) -> String {
        self.provider.clone()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            &self.provider,
            true,
        ))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        let round = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request);
            requests.len()
        };
        let events = match round {
            1 => vec![
                write_call("write-1", "a.rs"),
                usage(184_000, 150_000, 1_200),
                completed("tool_use"),
            ],
            2 => vec![
                write_call("write-2a", "b.rs"),
                write_call("write-2b", "c.rs"),
                usage(186_000, 184_000, 900),
                completed("tool_use"),
            ],
            _ => vec![
                Ok(InferenceEvent::MessageDelta(MessageDelta {
                    text: "final".to_string(),
                    phase: None,
                })),
                usage(187_000, 186_000, 40),
                completed("end_turn"),
            ],
        };
        Ok(Box::pin(stream::iter(events)))
    }
}

pub(super) struct MeterRun {
    pub(super) requests: Vec<AgentInferenceRequest>,
    pub(super) thread_root: std::path::PathBuf,
    ids: [String; 2],
}

pub(super) async fn run_scripted_turn(cfg: RuntimeConfig) -> MeterRun {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(MeterScriptEngine {
        provider: cfg.default_provider.clone(),
        requests: requests.clone(),
    }));
    builder.tool_contributor(Arc::new(WriteFileContributor));
    let thread_root =
        std::env::temp_dir().join(format!("roder-turn-meter-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), cfg).unwrap());
    let thread_id = runtime
        .create_thread(Some("Turn meter".to_string()))
        .await
        .unwrap()
        .thread_id;
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "write three files".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle {
                system: None,
                developer: Some("base developer".to_string()),
                developer_context: None,
            },
            developer_context: None,
            task_ledger_required: false,
            service_tier_override: None,
        })
        .await
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), async {
        loop {
            let envelope = rx.recv().await.unwrap();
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
    let requests = requests.lock().unwrap().clone();
    MeterRun {
        requests,
        thread_root,
        ids: [thread_id, turn_id],
    }
}

fn scripted_config() -> RuntimeConfig {
    RuntimeConfig {
        default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
        default_model: "gpt-5.5".to_string(),
        policy_mode: PolicyMode::Bypass,
        ..RuntimeConfig::default()
    }
}

/// Requests with run-specific ids and paths replaced, so two runs compare byte for byte.
fn normalized_requests(run: &MeterRun) -> String {
    let mut text = serde_json::to_string_pretty(&run.requests).unwrap();
    for id in &run.ids {
        text = text.replace(id, "<id>");
    }
    text
}

pub(super) fn meter_config(enabled: bool) -> RuntimeConfig {
    RuntimeConfig {
        turn_meter: enabled,
        ..scripted_config()
    }
}

pub(super) fn last_tool_result(request: &AgentInferenceRequest) -> &ToolResultRecord {
    request
        .transcript
        .iter()
        .rev()
        .find_map(|item| match item {
            TranscriptItem::ToolResult(result) => Some(result),
            _ => None,
        })
        .expect("request carries a tool result")
}

pub(super) fn meter_line(result: &ToolResultRecord) -> Option<&str> {
    result
        .result
        .rsplit_once("\n\n")
        .map(|(_, line)| line)
        .filter(|line| line.starts_with(METER_PREFIX))
}

fn strip_meters(requests: &mut [AgentInferenceRequest]) {
    for item in requests
        .iter_mut()
        .flat_map(|request| request.transcript.iter_mut())
    {
        if let TranscriptItem::ToolResult(result) = item
            && let Some((body, line)) = result.result.rsplit_once("\n\n")
            && line.starts_with(METER_PREFIX)
        {
            result.result = body.to_string();
        }
    }
}

fn persisted_text(root: &std::path::Path) -> String {
    let mut text = String::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                text.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
    }
    text
}

pub(super) fn without_turn_time(line: &str) -> &str {
    line.rsplit_once(" turn ").map_or(line, |(head, _)| head)
}

#[tokio::test]
async fn meter_is_appended_in_memory_and_keeps_the_turn_prefix_stable() {
    let run = run_scripted_turn(meter_config(true)).await;
    assert_eq!(run.requests.len(), 3);
    let window = roder_api::catalog::effective_model_context_window(
        roder_api::catalog::PROVIDER_OPENAI,
        "gpt-5.5",
        None,
    )
    .unwrap();

    // Rounds 2 and 3 see a meter on the last tool result of the previous round.
    let round_one = last_tool_result(&run.requests[1]);
    assert_eq!(round_one.id, "write-1");
    let line = meter_line(round_one).expect("round 1 meter");
    assert!(line.starts_with("[meter] round"), "{line}");
    assert_eq!(
        without_turn_time(line),
        format!(
            "[meter] round 1 ctx 185K/{} thread in 184K 81% cached",
            format_meter_window(window)
        )
    );
    let round_two = last_tool_result(&run.requests[2]);
    assert_eq!(
        round_two.id, "write-2b",
        "meter goes on the last result in call order"
    );
    let line = meter_line(round_two).expect("round 2 meter");
    assert_eq!(
        without_turn_time(line),
        format!(
            "[meter] round 2 ctx 187K/{} thread in 370K 90% cached",
            format_meter_window(window)
        )
    );
    let earlier_in_round = run.requests[2]
        .transcript
        .iter()
        .find_map(|item| match item {
            TranscriptItem::ToolResult(result) if result.id == "write-2a" => Some(result),
            _ => None,
        })
        .unwrap();
    assert_eq!(earlier_in_round.result, "wrote b.rs");

    // Every request's transcript is an exact prefix of the next one.
    for pair in run.requests.windows(2) {
        let (previous, next) = (&pair[0].transcript, &pair[1].transcript);
        assert!(next.len() > previous.len());
        assert_eq!(previous[..], next[..previous.len()]);
    }
    // Instructions never carry the meter and stay byte-identical across rounds.
    let instructions = run
        .requests
        .iter()
        .map(|request| serde_json::to_string(&request.instructions).unwrap())
        .collect::<Vec<_>>();
    assert!(instructions.iter().all(|text| text == &instructions[0]));
    assert!(!instructions[0].contains(METER_PREFIX));

    // Persisted turn items never contain the meter.
    let persisted = persisted_text(&run.thread_root);
    assert!(persisted.contains("wrote c.rs"), "thread store was written");
    assert!(!persisted.contains(METER_PREFIX));
    let _ = std::fs::remove_dir_all(run.thread_root);
}

fn format_meter_window(window: u32) -> String {
    let line = format_meter(&MeterReading {
        context_tokens: Some(window),
        context_window: Some(window),
        ..MeterReading::default()
    });
    line.split(' ')
        .find_map(|part| part.split_once('/').map(|(_, window)| window.to_string()))
        .unwrap()
}

#[tokio::test]
async fn meter_off_requests_match_meter_on_without_the_meter_lines() {
    let off = run_scripted_turn(meter_config(false)).await;
    let mut on = run_scripted_turn(meter_config(true)).await;
    let off_text = normalized_requests(&off);
    assert!(!off_text.contains(METER_PREFIX));
    assert_eq!(last_tool_result(&off.requests[2]).result, "wrote c.rs");

    let on_text = normalized_requests(&on);
    assert!(on_text.contains(METER_PREFIX));
    strip_meters(&mut on.requests);
    assert_eq!(normalized_requests(&on), off_text);
    let _ = std::fs::remove_dir_all(off.thread_root);
    let _ = std::fs::remove_dir_all(on.thread_root);
}

#[test]
fn meter_line_is_descriptive_and_compact() {
    let line = format_meter(&MeterReading {
        round: 7,
        context_tokens: Some(184_321),
        context_window: Some(500_000),
        thread_prompt_tokens: 2_410_000,
        thread_cached_prompt_tokens: 2_250_000,
        turn_elapsed: std::time::Duration::from_secs(14 * 60 + 2),
    });
    assert_eq!(
        line,
        "[meter] round 7 ctx 184K/500K thread in 2.4M 93% cached turn 14m"
    );
    let line = format_meter(&MeterReading {
        round: 120,
        context_tokens: Some(1_049_000),
        context_window: Some(1_050_000),
        thread_prompt_tokens: 686_681_450,
        thread_cached_prompt_tokens: 604_000_000,
        turn_elapsed: std::time::Duration::from_secs(2 * 3_600 + 5 * 60),
    });
    assert_eq!(
        line,
        "[meter] round 120 ctx 1049K/1050K thread in 687M 87% cached turn 2h05m"
    );
    let line = format_meter(&MeterReading {
        round: 1,
        context_tokens: Some(9_960),
        turn_elapsed: std::time::Duration::from_secs(42),
        ..MeterReading::default()
    });
    assert_eq!(line, "[meter] round 1 ctx 10K thread in 0 turn 42s");
}

#[test]
fn strip_turn_meters_removes_only_the_stamped_line() {
    let stamped = |text: &str| {
        TranscriptItem::ToolResult(ToolResultRecord {
            id: "call".to_string(),
            name: Some("shell".to_string()),
            result: text.to_string(),
            display_payload: None,
            is_error: false,
        })
    };
    let mut transcript = vec![
        stamped("ok\n\n[meter] round 3 ctx 12K/500K thread in 40K 50% cached turn 9s"),
        stamped("first\n\nsecond"),
        stamped("[meter] lookalike without a separator"),
    ];
    strip_turn_meters(&mut transcript);
    let results = transcript
        .iter()
        .map(|item| match item {
            TranscriptItem::ToolResult(result) => result.result.as_str(),
            _ => unreachable!(),
        })
        .collect::<Vec<_>>();
    assert_eq!(
        results,
        [
            "ok",
            "first\n\nsecond",
            "[meter] lookalike without a separator"
        ]
    );
}

#[tokio::test]
async fn compaction_never_persists_turn_meters() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-turn-meter-compaction-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Runtime::new(
        builder.build().unwrap(),
        RuntimeConfig {
            default_provider: PROVIDER_MOCK.to_string(),
            default_model: "mock".to_string(),
            auto_compact_token_limit: Some(1),
            file_backed_dynamic_context: true,
            turn_meter: true,
            ..RuntimeConfig::default()
        },
    )
    .unwrap();
    let thread_id = runtime
        .create_thread(Some("Meter compaction".to_string()))
        .await
        .unwrap()
        .thread_id;
    let meter = "[meter] round 4 ctx 12K/500K thread in 40K 50% cached turn 9s";
    let compacted = runtime
        .compact_transcript_if_needed(
            &thread_id,
            &"turn".to_string(),
            PROVIDER_MOCK,
            "mock",
            vec![
                TranscriptItem::UserMessage(UserMessage::text("old context ".repeat(40))),
                TranscriptItem::ToolCall(ToolCallRecord {
                    id: "call-1".to_string(),
                    name: "shell".to_string(),
                    arguments: "{}".to_string(),
                }),
                TranscriptItem::ToolResult(ToolResultRecord {
                    id: "call-1".to_string(),
                    name: Some("shell".to_string()),
                    display_payload: None,
                    result: format!("old output\n\n{meter}"),
                    is_error: false,
                }),
                TranscriptItem::AssistantMessage(AssistantMessage {
                    text: "old answer".to_string(),
                    phase: None,
                }),
                TranscriptItem::UserMessage(UserMessage::text("current prompt")),
                TranscriptItem::ToolCall(ToolCallRecord {
                    id: "call-2".to_string(),
                    name: "shell".to_string(),
                    arguments: "{}".to_string(),
                }),
                TranscriptItem::ToolResult(ToolResultRecord {
                    id: "call-2".to_string(),
                    name: Some("shell".to_string()),
                    display_payload: None,
                    result: format!("recent output\n\n{meter}"),
                    is_error: false,
                }),
            ],
            crate::compaction::CompactionOptions::default(),
        )
        .await
        .unwrap();

    assert!(matches!(
        &compacted[0],
        TranscriptItem::ContextCompaction(summary) if !summary.summary.contains(METER_PREFIX)
    ));
    let compacted_text = serde_json::to_string(&compacted).unwrap();
    assert!(!compacted_text.contains(METER_PREFIX), "{compacted_text}");
    let persisted = persisted_text(&thread_root);
    assert!(
        persisted.contains("old output"),
        "history artifact was written"
    );
    assert!(!persisted.contains(METER_PREFIX));
    let _ = std::fs::remove_dir_all(thread_root);
}
