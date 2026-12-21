use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

const OFFLINE: &str =
    "API Error: Can't reach the API server - check your internet or DNS (ENOTFOUND)";

#[derive(Default)]
struct OfflineOnce(AtomicUsize);

#[async_trait::async_trait]
impl ClaudeCodeRunner for OfflineOnce {
    async fn stream(
        &self,
        options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>> {
        let events = match self.0.fetch_add(1, Ordering::SeqCst) {
            0 => vec![
                assistant_complete("Started.", "sonnet", None, "original"),
                StreamEvent::ContentChunk(OFFLINE.into()),
                assistant_complete(OFFLINE, "sonnet", None, "original"),
                StreamEvent::Error(OFFLINE.into()),
            ],
            1 => {
                assert_eq!(options.resume.as_deref(), Some("original"));
                assert!(
                    matches!(content, UserMessageInput::Text(text) if text.contains("Continue") && !text.contains("hello"))
                );
                vec![
                    assistant_complete("Done.", "sonnet", None, "original"),
                    turn_complete("original"),
                ]
            }
            _ => panic!("unexpected extra attempt"),
        };
        FakeRunner { events }
            .stream(options, UserMessageInput::Text(String::new()))
            .await
    }
}

#[tokio::test]
async fn resumes_disconnected_session_without_replaying_prompt() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(OfflineOnce::default()),
    );
    let events = collect_events(&engine, request()).await;
    assert_eq!(rendered_text(&events), "Started.Done.");
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InferenceEvent::Failed(_)))
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, InferenceEvent::Completed(_)))
            .count(),
        1
    );
}

#[tokio::test]
async fn cancelling_during_backoff_does_not_launch_a_second_process() {
    let runner = Arc::new(OfflineOnce::default());
    let engine = ClaudeCodeEngine::new_with_runner(ClaudeCodeConfig::default(), runner.clone());
    let mut stream = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread",
                turn_id: "turn",
                tool_executor: None,
            },
            request(),
        )
        .await
        .unwrap();
    loop {
        if let InferenceEvent::ProviderMetadata(metadata) = stream.next().await.unwrap().unwrap() {
            assert_eq!(metadata["reconnectingInSeconds"], 2);
            break;
        }
    }
    let wait = tokio::time::timeout(std::time::Duration::from_millis(10), stream.next());
    assert!(wait.await.is_err());
    drop(stream);
    assert_eq!(runner.0.load(Ordering::SeqCst), 1);
    assert_eq!(Arc::strong_count(&runner), 2, "no detached retry task");
}

#[tokio::test]
async fn permanent_errors_and_missing_sessions_do_not_retry() {
    for events in [
        vec![StreamEvent::Error(OFFLINE.into())],
        vec![
            assistant_complete("Started.", "sonnet", None, "original"),
            StreamEvent::Error("API Error: invalid API key".into()),
        ],
    ] {
        let engine = ClaudeCodeEngine::new_with_runner(
            ClaudeCodeConfig::default(),
            Arc::new(FakeRunner { events }),
        );
        let events = collect_events(&engine, request()).await;
        assert!(matches!(events.last(), Some(InferenceEvent::Failed(_))));
    }
}
