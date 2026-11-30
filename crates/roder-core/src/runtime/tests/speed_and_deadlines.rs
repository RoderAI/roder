use super::modes_and_external::{CountingTaskTool, TestToolContributor};
use super::*;

#[tokio::test]
async fn speed_policy_changes_reasoning_across_eval_model_calls_without_model_switch() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(SpeedPolicyEngine {
        calls: StdMutex::new(0),
        requests: requests.clone(),
    }));
    builder.tool_contributor(Arc::new(WriteFileContributor));
    builder.tool_contributor(Arc::new(
        roder_ext_verification::VerificationToolContributor,
    ));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_OPENAI.to_string(),
                default_model: "gpt-5.5".to_string(),
                runtime_profile: RuntimeProfile::Eval,
                policy_mode: PolicyMode::Bypass,
                agent_swarm_mode: false,
                ultra_mode: false,
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-speed-policy".to_string(),
            message: "write code".to_string(),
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

    let mut saw_speed_policy_event = false;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::InferenceStarted(event) if event.speed_policy.is_some() => {
                    saw_speed_policy_event = true;
                }
                RoderEvent::TurnCompleted(_) => break,
                RoderEvent::TurnFailed(event) => panic!("turn failed: {}", event.error),
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    let requests = requests.lock().unwrap().clone();
    assert!(saw_speed_policy_event);
    assert!(requests.len() >= 4);
    assert!(requests.iter().all(|request| {
        request.model.provider == roder_api::catalog::PROVIDER_OPENAI
            && request.model.model == "gpt-5.5"
    }));
    assert_eq!(
        requests[0].runtime.speed_policy.as_ref().map(|d| d.phase),
        Some(roder_api::inference::SpeedPolicyPhase::Orientation)
    );
    assert_eq!(requests[0].reasoning.level.as_deref(), Some(REASONING_HIGH));
    assert_eq!(
        requests[1].runtime.speed_policy.as_ref().map(|d| d.phase),
        Some(roder_api::inference::SpeedPolicyPhase::Execution)
    );
    assert_eq!(requests[1].reasoning.level.as_deref(), Some(REASONING_LOW));
    assert_eq!(
        requests[2].runtime.speed_policy.as_ref().map(|d| d.phase),
        Some(roder_api::inference::SpeedPolicyPhase::Verification)
    );
    assert_eq!(requests[2].reasoning.level.as_deref(), Some(REASONING_HIGH));
    assert_eq!(
        requests[2]
            .metadata
            .pointer("/speedPolicy/phase")
            .and_then(serde_json::Value::as_str),
        Some("verification")
    );
}

#[tokio::test]
async fn deadline_turn_timeout_emits_partial_result_and_clears_active_turn() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(DeadlineEngine));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
                default_model: "mock".to_string(),
                runtime_profile: RuntimeProfile::Eval,
                turn_deadline_seconds: Some(1),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-deadline".to_string(),
            message: "slow work".to_string(),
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

    let mut saw_partial = false;
    let mut saw_deadline = false;
    let mut failed_kind = None;
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::TurnPartialResult(event) => {
                    saw_partial = event.summary.contains("partial turn state");
                }
                RoderEvent::TurnDeadlineExceeded(event) => {
                    saw_deadline = event.partial_result.contains("transcript items");
                }
                RoderEvent::TurnFailed(event) => {
                    failed_kind = event.error_kind;
                    break;
                }
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    for _ in 0..20 {
        if !runtime.active_turns.read().await.contains_key(&turn_id) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert!(saw_partial);
    assert!(saw_deadline);
    assert_eq!(failed_kind.as_deref(), Some("deadline_timeout"));
    assert!(!runtime.active_turns.read().await.contains_key(&turn_id));
}

#[tokio::test]
async fn deadline_skips_subagent_task_when_remaining_budget_is_too_low() {
    let calls = Arc::new(StdMutex::new(0));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: Arc::new(StdMutex::new(None)),
    }));
    let task_tool = Arc::new(CountingTaskTool {
        calls: calls.clone(),
    });
    builder.tool_contributor(Arc::new(TestToolContributor { tool: task_tool }));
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

    let result = runtime
        .route_tool_call(
            &"thread-deadline-task".to_string(),
            &"turn-deadline-task".to_string(),
            ToolCallCompleted {
                id: "task-1".to_string(),
                name: "task".to_string(),
                arguments: serde_json::json!({
                    "description": "inspect",
                    "prompt": "read"
                })
                .to_string(),
            },
            None,
            Some(OffsetDateTime::now_utc() + Duration::seconds(1)),
            None,
        )
        .await
        .unwrap();

    assert!(result.is_error);
    assert!(result.result.contains("deadline policy skipped"));
    assert_eq!(*calls.lock().unwrap(), 0);
}
