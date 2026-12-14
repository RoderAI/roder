#![cfg(unix)]

use std::time::{Duration, Instant};

use anyhow::Result;
use roder_api::inference::*;
use roder_api::tools::{ToolChoice, ToolSpec};
use roder_api::transcript::{TranscriptItem, UserMessage};
use roder_durable::{Outcome, Store};

struct Mock;

#[async_trait::async_trait]
impl InferenceEngine for Mock {
    fn id(&self) -> String {
        "mock".into()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(&self, _: InferenceProviderContext<'_>) -> Result<Vec<ModelDescriptor>> {
        Ok(vec![])
    }

    async fn stream_turn(
        &self,
        _: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> Result<InferenceEventStream> {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (item, stop) = match request.transcript.last().unwrap() {
            TranscriptItem::UserMessage(_) => (
                InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                    id: "call".into(),
                    name: "lookup".into(),
                    arguments: "{}".into(),
                }),
                "tool_calls",
            ),
            TranscriptItem::ToolResult(result) => (
                InferenceEvent::MessageDelta(MessageDelta {
                    text: result.result.clone(),
                    phase: None,
                }),
                "stop",
            ),
            other => panic!("unexpected transcript: {other:?}"),
        };
        Ok(Box::pin(futures::stream::iter([
            Ok(item),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some(stop.into()),
                provider_response_id: None,
            })),
        ])))
    }
}

#[async_trait::async_trait]
impl TurnToolExecutor for Mock {
    async fn execute(&self, call: ToolCallCompleted) -> Result<TurnToolOutcome> {
        assert_eq!(call.name, "lookup");
        Ok(TurnToolOutcome {
            result: "found".into(),
            data: Default::default(),
            is_error: false,
        })
    }
}

#[tokio::test]
async fn waits_outside_compute_and_resumes_without_a_live_store() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let db = dir.path().join("test.db");
    Store::open(&db)?.start(
        "run",
        AgentInferenceRequest {
            model: ModelSelection::roder("mock", "test"),
            instructions: Default::default(),
            transcript: vec![TranscriptItem::UserMessage(UserMessage::text("look up"))],
            tools: vec![ToolSpec {
                name: "lookup".into(),
                description: "lookup".into(),
                parameters: serde_json::json!({"type":"object"}),
            }],
            tool_choice: ToolChoice::Auto,
            reasoning: Default::default(),
            output: Default::default(),
            runtime: Default::default(),
            metadata: Default::default(),
        },
    )?;
    let start = Instant::now();
    for revision in 0..3 {
        let job = Store::open(&db)?.claim(30)?.unwrap();
        assert_eq!(job.lease.operation_id(), format!("run:{revision}"));
        let context = InferenceTurnContext {
            thread_id: "thread",
            turn_id: "run",
            tool_executor: None,
        };
        let event = job.effect.execute(&Mock, context, &Mock).await?;
        Store::open(&db)?.complete(&job.lease, event)?;
    }
    let status = Store::open(&db)?.status("run")?;
    assert!(matches!(status.state.outcome,Some(Outcome::Completed { text, .. }) if text=="found"));
    eprintln!(
        "elapsed {:?}, kernel CPU {} ns",
        start.elapsed(),
        status.cpu_ns
    );
    assert!(start.elapsed() >= Duration::from_millis(200));
    assert!((0..100_000_000).contains(&status.cpu_ns));
    Ok(())
}
