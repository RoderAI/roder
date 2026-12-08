use super::*;
use roder_api::goals::{ThreadGoalPatch, ThreadGoalStatus};
use serde_json::json;

struct TodoEngine {
    requests: StdMutex<Vec<AgentInferenceRequest>>,
    tool: &'static str,
    finishes_tasks: bool,
    blocks_goal: bool,
}

#[async_trait::async_trait]
impl InferenceEngine for TodoEngine {
    fn id(&self) -> String {
        PROVIDER_MOCK.to_string()
    }

    fn capabilities(&self) -> InferenceCapabilities {
        InferenceCapabilities::coding_agent_default()
    }

    async fn list_models(
        &self,
        _ctx: InferenceProviderContext<'_>,
    ) -> anyhow::Result<Vec<ModelDescriptor>> {
        Ok(roder_api::catalog::models_for_provider(PROVIDER_MOCK, true))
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
        let event = if round == 1 || (round == 3 && self.finishes_tasks) {
            let status = if round == 1 {
                "in_progress"
            } else {
                "completed"
            };
            let arguments = match self.tool {
                "update_plan" => json!({"plan": [{"step": "Verify output", "status": status}]}),
                TASK_LEDGER_TOOL_NAME => json!({
                    "tasks": [{"id": "verify", "content": "Verify output", "status": status}]
                }),
                _ => unreachable!(),
            };
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: format!("todo-{round}"),
                name: self.tool.to_string(),
                arguments: arguments.to_string(),
            })
        } else if round == 2 && self.blocks_goal {
            InferenceEvent::ToolCallCompleted(ToolCallCompleted {
                id: "block-goal".to_string(),
                name: "update_goal".to_string(),
                arguments: json!({"status": "blocked"}).to_string(),
            })
        } else {
            InferenceEvent::MessageDelta(MessageDelta {
                text: "Turn summary".to_string(),
                phase: None,
            })
        };
        Ok(Box::pin(stream::iter([
            Ok(event),
            Ok(InferenceEvent::Completed(CompletionMetadata {
                stop_reason: Some("stop".to_string()),
                provider_response_id: None,
            })),
        ])))
    }
}

async fn run_todo_turn(
    tool: &'static str,
    finishes_tasks: bool,
    blocks_goal: bool,
) -> Vec<AgentInferenceRequest> {
    let engine = Arc::new(TodoEngine {
        requests: StdMutex::new(Vec::new()),
        tool,
        finishes_tasks,
        blocks_goal,
    });
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine.clone());
    builder
        .tool_contributor(roder_tools::builtin_coding_tools_contributor(test_workspace()).unwrap());
    builder.tool_contributor(Arc::new(
        roder_ext_task_ledger::TaskLedgerToolContributor::default(),
    ));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                policy_mode: PolicyMode::Bypass,
                agent_swarm_mode: false,
                ultra_mode: false,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let thread_id = "todo-continuation".to_string();
    if blocks_goal {
        runtime
            .thread_goal_set(
                &thread_id,
                ThreadGoalPatch {
                    objective: Some("Verify output".to_string()),
                    ..ThreadGoalPatch::default()
                },
            )
            .await
            .unwrap();
    }
    let mut events = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "Work through the checklist".to_string(),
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
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = events.recv().await.unwrap();
            if envelope.turn_id.as_deref() == Some(&turn_id) {
                match envelope.event {
                    RoderEvent::TurnCompleted(_) => break,
                    RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                    _ => {}
                }
            }
        }
    })
    .await
    .unwrap();
    if blocks_goal {
        assert_eq!(
            runtime
                .thread_goal_get(&thread_id)
                .await
                .unwrap()
                .unwrap()
                .status,
            ThreadGoalStatus::Blocked
        );
    }
    engine.requests.lock().unwrap().clone()
}

fn todo_reminder_count(request: &AgentInferenceRequest) -> usize {
    request
        .transcript
        .iter()
        .filter(|item| matches!(item, TranscriptItem::UserMessage(message)
            if message.text.starts_with("Unfinished todos:") && message.text.contains("Verify output")))
        .count()
}

#[tokio::test]
async fn unfinished_todos_prompt_another_round_until_completed() {
    for tool in ["update_plan", TASK_LEDGER_TOOL_NAME] {
        let requests = run_todo_turn(tool, true, false).await;
        assert_eq!(requests.len(), 4, "{tool}");
        assert_eq!(todo_reminder_count(&requests[1]), 0);
        assert_eq!(todo_reminder_count(&requests[2]), 1);
        assert_eq!(todo_reminder_count(&requests[3]), 1);
    }
}

#[tokio::test]
async fn unfinished_todo_reminders_are_bounded_when_no_progress_is_made() {
    let requests = run_todo_turn("update_plan", false, false).await;
    assert_eq!(requests.len(), 4);
    assert_eq!(todo_reminder_count(&requests[3]), 2);
}

#[tokio::test]
async fn unfinished_todos_do_not_continue_a_blocked_goal() {
    let requests = run_todo_turn("update_plan", false, true).await;
    assert_eq!(requests.len(), 3);
    assert_eq!(todo_reminder_count(&requests[2]), 0);
}
