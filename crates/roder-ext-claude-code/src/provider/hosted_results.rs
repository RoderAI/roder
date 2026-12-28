//! Results of MCP tools the `claude` CLI runs itself.
//!
//! The CLI reports them in user messages, which the SDK's event stream leaves
//! out. Its post-tool hooks carry the same results with the tool-use id.

use claude_code_sdk_rust::types::{HookCallback, HookEvent, HookMatcher};
use claude_code_sdk_rust::{ClaudeAgentOptions, StreamEvent};
use serde_json::{Value, json};
use tokio::sync::mpsc::{self, UnboundedReceiver};

/// Every MCP tool except Roder's own, which report through the runtime.
const HOSTED_TOOL_MATCHER: &str = "mcp__(?!roder__).*";
const OUTPUT_LIMIT: usize = 64 * 1024;

/// Add the hooks to `options` and return the results they report.
pub(super) fn capture(options: &mut ClaudeAgentOptions) -> UnboundedReceiver<StreamEvent> {
    let (tx, rx) = mpsc::unbounded_channel();
    for event in [HookEvent::PostToolUse, HookEvent::PostToolUseFailure] {
        let tx = tx.clone();
        let callback = HookCallback::new(move |input, tool_use_id, _context| {
            if let Some(result) = tool_result(&input, tool_use_id) {
                let _ = tx.send(result);
            }
            async { Ok(json!({})) }
        });
        options
            .hooks
            .entry(event.into())
            .or_default()
            .push(HookMatcher::new(callback).matcher(HOSTED_TOOL_MATCHER));
    }
    rx
}

fn tool_result(input: &Value, tool_use_id: Option<String>) -> Option<StreamEvent> {
    let tool_use_id = input["tool_use_id"]
        .as_str()
        .map(str::to_owned)
        .or(tool_use_id)?;
    let error = input.get("error").filter(|error| !error.is_null());
    Some(StreamEvent::ToolResult {
        tool_use_id,
        content: error.or_else(|| input.get("tool_response")).cloned(),
        is_error: Some(error.is_some()),
    })
}

/// Forward `events` with `results` merged in. Stream events go first, so a
/// call's start always precedes its result.
pub(super) fn merge(
    mut events: UnboundedReceiver<StreamEvent>,
    mut results: UnboundedReceiver<StreamEvent>,
) -> UnboundedReceiver<StreamEvent> {
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let event = tokio::select! {
                biased;
                // Dropping `events` tells the SDK to stop the CLI.
                _ = tx.closed() => return,
                event = events.recv() => match event {
                    Some(event) => event,
                    None => return,
                },
                Some(result) = results.recv() => result,
            };
            let _ = tx.send(event);
        }
    });
    rx
}

/// Readable text for a tool result. Images are named, not inlined: their
/// base64 would swamp the thread history.
pub(super) fn output_text(content: Option<&Value>) -> String {
    let mut text = match content {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks.iter().map(block_text).collect::<Vec<_>>().join("\n"),
        Some(value) => pretty(value),
    };
    if text.len() > OUTPUT_LIMIT {
        text.truncate(text.floor_char_boundary(OUTPUT_LIMIT));
        text.push_str("\n... output truncated ...");
    }
    text
}

fn block_text(block: &Value) -> String {
    match block["type"].as_str() {
        Some("text") => block["text"].as_str().unwrap_or_default().to_owned(),
        Some("image") => {
            let source = &block["source"];
            let kind = source["media_type"]
                .as_str()
                .or_else(|| block["mimeType"].as_str())
                .unwrap_or("image");
            let data = source["data"].as_str().or_else(|| block["data"].as_str());
            match data {
                Some(data) => format!("[{kind}, {} KB]", (data.len() * 3 / 4).div_ceil(1024)),
                None => format!("[{kind}]"),
            }
        }
        _ => pretty(block),
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use claude_code_sdk_rust::types::HookContext;

    #[tokio::test]
    async fn hooks_report_results_and_failures_with_their_call_id() {
        let mut options = ClaudeAgentOptions::builder().build();
        let mut results = capture(&mut options);
        for (event, input) in [
            (
                "PostToolUse",
                json!({"tool_use_id": "a", "tool_response": [{"type": "text", "text": "hi"}]}),
            ),
            (
                "PostToolUseFailure",
                json!({"tool_use_id": "b", "error": "boom"}),
            ),
        ] {
            let matcher = &options.hooks[event][0];
            assert_eq!(matcher.matcher.as_deref(), Some(HOSTED_TOOL_MATCHER));
            let reply = matcher.hooks[0]
                .call(input, None, HookContext::default())
                .await
                .unwrap();
            assert_eq!(reply, json!({}), "the hook must not influence the call");
        }
        let mut seen = Vec::new();
        while let Ok(StreamEvent::ToolResult {
            tool_use_id,
            content,
            is_error,
        }) = results.try_recv()
        {
            seen.push((tool_use_id, output_text(content.as_ref()), is_error));
        }
        assert_eq!(
            seen,
            [
                ("a".to_string(), "hi".to_string(), Some(false)),
                ("b".to_string(), "boom".to_string(), Some(true)),
            ]
        );
    }

    #[tokio::test]
    async fn merged_stream_ends_with_the_cli_and_releases_it_when_dropped() {
        let (tx, events) = mpsc::unbounded_channel();
        // Held open, as the hooks do for as long as the options live.
        let (results_tx, results) = mpsc::unbounded_channel();
        let mut merged = merge(events, results);
        results_tx
            .send(StreamEvent::ContentChunk("result".into()))
            .unwrap();
        assert!(merged.recv().await.is_some());
        drop(tx);
        assert!(merged.recv().await.is_none());

        let (tx, events) = mpsc::unbounded_channel::<StreamEvent>();
        let (_results_tx, results) = mpsc::unbounded_channel();
        drop(merge(events, results));
        tokio::time::timeout(std::time::Duration::from_secs(5), tx.closed())
            .await
            .expect("dropping the merged stream must drop the CLI stream");
    }

    #[test]
    fn output_names_images_and_caps_long_text() {
        let content = json!([
            {"type": "text", "text": "Took a screenshot"},
            {"type": "image", "source": {"media_type": "image/png", "data": "A".repeat(4096)}},
        ]);
        assert_eq!(
            output_text(Some(&content)),
            "Took a screenshot\n[image/png, 3 KB]"
        );
        let long = output_text(Some(&json!("\u{754c}".repeat(OUTPUT_LIMIT))));
        assert!(long.len() < OUTPUT_LIMIT + 64);
        assert!(long.ends_with("... output truncated ..."));
    }
}
