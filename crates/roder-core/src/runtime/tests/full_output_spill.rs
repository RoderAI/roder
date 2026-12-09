//! A tool that cuts its text for the model can hand the runtime its full
//! output under `TOOL_RESULT_FULL_TEXT_KEY`; a spilled result's artifact then
//! holds all of it, not just the tail the model would have seen.

use roder_api::tools::TOOL_RESULT_FULL_TEXT_KEY;

use super::*;

const LINES: usize = 200_000;

struct SpillScriptEngine {
    requests: Arc<StdMutex<Vec<AgentInferenceRequest>>>,
}

#[async_trait::async_trait]
impl InferenceEngine for SpillScriptEngine {
    fn id(&self) -> String {
        roder_api::catalog::PROVIDER_OPENAI.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(
            roder_api::catalog::PROVIDER_OPENAI,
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
        let events = if round == 1 {
            vec![
                Ok(InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "big-1".to_string(),
                    name: "big_output".to_string(),
                    arguments: "{}".to_string(),
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("tool_use".to_string()),
                    provider_response_id: None,
                })),
            ]
        } else {
            vec![
                Ok(InferenceEvent::MessageDelta(MessageDelta {
                    text: "done".to_string(),
                    phase: None,
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("end_turn".to_string()),
                    provider_response_id: None,
                })),
            ]
        };
        Ok(Box::pin(stream::iter(events)))
    }
}

struct BigOutputContributor;

impl ToolContributor for BigOutputContributor {
    fn id(&self) -> String {
        "test-big-output".to_string()
    }

    fn contribute(&self, registry: &mut ToolRegistry) -> anyhow::Result<()> {
        registry.register(Arc::new(BigOutputTool))
    }
}

/// Mimics the exec tools: the text keeps only the tail, the data carries
/// every line.
struct BigOutputTool;

fn numbered_output() -> String {
    (1..=LINES)
        .map(|line| format!("line {line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[async_trait::async_trait]
impl ToolExecutor for BigOutputTool {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "big_output".to_string(),
            description: "Print many lines.".to_string(),
            parameters: serde_json::json!({ "type": "object", "properties": {} }),
        }
    }

    async fn execute(
        &self,
        _ctx: ToolExecutionContext,
        call: ToolCall,
    ) -> anyhow::Result<ToolResult> {
        let full = numbered_output();
        let tail_start = full.len() - 24_000;
        let text = format!(
            "Output:\n[{tail_start} bytes omitted]\n{}",
            &full[tail_start..]
        );
        Ok(ToolResult {
            id: call.id,
            name: call.name,
            text,
            data: serde_json::json!({
                "status": "completed",
                TOOL_RESULT_FULL_TEXT_KEY: format!("Output:\n{full}"),
            }),
            is_error: false,
        })
    }
}

/// Text of every file under `root`, split into artifact files and the rest
/// (thread records, transcripts, metadata).
fn stored_texts(root: &std::path::Path) -> (Vec<String>, Vec<String>) {
    let mut texts = Vec::new();
    let mut others = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("artifact-") && name.ends_with(".txt"))
            {
                texts.push(std::fs::read_to_string(&path).unwrap());
            } else {
                others.push(String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned());
            }
        }
    }
    (texts, others)
}

#[tokio::test]
async fn spilled_artifact_holds_the_full_output_while_the_model_sees_an_excerpt() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SpillScriptEngine {
        requests: requests.clone(),
    }));
    builder.tool_contributor(Arc::new(BigOutputContributor));
    let thread_root =
        std::env::temp_dir().join(format!("roder-full-output-{}", uuid::Uuid::new_v4()));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
                default_model: "gpt-5.5".to_string(),
                policy_mode: PolicyMode::Bypass,
                file_backed_dynamic_context: true,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = runtime
        .create_thread(Some("Full output".to_string()))
        .await
        .unwrap()
        .thread_id;
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "print a lot".to_string(),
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
    let mut truncated = None;
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::ToolOutputTruncated(event) => truncated = Some(event),
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    let (artifacts, others) = stored_texts(&thread_root);
    // The full text lives only in the artifact: nothing else persisted (thread
    // events, transcript, display payload) carries a line from its middle.
    let middle = format!("line {}", LINES / 2);
    assert!(!others.is_empty());
    assert!(others.iter().all(|text| !text.contains(&middle)));
    assert_eq!(artifacts.len(), 1);
    let artifact = &artifacts[0];
    assert!(artifact.starts_with("Output:\nline 1\nline 2\n"));
    assert!(artifact.ends_with(&format!("\nline {LINES}")));
    assert_eq!(artifact.lines().count(), LINES + 1);

    let truncated = truncated.expect("the spill is reported");
    assert!(truncated.artifact_backed);
    assert_eq!(truncated.original_line_count, (LINES + 1) as u64);

    let requests = requests.lock().unwrap();
    let inline = requests[1]
        .transcript
        .iter()
        .find_map(|item| match item {
            TranscriptItem::ToolResult(result) => Some(result.result.as_str()),
            _ => None,
        })
        .expect("second request carries the tool result");
    assert!(inline.contains(&format!("Total output lines: {}", LINES + 1)));
    let excerpt = inline.split_once("Inline excerpt:\n").unwrap().1;
    assert!(excerpt.starts_with("Output:\nline 1\n"), "{excerpt}");
    assert!(excerpt.ends_with(&format!("\nline {LINES}")));
    assert!(excerpt.chars().count() <= 2_800);
    assert!(!inline.contains("bytes omitted]"));
    let _ = std::fs::remove_dir_all(thread_root);
}
