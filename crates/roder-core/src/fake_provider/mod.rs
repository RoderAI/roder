use futures::stream;
use roder_api::catalog::{PROVIDER_MOCK, models_for_provider};
use roder_api::extension::InferenceEngineId;
use roder_api::inference::*;

mod matchers;
mod tbench_diagnostics;
mod tool_stream;
use matchers::*;

pub struct FakeInferenceEngine;

#[async_trait::async_trait]
impl InferenceEngine for FakeInferenceEngine {
    fn id(&self) -> InferenceEngineId {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::text_only()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(models_for_provider(PROVIDER_MOCK, true))
    }

    async fn stream_turn(
        &self,
        _ctx: InferenceTurnContext<'_>,
        request: AgentInferenceRequest,
    ) -> anyhow::Result<InferenceEventStream> {
        // Checked first: a review turn replaces the system prompt with the
        // rubric, so it must never fall through into the tool-calling branches.
        if should_emit_review(&request) {
            let stream = stream::iter(vec![
                Ok(InferenceEvent::MessageDelta(MessageDelta {
                    text: FAKE_REVIEW_OUTPUT.to_string(),
                    phase: None,
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("stop".to_string()),
                    provider_response_id: None,
                })),
            ]);
            return Ok(Box::pin(stream));
        }
        if should_request_user_input(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-user-input".to_string(),
                    name: "request_user_input".to_string(),
                    arguments: serde_json::json!({
                        "questions": [{
                            "header": "Choice",
                            "id": "choice",
                            "question": "Which option should be used?",
                            "options": [
                                { "label": "A", "description": "Use option A." },
                                { "label": "B", "description": "Use option B." }
                            ]
                        }]
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_call_external_tool(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-external-tool".to_string(),
                    name: "acme_lookup".to_string(),
                    arguments: serde_json::json!({ "query": "thread status" }).to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_update_task_ledger(&request) {
            let complete = prompt_contains(&request, "FAKE_TASK_LEDGER_COMPLETE");
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-task-ledger".to_string(),
                    name: "task_ledger.update".to_string(),
                    arguments: task_ledger_arguments(complete),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if let Some(tool_call) = tbench_diagnostics::next_tool_call(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(tool_call))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_write_file(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-write-file".to_string(),
                    name: "write_file".to_string(),
                    arguments: serde_json::json!({
                        "path": "src/lib.rs",
                        "content": "pub fn fake() -> &'static str { \"verified\" }\n"
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_grep(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-grep".to_string(),
                    name: "grep".to_string(),
                    arguments: serde_json::json!({
                        "query": "BUG_ROOT_CAUSE_TOKEN",
                        "path": ".",
                        "mode": "indexed",
                        "limit": 20
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_zerolang_graph_dump(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-zerolang-graph-dump".to_string(),
                    name: "zerolang_graph_dump".to_string(),
                    arguments: serde_json::json!({
                        "input": "src/main.0"
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_zerolang_edit(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-zerolang-edit".to_string(),
                    name: "zerolang_edit".to_string(),
                    arguments: serde_json::json!({
                        "input": "src/main.0",
                        "graphHash": "graph:f76987e99677f1b3",
                        "operations": [{
                            "op": "set",
                            "node": "#610c78bf",
                            "field": "value",
                            "expect": "hello from zero\n",
                            "value": "hello from roder\n"
                        }],
                        "validate": true
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_discovery_read(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-discovery-read".to_string(),
                    name: "discovery.read".to_string(),
                    arguments: serde_json::json!({
                        "item_id": "tool:builtin-coding-tools/grep",
                        "promote": true,
                        "limit": 20
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_discovery_search(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-discovery-search".to_string(),
                    name: "discovery.search".to_string(),
                    arguments: serde_json::json!({
                        "query": "grep",
                        "limit": 20
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_spawn_fake_agent(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-spawn-agent".to_string(),
                    name: "spawn_agent".to_string(),
                    arguments: serde_json::json!({
                        "task_name": "reviewer",
                        "message": "review the fake agent control smoke"
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_list_fake_agents(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-list-agents".to_string(),
                    name: "list_agents".to_string(),
                    arguments: "{}".to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_message_fake_agent(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-send-message".to_string(),
                    name: "send_message".to_string(),
                    arguments: serde_json::json!({
                        "target": "reviewer",
                        "message": "add one more fake smoke detail"
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_wait_fake_agent(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-wait-agent".to_string(),
                    name: "wait_agent".to_string(),
                    arguments: serde_json::json!({
                        "target": "reviewer",
                        "timeout_ms": 1000
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_close_fake_agent(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-close-agent".to_string(),
                    name: "close_agent".to_string(),
                    arguments: serde_json::json!({
                        "target": "reviewer"
                    })
                    .to_string(),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_complete_verification(&request) {
            let failed = prompt_contains(&request, "FAKE_VERIFICATION_FAILED");
            let stream = stream::iter(vec![Ok(InferenceEvent::ToolCallCompleted(
                ToolCallCompleted {
                    id: "fake-verification".to_string(),
                    name: "verification_review".to_string(),
                    arguments: verification_arguments(failed),
                },
            ))]);
            return Ok(tool_stream::completed(stream));
        }
        if should_summarize_compaction(&request) {
            let summary = "<state_snapshot>goal: continue work\nprogress: fake compaction summary\nnext_steps: proceed</state_snapshot>";
            let stream = stream::iter(vec![
                Ok(InferenceEvent::MessageDelta(MessageDelta {
                    text: summary.to_string(),
                    phase: None,
                })),
                Ok(InferenceEvent::Completed(CompletionMetadata {
                    stop_reason: Some("stop".to_string()),
                    provider_response_id: None,
                })),
            ]);
            return Ok(Box::pin(stream));
        }
        if verification_failed(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::Failed(InferenceFailure {
                message: "verification gaps remain: tests not run".to_string(),
            }))]);
            return Ok(Box::pin(stream));
        }
        if user_input_unavailable(&request) {
            let stream = stream::iter(vec![Ok(InferenceEvent::Failed(InferenceFailure {
                message: "clarification unavailable in non-interactive runtime profile".to_string(),
            }))]);
            return Ok(Box::pin(stream));
        }
        let stream = stream::iter(vec![
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: "hello".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: " from".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::MessageDelta(MessageDelta {
                text: " roder".to_string(),
                phase: None,
            })),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ]);

        Ok(Box::pin(stream))
    }
}

/// Structured review the fake provider answers with, matching the serde shape
/// of `roder_api::review::ReviewOutput`.
const FAKE_REVIEW_OUTPUT: &str = r#"{
  "findings": [
    {
      "title": "[P1] Off-by-one in the loop bound",
      "body": "The loop overruns the slice.",
      "confidenceScore": 0.8,
      "priority": "p1",
      "codeLocation": {
        "absoluteFilePath": "/tmp/roder-review/src/lib.rs",
        "lineRange": { "start": 10, "end": 12 }
      }
    }
  ],
  "overallCorrectness": "patch is incorrect",
  "overallExplanation": "One blocking bug.",
  "overallConfidenceScore": 0.7
}"#;
