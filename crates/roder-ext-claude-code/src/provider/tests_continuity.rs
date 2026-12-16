use std::sync::{Arc, Mutex as StdMutex};

use claude_code_sdk_rust::{
    ClaudeAgentOptions, ImageSource, InputContentBlock, MessageResponse, StreamEvent,
    UserMessageInput,
};
use roder_api::catalog::PROVIDER_CLAUDE_CODE;
use roder_api::inference::{InferenceEngine, InferenceEvent};
use roder_api::transcript::{
    AssistantMessage, ContextCompactionRecord, InputImage, ToolCallRecord, TranscriptItem,
    UserMessage,
};
use serde_json::json;
use tokio::sync::mpsc;

use super::continuity::delta_boundary;
use super::tests::{collect_events, drain, request_with_transcript, turn_complete};
use super::{ClaudeCodeConfig, ClaudeCodeEngine, ClaudeCodeRunner};

/// `(resume_session_id, prompt)` captured for each CLI invocation.
type RecordedCall = (Option<String>, String);

/// Flattens user-message input back into the text the assertions inspect:
/// the string for text input, or the concatenated text blocks otherwise.
fn capture_text(content: &UserMessageInput) -> String {
    match content {
        UserMessageInput::Text(text) => text.clone(),
        UserMessageInput::Blocks(blocks) => blocks
            .iter()
            .filter_map(|block| match block {
                InputContentBlock::Text { text } => Some(text.clone()),
                InputContentBlock::Image { .. } => None,
            })
            .collect::<Vec<_>>()
            .join("\n\n"),
    }
}

/// Records the `resume` id and prompt of every CLI invocation and always
/// completes the turn with the configured session id.
#[derive(Default)]
struct RecordingRunner {
    session_id: String,
    calls: Arc<StdMutex<Vec<RecordedCall>>>,
}

#[async_trait::async_trait]
impl ClaudeCodeRunner for RecordingRunner {
    async fn stream(
        &self,
        options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>> {
        self.calls
            .lock()
            .unwrap()
            .push((options.resume.clone(), capture_text(&content)));
        let (tx, rx) = mpsc::unbounded_channel();
        tx.send(StreamEvent::Complete(MessageResponse {
            content: "ok".to_string(),
            blocks: Vec::new(),
            model: "sonnet".to_string(),
            stop_reason: Some("end_turn".to_string()),
            session_id: self.session_id.clone(),
            usage: None,
        }))
        .unwrap();
        tx.send(turn_complete(&self.session_id)).unwrap();
        Ok(rx)
    }
}

/// Like `RecordingRunner`, but the CLI reports a `conversation_reset` on
/// its first turn.
struct ResettingRunner {
    inner: RecordingRunner,
    reset_once: StdMutex<bool>,
}

#[async_trait::async_trait]
impl ClaudeCodeRunner for ResettingRunner {
    async fn stream(
        &self,
        options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>> {
        let mut upstream = self.inner.stream(options, content).await?;
        let reset = std::mem::replace(&mut *self.reset_once.lock().unwrap(), false);
        let (tx, rx) = mpsc::unbounded_channel();
        if reset {
            tx.send(StreamEvent::ConversationReset(
                claude_code_sdk_rust::ConversationResetMessage {
                    new_conversation_id: "conv-2".to_string(),
                    uuid: "u".to_string(),
                    session_id: self.inner.session_id.clone(),
                },
            ))
            .unwrap();
        }
        while let Ok(event) = upstream.try_recv() {
            tx.send(event).unwrap();
        }
        Ok(rx)
    }
}

/// Captures the full [`UserMessageInput`] of each CLI invocation so image
/// delivery can be asserted on the structured content blocks.
#[derive(Default)]
struct ContentCapturingRunner {
    contents: Arc<StdMutex<Vec<UserMessageInput>>>,
}

#[async_trait::async_trait]
impl ClaudeCodeRunner for ContentCapturingRunner {
    async fn stream(
        &self,
        _options: ClaudeAgentOptions,
        content: UserMessageInput,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>> {
        self.contents.lock().unwrap().push(content);
        let (tx, rx) = mpsc::unbounded_channel();
        tx.send(turn_complete("session-1")).unwrap();
        Ok(rx)
    }
}

#[test]
fn resume_boundary_skips_tool_output_after_the_last_text_segment() {
    let transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("q1")),
        TranscriptItem::AssistantMessage(AssistantMessage {
            text: "Checking.".to_string(),
            phase: None,
        }),
        TranscriptItem::ToolCall(ToolCallRecord {
            id: "call".to_string(),
            name: "shell".to_string(),
            arguments: "{}".to_string(),
        }),
        TranscriptItem::ProviderMetadata(json!({})),
        TranscriptItem::UserMessage(UserMessage::text("q2")),
    ];
    assert_eq!(delta_boundary(&transcript), 4);
    assert_eq!(delta_boundary(&transcript[..2]), 2);
    assert_eq!(delta_boundary(&transcript[..1]), 0);
}

#[tokio::test]
async fn second_turn_resumes_session_and_sends_only_the_new_tail() {
    let calls = Arc::new(StdMutex::new(Vec::new()));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(RecordingRunner {
            session_id: "session-1".to_string(),
            calls: Arc::clone(&calls),
        }),
    );

    // Turn 1: only a user message -> fresh send, no resume.
    drain(
        &engine,
        request_with_transcript(vec![TranscriptItem::UserMessage(UserMessage::text(
            "first question",
        ))]),
    )
    .await;

    // Turn 2: prior exchange plus a new user message. The session already
    // holds everything up to the assistant reply, so only the new user
    // message should be sent, and the call must resume session-1.
    drain(
        &engine,
        request_with_transcript(vec![
            TranscriptItem::UserMessage(UserMessage::text("first question")),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "first answer".to_string(),
                phase: None,
            }),
            TranscriptItem::UserMessage(UserMessage::text("second question")),
        ]),
    )
    .await;

    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    // Turn 1: fresh, sends clean user prompt text without Debug wrapper noise.
    assert_eq!(calls[0].0, None);
    assert_eq!(calls[0].1, "first question");
    // Turn 2: resumes and sends ONLY the new tail as clean user text.
    assert_eq!(calls[1].0.as_deref(), Some("session-1"));
    assert_eq!(calls[1].1, "second question");
    assert!(
        !calls[1].1.contains("first answer"),
        "resumed turn must not replay prior assistant output: {}",
        calls[1].1
    );
    assert!(
        !calls[1].1.contains("first question"),
        "resumed turn must not replay the prior user message: {}",
        calls[1].1
    );
}

#[tokio::test]
async fn compacted_transcript_falls_back_to_a_fresh_send() {
    let calls = Arc::new(StdMutex::new(Vec::new()));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(RecordingRunner {
            session_id: "session-1".to_string(),
            calls: Arc::clone(&calls),
        }),
    );

    drain(
        &engine,
        request_with_transcript(vec![
            TranscriptItem::UserMessage(UserMessage::text("original question")),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "original answer".to_string(),
                phase: None,
            }),
        ]),
    )
    .await;

    // Roder compacted the head: the prefix no longer matches what the
    // session was synced to, so the next turn must NOT resume.
    drain(
        &engine,
        request_with_transcript(vec![
            TranscriptItem::ContextCompaction(ContextCompactionRecord {
                summary: "summary of earlier turns".to_string(),
                retained_transcript: vec![],
            }),
            TranscriptItem::UserMessage(UserMessage::text("next question")),
        ]),
    )
    .await;

    let calls = calls.lock().unwrap();
    assert_eq!(calls[1].0, None, "compacted transcript must send fresh");
    assert!(calls[1].1.contains("summary of earlier turns"));
}

#[tokio::test]
async fn conversation_reset_turn_is_not_resumed() {
    let calls = Arc::new(StdMutex::new(Vec::new()));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(ResettingRunner {
            inner: RecordingRunner {
                session_id: "session-1".to_string(),
                calls: Arc::clone(&calls),
            },
            reset_once: StdMutex::new(true),
        }),
    );

    let events = collect_events(
        &engine,
        request_with_transcript(vec![TranscriptItem::UserMessage(UserMessage::text(
            "first question",
        ))]),
    )
    .await;
    assert!(
        events.iter().any(|event| matches!(
            event,
            InferenceEvent::ProviderMetadata(value)
                if value["conversationReset"]["newConversationId"] == "conv-2"
        )),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEvent::Completed(_))),
        "{events:?}"
    );

    // The CLI dropped its history mid-turn, so the next turn must replay
    // the full transcript instead of resuming session-1.
    drain(
        &engine,
        request_with_transcript(vec![
            TranscriptItem::UserMessage(UserMessage::text("first question")),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "first answer".to_string(),
                phase: None,
            }),
            TranscriptItem::UserMessage(UserMessage::text("second question")),
        ]),
    )
    .await;

    let calls = calls.lock().unwrap();
    assert_eq!(calls[1].0, None, "a reset session must not be resumed");
    assert!(calls[1].1.contains("first answer"));
}

#[tokio::test]
async fn session_reuse_can_be_disabled_via_config() {
    let calls = Arc::new(StdMutex::new(Vec::new()));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig {
            reuse_cli_session: Some(false),
            ..ClaudeCodeConfig::default()
        },
        Arc::new(RecordingRunner {
            session_id: "session-1".to_string(),
            calls: Arc::clone(&calls),
        }),
    );

    drain(
        &engine,
        request_with_transcript(vec![TranscriptItem::UserMessage(UserMessage::text("one"))]),
    )
    .await;
    drain(
        &engine,
        request_with_transcript(vec![
            TranscriptItem::UserMessage(UserMessage::text("one")),
            TranscriptItem::AssistantMessage(AssistantMessage {
                text: "answer".to_string(),
                phase: None,
            }),
            TranscriptItem::UserMessage(UserMessage::text("two")),
        ]),
    )
    .await;

    let calls = calls.lock().unwrap();
    assert!(
        calls.iter().all(|(resume, _)| resume.is_none()),
        "reuse disabled: no turn should resume a session"
    );
    // Full transcript replayed every turn.
    assert!(calls[1].1.contains("answer"));
}

#[test]
fn claude_code_engine_supports_images() {
    let engine = ClaudeCodeEngine::new(ClaudeCodeConfig::default());
    assert!(engine.capabilities().image_input);

    let models = roder_api::catalog::models_for_provider(PROVIDER_CLAUDE_CODE, false);
    assert!(!models.is_empty());
    for model in models {
        let entry =
            roder_api::catalog::lookup_provider_model(PROVIDER_CLAUDE_CODE, &model.id).unwrap();
        assert!(
            entry.supports_images,
            "model {} must support images",
            model.id
        );
    }
}

#[tokio::test]
async fn image_user_message_is_delivered_as_image_block() {
    let contents = Arc::new(StdMutex::new(Vec::new()));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(ContentCapturingRunner {
            contents: Arc::clone(&contents),
        }),
    );

    drain(
        &engine,
        request_with_transcript(vec![TranscriptItem::UserMessage(UserMessage::with_images(
            "describe this",
            vec![InputImage {
                image_url: "data:image/png;base64,QUJD".to_string(),
            }],
        ))]),
    )
    .await;

    let contents = contents.lock().unwrap();
    let blocks = match &contents[0] {
        UserMessageInput::Blocks(blocks) => blocks,
        other => panic!("expected image content blocks, got {other:?}"),
    };
    // First a text block, then the decoded base64 image block.
    assert!(
        matches!(blocks.first(), Some(InputContentBlock::Text { text }) if text.contains("describe this"))
    );
    assert!(blocks.iter().any(|block| matches!(
        block,
        InputContentBlock::Image {
            source: ImageSource::Base64 { media_type, data }
        } if media_type == "image/png" && data == "QUJD"
    )));
    // The raw base64 payload must NOT be dumped into the text prompt.
    for block in blocks {
        if let InputContentBlock::Text { text } = block {
            assert!(!text.contains("QUJD"), "base64 leaked into text: {text}");
        }
    }
}
