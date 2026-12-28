use std::sync::Arc;

use claude_code_sdk_rust::types::ContentBlock;
use claude_code_sdk_rust::{ClaudeAgentOptions, MessageResponse, StreamEvent, UserMessageInput};
use futures::StreamExt;
use roder_api::catalog::PROVIDER_CLAUDE_CODE;
use roder_api::inference::{
    AgentInferenceRequest, HostedWebSearchConfig, InferenceEngine, InferenceEvent,
    InferenceTurnContext, InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig,
    RuntimeHints,
};
use roder_api::tools::ToolChoice;
use roder_api::transcript::TranscriptItem;
use serde_json::json;
use tokio::sync::mpsc;

use super::{ClaudeCodeConfig, ClaudeCodeEngine, ClaudeCodeRunner};

mod reconnect;
mod thinking;

#[derive(Default)]
pub(super) struct FakeRunner {
    pub(super) events: Vec<StreamEvent>,
}

#[async_trait::async_trait]
impl ClaudeCodeRunner for FakeRunner {
    async fn stream(
        &self,
        _options: ClaudeAgentOptions,
        _content: UserMessageInput,
    ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>> {
        let (tx, rx) = mpsc::unbounded_channel();
        for event in self.events.clone() {
            tx.send(event).unwrap();
        }
        Ok(rx)
    }
}

pub(super) fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder(PROVIDER_CLAUDE_CODE, "sonnet"),
        instructions: InstructionBundle::default(),
        transcript: Vec::new(),
        tools: Vec::new(),
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig::default(),
        runtime: RuntimeHints {
            hosted_web_search: HostedWebSearchConfig::disabled(),
            ..RuntimeHints::default()
        },
        metadata: json!({"prompt": "hello"}),
    }
}

pub(super) fn request_with_transcript(transcript: Vec<TranscriptItem>) -> AgentInferenceRequest {
    AgentInferenceRequest {
        transcript,
        metadata: json!({}),
        ..request()
    }
}

pub(super) async fn collect_events(
    engine: &ClaudeCodeEngine,
    request: AgentInferenceRequest,
) -> Vec<InferenceEvent> {
    engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread",
                turn_id: "turn",
                tool_executor: None,
            },
            request,
        )
        .await
        .unwrap()
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .map(|event| event.unwrap())
        .collect()
}

pub(super) async fn drain(engine: &ClaudeCodeEngine, request: AgentInferenceRequest) {
    let _ = engine
        .stream_turn(
            InferenceTurnContext {
                thread_id: "thread",
                turn_id: "turn",
                tool_executor: None,
            },
            request,
        )
        .await
        .unwrap()
        .collect::<Vec<_>>()
        .await;
}

pub(super) fn turn_complete(session_id: &str) -> StreamEvent {
    StreamEvent::TurnComplete(MessageResponse {
        content: String::new(),
        blocks: Vec::new(),
        model: String::new(),
        stop_reason: Some("end_turn".to_string()),
        session_id: session_id.to_string(),
        usage: None,
    })
}

pub(super) fn assistant_complete(
    content: &str,
    model: &str,
    stop_reason: Option<&str>,
    session_id: &str,
) -> StreamEvent {
    StreamEvent::Complete(MessageResponse {
        content: content.to_string(),
        blocks: Vec::new(),
        model: model.to_string(),
        stop_reason: stop_reason.map(str::to_string),
        session_id: session_id.to_string(),
        usage: None,
    })
}

pub(super) fn rendered_text(events: &[InferenceEvent]) -> String {
    events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::MessageDelta(delta) => Some(delta.text.as_str()),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn provider_streams_text_and_completion() {
    let mut usage = std::collections::HashMap::new();
    usage.insert("input_tokens".to_string(), json!(3));
    usage.insert("output_tokens".to_string(), json!(5));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                StreamEvent::ContentChunk("hello".to_string()),
                StreamEvent::Complete(MessageResponse {
                    content: "hello".to_string(),
                    blocks: vec![ContentBlock::Text {
                        text: "hello".to_string(),
                    }],
                    model: "sonnet".to_string(),
                    stop_reason: Some("end_turn".to_string()),
                    session_id: "session-1".to_string(),
                    usage: Some(usage),
                }),
                turn_complete("session-1"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert!(matches!(events[0], InferenceEvent::MessageDelta(_)));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEvent::Usage(_)))
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEvent::Completed(_)))
    );
}

/// Mirrors the real SDK sequence under `include_partial_messages(true)`:
/// the CLI first streams incremental `content_block_delta` chunks, then the
/// final `AssistantMsg` re-emits the FULL text of every text block. When an
/// assistant message contains more than one text block (text -> tool_use ->
/// text), the redundant full-block echoes must not be rendered again.
#[tokio::test]
async fn provider_does_not_duplicate_multi_block_commentary() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                // Incremental deltas as the message streams in.
                StreamEvent::ContentChunk("First ".to_string()),
                StreamEvent::ContentChunk("block.".to_string()),
                StreamEvent::ContentChunk("Second ".to_string()),
                StreamEvent::ContentChunk("block.".to_string()),
                // Final AssistantMsg re-emits the full text of each block.
                StreamEvent::ContentChunk("First block.".to_string()),
                StreamEvent::ContentChunk("Second block.".to_string()),
                assistant_complete(
                    "First block.Second block.",
                    "sonnet",
                    Some("end_turn"),
                    "session-final",
                ),
                turn_complete("session-final"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert_eq!(rendered_text(&events), "First block.Second block.");
}

/// Fable 5 (and Opus 4.8) narrate before tool calls. A turn then contains
/// MULTIPLE assistant messages: "I'll read the file." -> tool_use ->
/// "The answer is X." Each assistant message emits its own Complete; the
/// turn must only end at TurnComplete, and the post-tool text must not be
/// dropped.
#[tokio::test]
async fn provider_streams_text_after_tool_use_until_turn_complete() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                // First assistant message: pre-tool narration.
                StreamEvent::ContentChunk("I'll read the file.".to_string()),
                // Echo of the full block from the final AssistantMsg.
                StreamEvent::ContentChunk("I'll read the file.".to_string()),
                assistant_complete("I'll read the file.", "claude-fable-5", None, "session-1"),
                // Tool runs (mcp tool -- suppressed lifecycle).
                StreamEvent::ToolUseStart {
                    id: "toolu_1".to_string(),
                    name: "mcp__roder__read_file".to_string(),
                    input: serde_json::Map::new(),
                },
                // Second assistant message: the actual answer.
                StreamEvent::ContentChunk("The magic word is pomegranate.".to_string()),
                StreamEvent::ContentChunk("The magic word is pomegranate.".to_string()),
                assistant_complete(
                    "The magic word is pomegranate.",
                    "claude-fable-5",
                    Some("end_turn"),
                    "session-1",
                ),
                turn_complete("session-1"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert_eq!(
        rendered_text(&events),
        "I'll read the file.The magic word is pomegranate.",
        "post-tool assistant text must stream and echoes must dedupe"
    );
    let completions = events
        .iter()
        .filter(|event| matches!(event, InferenceEvent::Completed(_)))
        .count();
    assert_eq!(completions, 1, "turn must complete exactly once");
    let segments = events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::OutputItemCompleted(item) => {
                Some(item["content"][0]["text"].as_str().unwrap().to_string())
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        segments,
        ["I'll read the file.", "The magic word is pomegranate."],
        "each assistant text block is committed as its own message"
    );
}

/// Narration before a tool call must be committed before the tool runs so
/// the transcript stays chronological (text, tool, text) instead of
/// merging every text block into one message after all tool calls.
#[tokio::test]
async fn text_segment_is_committed_before_the_following_tool_use() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                // No assistant-message completion before the tool starts.
                StreamEvent::ContentChunk("Checking.".to_string()),
                StreamEvent::ToolUseStart {
                    id: "toolu_1".to_string(),
                    name: "Bash".to_string(),
                    input: serde_json::Map::from_iter([("command".to_string(), json!("ls"))]),
                },
                StreamEvent::ContentChunk("Done.".to_string()),
                turn_complete("session-1"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    let order = events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::OutputItemCompleted(item) => Some(format!(
                "segment:{}",
                item["content"][0]["text"].as_str().unwrap()
            )),
            InferenceEvent::ToolCallCompleted(call) => Some(format!("tool:{}", call.name)),
            _ => None,
        })
        .collect::<Vec<_>>();
    // The trailing text is left to the runtime's terminal completion.
    assert_eq!(order, ["segment:Checking.", "tool:Bash"]);
    assert!(
        events
            .iter()
            .filter_map(|event| match event {
                InferenceEvent::OutputItemCompleted(item) => item.get("id"),
                _ => None,
            })
            .next()
            .is_none(),
        "segments carry no provider item id"
    );
}

/// Claude-in-Chrome browser tools are executed by the CLI itself, not by
/// Roder. They must surface as hosted tool calls (so the runtime never tries
/// to run an unregistered tool) and never as runtime `ToolCallCompleted`s.
#[tokio::test]
async fn surfaces_claude_in_chrome_tool_use_as_hosted_calls() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                // Partial start (empty input) then the full tool-use block.
                StreamEvent::ToolUseStart {
                    id: "toolu_chrome".to_string(),
                    name: "mcp__claude-in-chrome__navigate".to_string(),
                    input: serde_json::Map::new(),
                },
                StreamEvent::ToolUseStart {
                    id: "toolu_chrome".to_string(),
                    name: "mcp__claude-in-chrome__navigate".to_string(),
                    input: serde_json::Map::from_iter([(
                        "url".to_string(),
                        json!("https://example.com"),
                    )]),
                },
                StreamEvent::ContentChunk("Opened the page.".to_string()),
                StreamEvent::ContentChunk("Opened the page.".to_string()),
                assistant_complete("Opened the page.", "opus", Some("end_turn"), "session-1"),
                turn_complete("session-1"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;

    // The browser tool must never become a runtime tool call.
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, InferenceEvent::ToolCallCompleted(_))),
        "Claude-in-Chrome tools must not surface as runtime tool calls"
    );

    let started = events
        .iter()
        .filter(|event| matches!(event, InferenceEvent::HostedToolCallStarted(_)))
        .count();
    assert_eq!(started, 1, "browser tool must surface as one hosted start");

    let completed = events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::HostedToolCallCompleted(call) => Some(call),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        completed.len(),
        1,
        "browser tool must complete exactly once"
    );
    assert_eq!(completed[0].name, "mcp__claude-in-chrome__navigate");
    assert!(
        completed[0].arguments.contains("example.com"),
        "completion must carry the full tool input"
    );
}

#[tokio::test]
async fn hosted_calls_carry_their_arguments_and_result() {
    let start = |id: &str, input: serde_json::Value| StreamEvent::ToolUseStart {
        id: id.to_string(),
        name: "mcp__docs__find".to_string(),
        input: input.as_object().cloned().unwrap(),
    };
    let result = |id: &str, text: &str, is_error| StreamEvent::ToolResult {
        tool_use_id: id.to_string(),
        content: Some(json!([{"type": "text", "text": text}])),
        is_error: Some(is_error),
    };
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                start("found", json!({})),
                start("found", json!({"q": "x"})),
                result("found", "one match", false),
                // A tool without arguments only ever has an empty input.
                start("failed", json!({})),
                start("failed", json!({})),
                result("failed", "offline", true),
                turn_complete("session-1"),
            ],
        }),
    );
    let updates = collect_events(&engine, request())
        .await
        .into_iter()
        .filter_map(|event| match event {
            InferenceEvent::HostedToolCallUpdated(call) => Some((
                call.id,
                call.arguments,
                call.result.map(|result| (result.output, result.is_error)),
            )),
            InferenceEvent::HostedToolCallCompleted(call) => panic!("{} ended twice", call.id),
            InferenceEvent::ProviderMetadata(metadata) => panic!("leaked result: {metadata}"),
            _ => None,
        })
        .collect::<Vec<_>>();
    let args = r#"{"q":"x"}"#.to_string();
    assert_eq!(
        updates,
        [
            ("found".to_string(), args.clone(), None),
            (
                "found".to_string(),
                args,
                Some(("one match".to_string(), false))
            ),
            (
                "failed".to_string(),
                "{}".to_string(),
                Some(("offline".to_string(), true))
            ),
        ]
    );
}

#[tokio::test]
async fn provider_completes_turn_when_stream_ends_without_result() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                StreamEvent::ContentChunk("partial".to_string()),
                assistant_complete(
                    "partial",
                    "claude-fable-5",
                    Some("end_turn"),
                    "session-dead",
                ),
                // CLI dies here -- no TurnComplete.
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert!(
        events
            .iter()
            .any(|event| matches!(event, InferenceEvent::Completed(_))),
        "stream end without a result message must still complete the turn"
    );
}

#[tokio::test]
async fn provider_maps_tool_events() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                StreamEvent::ToolUseStart {
                    id: "toolu_1".to_string(),
                    name: "Read".to_string(),
                    input: serde_json::Map::from_iter([(
                        "path".to_string(),
                        json!("crates/roder-ext-claude-code"),
                    )]),
                },
                StreamEvent::ToolUseDelta {
                    id: "toolu_1".to_string(),
                    partial_input: "{\"file_path\"".to_string(),
                },
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert!(
        matches!(&events[0], InferenceEvent::ToolCallCompleted(call) if call.arguments.contains("roder-ext-claude-code"))
    );
    assert!(matches!(events[1], InferenceEvent::ToolCallDelta(_)));
}

/// `mcp__roder__*` tools are executed in-process by the SDK MCP handler,
/// which routes through Roder's executor and emits the canonical tool-call
/// events. The provider must NOT re-surface those tool calls from the CLI
/// stream, or the runtime would try to execute an unregistered tool named
/// `mcp__roder__read_file` and record a spurious failure.
#[tokio::test]
async fn provider_suppresses_mcp_tool_lifecycle_events() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                StreamEvent::ToolUseStart {
                    id: "toolu_mcp".to_string(),
                    name: "mcp__roder__read_file".to_string(),
                    input: serde_json::Map::from_iter([("path".to_string(), json!("README.md"))]),
                },
                StreamEvent::ToolUseDelta {
                    id: "toolu_mcp".to_string(),
                    partial_input: "{\"path\"".to_string(),
                },
                assistant_complete("done", "sonnet", Some("end_turn"), "session"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert!(
        !events.iter().any(|event| matches!(
            event,
            InferenceEvent::ToolCallCompleted(_) | InferenceEvent::ToolCallDelta(_)
        )),
        "mcp__ tool lifecycle events must not be surfaced from the CLI stream"
    );
}

#[tokio::test]
async fn provider_suppresses_tool_search_lifecycle_events() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                StreamEvent::ToolUseStart {
                    id: "toolu_ts".to_string(),
                    name: "ToolSearch".to_string(),
                    input: serde_json::Map::from_iter([(
                        "query".to_string(),
                        json!("select:mcp__roder__Read"),
                    )]),
                },
                StreamEvent::ToolUseDelta {
                    id: "toolu_ts".to_string(),
                    partial_input: "{\"query\":\"select:mcp__roder__Read\"}".to_string(),
                },
                assistant_complete("done", "sonnet", Some("end_turn"), "session"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    assert!(
        !events.iter().any(|event| matches!(
            event,
            InferenceEvent::ToolCallCompleted(_) | InferenceEvent::ToolCallDelta(_)
        )),
        "ToolSearch lifecycle events must not be surfaced to Roder's runtime executor"
    );
}

#[tokio::test]
async fn request_runtime_workspace_overrides_config_workspace_cwd() {
    struct CwdCapturingRunner {
        captured_cwd: Arc<std::sync::Mutex<Option<String>>>,
    }

    #[async_trait::async_trait]
    impl ClaudeCodeRunner for CwdCapturingRunner {
        async fn stream(
            &self,
            options: ClaudeAgentOptions,
            _content: UserMessageInput,
        ) -> anyhow::Result<mpsc::UnboundedReceiver<StreamEvent>> {
            *self.captured_cwd.lock().unwrap() = options.cwd.clone();
            let (tx, rx) = mpsc::unbounded_channel();
            tx.send(turn_complete("session-cwd")).unwrap();
            Ok(rx)
        }
    }

    let captured_cwd = Arc::new(std::sync::Mutex::new(None));
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig {
            workspace: Some(std::path::PathBuf::from("/server/startup")),
            ..ClaudeCodeConfig::default()
        },
        Arc::new(CwdCapturingRunner {
            captured_cwd: Arc::clone(&captured_cwd),
        }),
    );

    let mut req = request();
    req.runtime.workspace = Some(std::path::PathBuf::from("/custom/thread/repo"));
    drain(&engine, req).await;

    assert_eq!(
        captured_cwd.lock().unwrap().as_deref(),
        Some("/custom/thread/repo")
    );
}
