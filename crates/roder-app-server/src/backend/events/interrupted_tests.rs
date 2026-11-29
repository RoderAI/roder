use super::*;
use roder_api::extension::ExtensionRegistryBuilder;
use roder_core::{RuntimeConfig, fake_provider::FakeInferenceEngine};

#[tokio::test]
async fn backend_interruption_preserves_usage_in_history_and_terminal_event() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap());
    let mut events = runtime.subscribe_events();
    let thread: Thread = serde_json::from_value(json!({
        "id": "thread",
        "preview": "",
        "modelProvider": "backend",
        "model": "model",
        "createdAt": 0,
        "updatedAt": 0,
        "status": {"type": "idle", "activeTurnId": null, "activeFlags": []},
        "cwd": "/tmp"
    }))
    .unwrap();
    let thread = Arc::new(RwLock::new(thread));
    let routes = Arc::new(RwLock::new(HashMap::new()));
    let mut active_turn = String::new();
    let mut output = HashMap::new();
    let mut accumulated = None;
    let sink = SessionEventSink {
        runtime: &runtime,
        ephemeral: false,
    };
    let usage = TokenUsage {
        prompt_tokens: 100,
        completion_tokens: 20,
        total_tokens: 120,
        cached_prompt_tokens: 30,
        cache_creation_prompt_tokens: 10,
        service_tier: Some("priority".into()),
        ..TokenUsage::default()
    };
    for event in [
        BackendEvent::TurnStarted {
            turn_id: "interrupted".into(),
        },
        BackendEvent::RetryScheduled {
            attempt: 2,
            max_attempts: 4,
            delay_ms: Some(250),
            details: roder_api::reliability::ReliabilityDetails::redacted("throttled"),
        },
        BackendEvent::Usage(usage.clone()),
        BackendEvent::TurnFinished {
            turn_id: "interrupted".into(),
            status: "interrupted".into(),
        },
    ] {
        emit_event(
            event,
            "thread",
            &mut active_turn,
            &mut output,
            &mut accumulated,
            &thread,
            &sink,
            &routes,
        )
        .await;
    }

    let mut terminal = None;
    let mut retry = None;
    while let Ok(event) = events.try_recv() {
        match event.event {
            RoderEvent::TurnInterrupted(_) => terminal = Some(event.event),
            RoderEvent::ReliabilityRetryRecorded(record) => retry = Some(record),
            _ => {}
        }
    }
    let retry = retry.expect("backend retry event");
    assert_eq!(retry.context.thread_id, "thread");
    assert_eq!(retry.context.turn_id, "interrupted");
    assert_eq!(retry.context.provider.as_deref(), Some("backend"));
    assert_eq!(retry.context.model.as_deref(), Some("model"));
    assert_eq!(retry.decision, ReliabilityRetryDecision::Retry);
    assert_eq!(
        (retry.attempt, retry.max_attempts, retry.delay_ms),
        (2, 4, Some(250))
    );
    assert_eq!(retry.details.message, "throttled");
    let terminal = serde_json::to_value(terminal.expect("interrupted terminal event")).unwrap();
    let expected = serde_json::to_value(&usage).unwrap();
    assert_eq!(terminal["TurnInterrupted"]["usage"], expected);
    assert_eq!(accumulated, None, "terminal usage must be consumed");
    assert!(active_turn.is_empty());
    let thread = thread.read().await;
    assert_eq!(thread.status.kind, "idle");
    let turn = &thread.turns.as_ref().unwrap()[0];
    assert_eq!(turn.status, "interrupted");
    assert_eq!(turn.usage, Some(usage));
}
