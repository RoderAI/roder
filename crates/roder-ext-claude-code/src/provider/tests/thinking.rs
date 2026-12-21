use super::*;

fn chunk(text: &str, signed: bool) -> StreamEvent {
    StreamEvent::ThinkingChunk {
        thinking: text.into(),
        signature: signed.then(|| "signature".into()),
    }
}

#[tokio::test]
async fn thinking_echoes_are_skipped_without_losing_repeated_deltas_or_final_only_blocks() {
    let engine = ClaudeCodeEngine::new_with_runner(
        ClaudeCodeConfig::default(),
        Arc::new(FakeRunner {
            events: vec![
                chunk("check ", false),
                chunk("check ", false),
                chunk("again", false),
                chunk("check check ", true),
                chunk("again", true),
                assistant_complete("", "sonnet", None, "session"),
                chunk("again", true),
                assistant_complete("", "sonnet", None, "session"),
                turn_complete("session"),
            ],
        }),
    );
    let events = collect_events(&engine, request()).await;
    let deltas: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            InferenceEvent::ReasoningDelta(delta) => Some(delta.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(deltas, ["check ", "check ", "again", "again"]);
}
