use std::sync::{Arc, Mutex};

use roder_api::interactive::{
    HoverCursor, InteractiveModifiers, InteractiveRegionHandler, KeyChord, RegionId, RegionRect,
};

use super::*;

type CommandCalls = Arc<Mutex<Vec<(String, Vec<String>)>>>;

#[derive(Clone, Default)]
struct FakeRunner {
    calls: CommandCalls,
    fail: bool,
}

#[async_trait::async_trait]
impl ScopedProcessRunner for FakeRunner {
    async fn run_scoped(&self, program: &str, args: &[String]) -> anyhow::Result<()> {
        self.calls
            .lock()
            .unwrap()
            .push((program.to_string(), args.to_vec()));
        if self.fail {
            anyhow::bail!("runner failed");
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
struct FakeClipboard {
    writes: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl ClipboardSink for FakeClipboard {
    async fn write_text(&self, text: &str) -> anyhow::Result<()> {
        self.writes.lock().unwrap().push(text.to_string());
        Ok(())
    }
}

#[derive(Clone, Default)]
struct FakeEvents {
    open_file_events: Arc<Mutex<Vec<TranscriptOpenFileEvent>>>,
}

#[async_trait::async_trait]
impl TranscriptAppEventSink for FakeEvents {
    async fn emit_open_file(&self, event: TranscriptOpenFileEvent) -> anyhow::Result<()> {
        self.open_file_events.lock().unwrap().push(event);
        Ok(())
    }
}

#[tokio::test]
async fn open_url_uses_platform_opener_when_policy_allows_processes() {
    let runner = FakeRunner::default();
    let clipboard = FakeClipboard::default();
    let actions =
        TranscriptRegionActions::new(runner.clone(), clipboard.clone(), PolicyMode::Default);

    let result = actions.open_url("https://example.com").await.unwrap();

    assert_eq!(
        result,
        TranscriptActionResult::OpenedUrl {
            url: "https://example.com".to_string()
        }
    );
    let calls = runner.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1.last().unwrap(), "https://example.com");
    assert!(clipboard.writes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn open_url_falls_back_to_clipboard_when_opener_fails() {
    let runner = FakeRunner {
        fail: true,
        ..FakeRunner::default()
    };
    let clipboard = FakeClipboard::default();
    let actions =
        TranscriptRegionActions::new(runner.clone(), clipboard.clone(), PolicyMode::Default);

    let result = actions.open_url("https://example.com").await.unwrap();

    assert!(matches!(
        result,
        TranscriptActionResult::CopiedToClipboard { .. }
    ));
    assert_eq!(runner.calls.lock().unwrap().len(), 1);
    assert_eq!(
        clipboard.writes.lock().unwrap().as_slice(),
        &["https://example.com".to_string()]
    );
}

#[tokio::test]
async fn url_click_handler_consumes_left_clicks() {
    let actions = TranscriptRegionActions::new(
        FakeRunner::default(),
        FakeClipboard::default(),
        PolicyMode::Default,
    );
    let region = InteractiveRegion {
        id: RegionId::from("url-1"),
        rect: RegionRect {
            x: 0,
            y: 0,
            width: 10,
            height: 1,
        },
        z: 0,
        kind: RegionKind::Url("https://example.com".to_string()),
        hover_cursor: HoverCursor::Pointer,
        keyboard_binding: Some(KeyChord {
            key: "enter".to_string(),
            modifiers: InteractiveModifiers::default(),
        }),
    };

    let outcome = actions
        .handle(
            InteractiveEvent::Click {
                region: "url-1".to_string(),
                modifiers: InteractiveModifiers::default(),
                button: InteractiveMouseButton::Left,
            },
            &region,
        )
        .await
        .unwrap();

    assert_eq!(outcome, HandlerOutcome::Consumed);
}

#[tokio::test]
async fn open_file_reference_uses_editor_when_policy_allows_processes() {
    let runner = FakeRunner::default();
    let events = FakeEvents::default();
    let actions = TranscriptFileActions::new(
        runner.clone(),
        events.clone(),
        PolicyMode::Default,
        false,
        Some("nvim".to_string()),
    );

    let result = actions
        .open_file_reference(PathBuf::from("src/lib.rs"), Some(42))
        .await
        .unwrap();

    assert_eq!(
        result,
        TranscriptActionResult::OpenedFile {
            path: PathBuf::from("src/lib.rs"),
            line: Some(42)
        }
    );
    assert_eq!(
        runner.calls.lock().unwrap().as_slice(),
        &[(
            "nvim".to_string(),
            vec!["+42".to_string(), "src/lib.rs".to_string()]
        )]
    );
    assert!(events.open_file_events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn open_file_reference_emits_app_server_event_when_headless() {
    let runner = FakeRunner::default();
    let events = FakeEvents::default();
    let actions = TranscriptFileActions::new(
        runner.clone(),
        events.clone(),
        PolicyMode::Default,
        true,
        Some("nvim".to_string()),
    );

    let result = actions
        .open_file_reference(PathBuf::from("src/lib.rs"), Some(42))
        .await
        .unwrap();

    assert_eq!(
        result,
        TranscriptActionResult::EmittedOpenFileEvent {
            path: PathBuf::from("src/lib.rs"),
            line: Some(42)
        }
    );
    assert!(runner.calls.lock().unwrap().is_empty());
    assert_eq!(
        events.open_file_events.lock().unwrap().as_slice(),
        &[TranscriptOpenFileEvent {
            path: PathBuf::from("src/lib.rs"),
            line: Some(42)
        }]
    );
}

#[tokio::test]
async fn file_reference_click_handler_consumes_left_clicks() {
    let actions = TranscriptFileActions::new(
        FakeRunner::default(),
        FakeEvents::default(),
        PolicyMode::Default,
        false,
        Some("nvim".to_string()),
    );
    let region = InteractiveRegion {
        id: RegionId::from("file-1"),
        rect: RegionRect {
            x: 0,
            y: 0,
            width: 10,
            height: 1,
        },
        z: 0,
        kind: RegionKind::FileReference {
            path: PathBuf::from("src/lib.rs"),
            line: Some(42),
        },
        hover_cursor: HoverCursor::Pointer,
        keyboard_binding: Some(KeyChord {
            key: "enter".to_string(),
            modifiers: InteractiveModifiers::default(),
        }),
    };

    let outcome = actions
        .handle(
            InteractiveEvent::Click {
                region: "file-1".to_string(),
                modifiers: InteractiveModifiers::default(),
                button: InteractiveMouseButton::Left,
            },
            &region,
        )
        .await
        .unwrap();

    assert_eq!(outcome, HandlerOutcome::Consumed);
}
