use super::*;

#[tokio::test]
async fn task_ledger_enforcement_injects_eval_reminder_before_work() {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingEngine {
        request: captured.clone(),
    }));
    builder.tool_contributor(Arc::new(
        roder_ext_task_ledger::TaskLedgerToolContributor::default(),
    ));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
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
            thread_id: "thread-ledger".to_string(),
            message: "decomposed work".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: true,
            service_tier_override: None,
        })
        .await
        .unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() == Some(&turn_id)
                && matches!(envelope.event, RoderEvent::TurnCompleted(_))
            {
                break;
            }
        }
    })
    .await
    .unwrap();

    let request = captured.lock().unwrap().clone().unwrap();
    let developer = request.instructions.developer.unwrap();
    assert!(developer.contains("Task Ledger Required"));
    assert!(developer.contains("task_ledger.update"));
    let tool_names: Vec<_> = request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    assert!(
        tool_names.contains(&TASK_LEDGER_TOOL_NAME),
        "tool names: {tool_names:?}"
    );
    assert_eq!(
        request.tool_choice,
        ToolChoice::Specific(TASK_LEDGER_TOOL_NAME.to_string())
    );
    assert_eq!(request.tools.len(), 1);
    assert_eq!(request.tools[0].name, TASK_LEDGER_TOOL_NAME);
}

#[tokio::test]
async fn eval_task_ledger_blocks_final_answer_until_open_items_are_completed() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(TaskLedgerCompletionGateEngine {
        calls: StdMutex::new(0),
        requests: requests.clone(),
    }));
    builder.tool_contributor(Arc::new(
        roder_ext_task_ledger::TaskLedgerToolContributor::default(),
    ));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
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
            thread_id: "thread-ledger-completion".to_string(),
            message: "write the answer file".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: true,
            service_tier_override: None,
        })
        .await
        .unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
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
    assert_eq!(requests.len(), 4);
    assert!(requests[2].transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::UserMessage(message)
                if message.text.contains("Task Ledger Completion Required")
                    && message.text.contains("Write /app/result.txt")
        )
    }));
    assert!(requests[3].transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::ToolResult(result)
                if result.name.as_deref() == Some(TASK_LEDGER_TOOL_NAME)
                    && result.result.contains("Task ledger: 2/2 completed")
        )
    }));
}

#[tokio::test]
async fn eval_task_ledger_checkpoint_requests_scoreable_file_before_final_reserve() {
    let requests = Arc::new(StdMutex::new(Vec::new()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(TaskLedgerCompletionGateEngine {
        calls: StdMutex::new(0),
        requests: requests.clone(),
    }));
    builder.tool_contributor(Arc::new(
        roder_ext_task_ledger::TaskLedgerToolContributor::default(),
    ));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                runtime_profile: RuntimeProfile::Eval,
                policy_mode: PolicyMode::Bypass,
                agent_swarm_mode: false,
                ultra_mode: false,
                turn_deadline_seconds: Some(120),
                ..RuntimeConfig::default()
            },
        )
        .unwrap(),
    );
    let mut rx = runtime.subscribe_events();
    let turn_id = runtime
        .start_turn(StartTurnRequest {
            thread_id: "thread-ledger-checkpoint".to_string(),
            message: "write the answer file".to_string(),
            images: Vec::new(),
            provider_override: None,
            model_override: None,
            reasoning_override: None,
            workspace: test_workspace(),
            instructions: InstructionBundle::default(),
            developer_context: None,
            task_ledger_required: true,
            service_tier_override: None,
        })
        .await
        .unwrap();

    tokio::time::timeout(std::time::Duration::from_secs(5), async {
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
    assert!(requests.len() >= 2);
    assert!(requests[1].transcript.iter().any(|item| {
        matches!(
            item,
            TranscriptItem::UserMessage(message)
                if message.text.contains("Scoreable Output Checkpoint")
                    && message.text.contains("ensure the required output file(s) exist")
                    && message.text.contains("Write /app/result.txt")
        )
    }));
}

#[test]
fn deadline_task_ledger_prompt_preserves_scoreable_work_instruction() {
    let prompt = task_ledger_deadline_completion_prompt(
        12,
        30,
        "Task Ledger Completion Required: write /app/result.txt, then call task_ledger.update",
    );

    assert!(prompt.contains("12 seconds remain"));
    assert!(prompt.contains("create or update the required scoreable output files"));
    assert!(prompt.contains("write /app/result.txt"));
    assert!(prompt.contains(TASK_LEDGER_TOOL_NAME));
}

#[test]
fn scoreable_checkpoint_prompt_preserves_provisional_file_instruction() {
    let prompt = task_ledger_scoreable_checkpoint_prompt(
        120,
        "Task Ledger Completion Required: write /app/result.txt, then call task_ledger.update",
    );

    assert!(prompt.contains("120 seconds remain"));
    assert!(prompt.contains("best evidence-backed answer"));
    assert!(prompt.contains("even if provisional"));
    assert!(prompt.contains("preserve that candidate"));
    assert!(prompt.contains("partial-coverage"));
    assert!(prompt.contains("write /app/result.txt"));
    assert!(prompt.contains(TASK_LEDGER_TOOL_NAME));
}

#[test]
fn open_task_ledger_moves_inference_timeout_to_scoreable_checkpoint() {
    let deadline = Some(OffsetDateTime::now_utc() + Duration::seconds(870));
    let transcript = vec![TranscriptItem::ToolResult(ToolResultRecord {
        id: "ledger-open".to_string(),
        name: Some(TASK_LEDGER_TOOL_NAME.to_string()),
        result: "Task ledger: 0/1 completed\n- pending: Write /app/result.txt [write]".to_string(),
        display_payload: None,
        is_error: false,
    })];

    let (_, action) = inference_timeout_deadline(
        deadline,
        RuntimeProfile::Eval,
        true,
        30,
        false,
        0,
        &transcript,
    )
    .unwrap();

    assert_eq!(action, InferenceTimeoutAction::ScoreableCheckpoint);
}

#[tokio::test]
async fn verification_gate_forces_eval_code_changes_through_review() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(VerificationGateEngine {
        calls: StdMutex::new(0),
    }));
    builder.tool_contributor(Arc::new(WriteFileContributor));
    builder.tool_contributor(Arc::new(
        roder_ext_verification::VerificationToolContributor,
    ));
    let runtime = Arc::new(
        Runtime::new(
            builder.build().unwrap(),
            RuntimeConfig {
                default_provider: roder_api::catalog::PROVIDER_MOCK.to_string(),
                default_model: "mock".to_string(),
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
            thread_id: "thread-verification".to_string(),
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

    let mut saw_required = false;
    let mut saw_completed = false;
    let mut final_text = String::new();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        loop {
            let envelope = rx.recv().await.unwrap();
            if envelope.turn_id.as_deref() != Some(&turn_id) {
                continue;
            }
            match envelope.event {
                RoderEvent::VerificationRequired(event) => {
                    saw_required = true;
                    assert_eq!(event.changed_files, vec!["src/lib.rs"]);
                }
                RoderEvent::VerificationCompleted(event) => {
                    saw_completed = true;
                    assert!(event.passed);
                }
                RoderEvent::InferenceEventReceived(event) => {
                    if let InferenceEvent::MessageDelta(delta) = event.event {
                        final_text.push_str(&delta.text);
                    }
                }
                RoderEvent::TurnCompleted(_) => break,
                _ => {}
            }
        }
    })
    .await
    .unwrap();

    assert!(saw_required);
    assert!(saw_completed);
    assert!(final_text.contains("verified final"));
}
