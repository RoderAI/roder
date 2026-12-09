use super::*;
use roder_api::inference::{
    InstructionBundle, ModelSelection, OutputConfig, ReasoningConfig, RuntimeHints,
};
use roder_api::tools::ToolChoice;
use roder_api::transcript::{ToolCallRecord, ToolResultRecord, UserMessage};
use serde_json::json;

fn request() -> AgentInferenceRequest {
    AgentInferenceRequest {
        model: ModelSelection::roder(PROVIDER_CURSOR.to_string(), "composer-2.5".to_string()),
        instructions: InstructionBundle {
            system: Some("be useful".to_string()),
            developer: None,
            developer_context: None,
        },
        transcript: vec![TranscriptItem::UserMessage(UserMessage::text("hello"))],
        tools: Vec::new(),
        tool_choice: ToolChoice::Auto,
        reasoning: ReasoningConfig::default(),
        output: OutputConfig::default(),
        runtime: RuntimeHints::default(),
        metadata: json!({}),
    }
}

fn turn_context(thread_id: &'static str) -> InferenceTurnContext<'static> {
    InferenceTurnContext {
        thread_id,
        turn_id: "turn",
        tool_executor: None,
    }
}

#[test]
fn metadata_reports_api_key_auth_state() {
    let engine = CursorInferenceEngine::new(CursorConfig {
        api_key: Some("crsr_test".to_string()),
        ..CursorConfig::default()
    });
    let metadata = engine.metadata();
    assert_eq!(metadata.name, "Cursor");
    assert_eq!(metadata.auth_configured, Some(true));
}

#[test]
fn request_parts_keep_instructions_and_latest_user_message_in_prompt() {
    let (prompt, history, images) = cursor_request_parts(&request());
    assert!(prompt.contains("System:\nbe useful"));
    assert!(prompt.contains("hello"));
    // A single fresh user turn has no prior history.
    assert!(history.is_empty());
    assert!(images.is_empty());
}

#[test]
fn conversation_id_is_stable_per_thread() {
    let request = request();
    let first = cursor_conversation_id(&turn_context("thread-a"), &request);
    let second = cursor_conversation_id(&turn_context("thread-a"), &request);
    let other = cursor_conversation_id(&turn_context("thread-b"), &request);

    assert_eq!(first, second);
    assert_ne!(first, other);
    assert!(uuid::Uuid::parse_str(&first).is_ok());
}

#[test]
fn conversation_id_prefers_prior_cursor_metadata() {
    let prior = uuid::Uuid::new_v4().to_string();
    let mut request = request();
    request
        .transcript
        .push(TranscriptItem::ProviderMetadata(json!({
            "provider": PROVIDER_CURSOR,
            "conversationId": prior,
        })));

    assert_eq!(
        cursor_conversation_id(&turn_context("thread-a"), &request),
        prior
    );
}

#[test]
fn request_parts_collect_tool_calls_and_results_for_history_import() {
    let mut request = request();
    request
        .transcript
        .push(TranscriptItem::ToolCall(ToolCallRecord {
            id: "toolu_read_123".to_string(),
            name: "read_file".to_string(),
            arguments: r#"{"path":"AGENTS.md"}"#.to_string(),
        }));
    request
        .transcript
        .push(TranscriptItem::ToolResult(ToolResultRecord {
            id: "toolu_read_123".to_string(),
            name: Some("read_file".to_string()),
            result: "first line".to_string(),
            display_payload: None,
            is_error: false,
        }));

    let (prompt, history, _images) = cursor_request_parts(&request);

    // The original user request stays the current prompt...
    assert!(prompt.contains("hello"));
    // ...and the tool call + result are replayed as native history.
    assert_eq!(history.len(), 2);
    assert!(matches!(
        &history[0],
        CursorHistoryMessage::AssistantToolCall { id, name, args_json }
            if id == "toolu_read_123" && name == "read_file" && args_json.contains("AGENTS.md")
    ));
    assert!(matches!(
        &history[1],
        CursorHistoryMessage::ToolResult { id, content, is_error, .. }
            if id == "toolu_read_123" && content == "first line" && !*is_error
    ));
}

#[test]
fn validation_allows_roder_tool_requests() {
    let mut request = request();
    request.tools.push(roder_api::tools::ToolSpec {
        name: "read_file".to_string(),
        description: "Read a file".to_string(),
        parameters: json!({
            "type": "object",
            "properties": { "path": { "type": "string" } },
            "required": ["path"],
            "additionalProperties": false
        }),
    });
    assert!(validate_request(&request).is_ok());
    assert_eq!(cursor_mcp_tools_from_request(&request)[0].name, "read_file");
}

#[test]
fn token_estimator_produces_nonzero_prompt_and_ceil_output_counts() {
    assert_eq!(estimate_prompt_tokens("abc"), 1);
    assert_eq!(estimate_text_tokens("abcd"), 1);
    assert_eq!(estimate_text_tokens("abcde"), 2);
}

#[test]
fn local_summary_keeps_the_stable_context_head_before_it() {
    // The runtime trims history at the summary and leaves the stable context
    // head in front of it; the head must reach the model.
    let mut request = request();
    request.transcript = vec![
        TranscriptItem::UserMessage(UserMessage::text("workspace instructions")),
        TranscriptItem::ContextCompaction(roder_api::transcript::ContextCompactionRecord::new(
            "durable state snapshot",
        )),
        TranscriptItem::UserMessage(UserMessage::text("continue after compact")),
    ];

    let (prompt, history, _images) = cursor_request_parts(&request);

    assert!(prompt.contains("continue after compact"));
    assert!(matches!(
        history.as_slice(),
        [
            CursorHistoryMessage::User { text: head, .. },
            CursorHistoryMessage::User { text: summary, .. },
        ] if head == "workspace instructions"
            && summary == "Context summary:\ndurable state snapshot"
    ));
}
