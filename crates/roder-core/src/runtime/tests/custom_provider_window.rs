//! A custom provider's configured `context_window` reaches the runtime's
//! effective window whatever the provider's wire protocol: compaction budgets
//! against it, and the turn meter divides by it.

use super::turn_meter::{
    last_tool_result, meter_config, meter_line, run_scripted_turn, without_turn_time,
};
use super::*;

const CUSTOM_RESPONSES: &str = "custom-responses";

/// The window from its local summary on. Compaction leaves the stable context
/// head (here the built-in skill index) in front of the summary, because the
/// next turn sends it there again.
pub(super) fn from_summary(transcript: &[TranscriptItem]) -> &[TranscriptItem] {
    let summary = transcript
        .iter()
        .position(|item| matches!(item, TranscriptItem::ContextCompaction(_)))
        .unwrap_or_else(|| panic!("the request has no local summary: {transcript:?}"));
    assert!(
        transcript[..summary].iter().all(|item| {
            matches!(item, TranscriptItem::UserMessage(message)
                if !message.is_context_block() && message.text.starts_with("<skills "))
        }),
        "only the stable head precedes the summary: {transcript:?}"
    );
    &transcript[summary..]
}

fn custom_window_config(window: Option<u32>) -> RuntimeConfig {
    RuntimeConfig {
        default_provider: CUSTOM_RESPONSES.into(),
        default_model: "fake-model".into(),
        custom_provider_context_windows: window
            .map(|window| HashMap::from([(CUSTOM_RESPONSES.to_string(), window)]))
            .unwrap_or_default(),
        ..RuntimeConfig::default()
    }
}

#[test]
fn configured_custom_window_sets_effective_window_and_compaction_budget() {
    let cfg = custom_window_config(Some(16_384));
    assert_eq!(
        crate::effective_context_window(&cfg, CUSTOM_RESPONSES, "fake-model"),
        Some(16_384)
    );
    assert_eq!(
        crate::model_context_budgets(&cfg, CUSTOM_RESPONSES, "fake-model"),
        Some((16_384, 14_745))
    );
    // A catalog model ID on a custom endpoint still uses the configured window.
    assert_eq!(
        crate::model_context_budgets(&cfg, CUSTOM_RESPONSES, "gpt-5.5"),
        Some((16_384, 14_745))
    );
    // Explicit compaction limits stay authoritative but never exceed the window.
    let explicit = RuntimeConfig {
        auto_compact_token_limit: Some(8_000),
        ..cfg.clone()
    };
    assert_eq!(
        crate::model_context_budgets(&explicit, CUSTOM_RESPONSES, "fake-model"),
        Some((16_384, 8_000))
    );
    let oversized = RuntimeConfig {
        auto_compact_token_limit: Some(900_000),
        ..cfg
    };
    assert_eq!(
        crate::model_context_budgets(&oversized, CUSTOM_RESPONSES, "fake-model"),
        Some((16_384, 16_384))
    );

    let unset = custom_window_config(None);
    assert_eq!(
        crate::effective_context_window(&unset, CUSTOM_RESPONSES, "fake-model"),
        None
    );
    assert_eq!(
        crate::model_context_budgets(&unset, CUSTOM_RESPONSES, "fake-model"),
        None
    );
    assert_eq!(
        crate::effective_context_window(
            &custom_window_config(Some(0)),
            CUSTOM_RESPONSES,
            "fake-model"
        ),
        None
    );
}

/// Runs one turn on a custom provider after a 63,000-character prior turn
/// (about 15.75K estimated tokens) and returns the request the model received.
async fn request_after_large_history(window: Option<u32>) -> AgentInferenceRequest {
    let captured = Arc::new(StdMutex::new(None));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(CapturingProviderEngine {
        provider_id: CUSTOM_RESPONSES.to_string(),
        request: captured.clone(),
    }));
    let thread_root = std::env::temp_dir().join(format!(
        "roder-custom-provider-window-{}",
        uuid::Uuid::new_v4()
    ));
    builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
        base_path: thread_root.clone(),
    }));
    let runtime =
        Arc::new(Runtime::new(builder.build().unwrap(), custom_window_config(window)).unwrap());
    let thread_id = runtime.create_thread(None).await.unwrap().thread_id;
    runtime
        .persist_turn_item(
            &thread_id,
            &"old-turn".into(),
            &TranscriptItem::UserMessage(UserMessage::text("old work ".repeat(7_000))),
        )
        .await
        .unwrap();
    let mut events = runtime.subscribe_events();
    runtime
        .start_turn(StartTurnRequest {
            thread_id: thread_id.clone(),
            message: "continue".into(),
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
    loop {
        let envelope = tokio::time::timeout(std::time::Duration::from_secs(10), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(&thread_id)
            && matches!(envelope.event, RoderEvent::TurnCompleted(_))
        {
            break;
        }
        if let RoderEvent::TurnFailed(event) = envelope.event {
            panic!("custom provider turn failed: {}", event.error);
        }
    }
    let _ = std::fs::remove_dir_all(thread_root);
    captured.lock().unwrap().clone().unwrap()
}

#[tokio::test]
async fn custom_provider_compacts_at_its_configured_window() {
    let request = request_after_large_history(Some(16_384)).await;
    assert!(!from_summary(&request.transcript).is_empty());
    assert!(request.transcript.iter().any(
        |item| matches!(item, TranscriptItem::UserMessage(message) if message.text == "continue")
    ));
    // Not a Chat Completions provider: no Chat prompt budget is applied.
    assert_eq!(request.output.max_tokens, None);
}

#[tokio::test]
async fn custom_provider_without_a_window_does_not_compact() {
    let request = request_after_large_history(None).await;
    assert!(
        !request
            .transcript
            .iter()
            .any(|item| matches!(item, TranscriptItem::ContextCompaction(_)))
    );
}

/// A custom provider (any wire protocol) with `context_window` configured:
/// the meter divides by that window; without it there is no denominator.
#[tokio::test]
async fn meter_divides_by_a_custom_provider_configured_window() {
    let custom = |window: Option<u32>| RuntimeConfig {
        default_provider: "custom-responses".to_string(),
        default_model: "fake-model".to_string(),
        custom_provider_context_windows: window
            .map(|window| HashMap::from([("custom-responses".to_string(), window)]))
            .unwrap_or_default(),
        ..meter_config(true)
    };
    let run = run_scripted_turn(custom(Some(500_000))).await;
    let line = meter_line(last_tool_result(&run.requests[1])).expect("round 1 meter");
    assert_eq!(
        without_turn_time(line),
        "[meter] round 1 ctx 185K/500K thread in 184K 81% cached"
    );
    let _ = std::fs::remove_dir_all(run.thread_root);

    let run = run_scripted_turn(custom(None)).await;
    let line = meter_line(last_tool_result(&run.requests[1])).expect("round 1 meter");
    assert_eq!(
        without_turn_time(line),
        "[meter] round 1 ctx 185K thread in 184K 81% cached"
    );
    let _ = std::fs::remove_dir_all(run.thread_root);
}
