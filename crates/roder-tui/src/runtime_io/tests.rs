use super::*;
use crossterm::event::{KeyEvent, KeyEventKind};
use std::collections::VecDeque;

#[cfg(unix)]
/// Runs `script` the way the respawn wrapper does and returns the value of
/// `name` as the exec'd process would see it.
fn env_after_sourcing(script: &[u8], name: &str) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!(
        "roder-env-script-test-{}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("env.sh");
    std::fs::write(&file, script).unwrap();
    let output = std::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(format!(r#". "$0"; printf %s "${name}""#))
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success());
    output.stdout
}

#[cfg(unix)]
#[test]
fn respawn_env_script_round_trips_awkward_values() {
    use std::os::unix::ffi::OsStringExt;
    let os = std::ffi::OsString::from;
    let tricky = "it's \"quoted\" $HOME `uname`\nsecond line \\ end";
    let script = respawn_env_script([
        (os("RODER_TEST_TRICKY"), os(tricky)),
        (
            os("RODER_TEST_NON_UTF8"),
            std::ffi::OsString::from_vec(vec![b'a', 0xff, b'z']),
        ),
        (os("OPENROUTER_API_KEY"), os("sk-test")),
    ]);

    assert_eq!(
        env_after_sourcing(&script, "RODER_TEST_TRICKY"),
        tricky.as_bytes()
    );
    assert_eq!(
        env_after_sourcing(&script, "RODER_TEST_NON_UTF8"),
        vec![b'a', 0xff, b'z']
    );
    assert_eq!(
        env_after_sourcing(&script, "OPENROUTER_API_KEY"),
        b"sk-test"
    );
}

#[cfg(unix)]
#[test]
fn respawn_env_script_skips_tmux_owned_and_invalid_names() {
    let os = std::ffi::OsString::from;
    let script = String::from_utf8(respawn_env_script([
        (os("TMUX"), os("/tmp/tmux-501/default,1,0")),
        (os("TMUX_PANE"), os("%3")),
        (os(TMUX_KEYS_READY_ENV), os("stale")),
        (os("BROKEN=NAME"), os("x")),
        (os("1LEADING_DIGIT"), os("x")),
        (os(""), os("x")),
        (os("KEEP_ME"), os("ok")),
    ]))
    .unwrap();

    assert_eq!(script, "export KEEP_ME='ok'\n");
}

#[cfg(unix)]
#[test]
fn respawn_wrapper_removes_its_handoff_files() {
    let dir = std::env::temp_dir().join(format!("roder-wrapper-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("env.sh");
    std::fs::write(&file, "export RODER_WRAPPED='yes'\n").unwrap();

    let output = std::process::Command::new("/bin/sh")
        .args(["-c", RESPAWN_WRAPPER])
        .arg(&file)
        .args(["/bin/sh", "-c", "printf %s \"$RODER_WRAPPED\""])
        .output()
        .unwrap();

    assert_eq!(output.stdout, b"yes");
    assert!(!file.exists(), "secrets file should be deleted");
    assert!(!dir.exists(), "private directory should be removed");
}

#[test]
fn system_clock_moves_forward() {
    let clock = SystemClock;
    assert!(clock.now() <= Instant::now());
}

#[test]
fn keyboard_enhancements_request_all_keys_for_command_backspace() {
    assert!(
        keyboard_enhancement_flags().contains(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    );
    assert!(
        keyboard_enhancement_flags()
            .contains(KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES)
    );
    assert!(keyboard_enhancement_flags().contains(KeyboardEnhancementFlags::REPORT_EVENT_TYPES));
    // Required so terminals that fully implement the Kitty protocol (Ghostty) send
    // the shifted codepoint, letting crossterm emit uppercase/shifted symbols.
    assert!(keyboard_enhancement_flags().contains(KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS));
}

#[test]
fn ui_input_records_keys_paste_mouse_and_resize() {
    assert_eq!(
        recorded_ui_input_from_event(&Event::Key(KeyEvent::new_with_kind(
            KeyCode::Char('p'),
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
            KeyEventKind::Press,
        ))),
        Some(RecordedUiInput::Key {
            code: "char".to_string(),
            char: Some('p'),
            modifiers: vec!["control".to_string(), "shift".to_string()],
        })
    );
    assert_eq!(
        recorded_ui_input_from_event(&Event::Paste("hello".to_string())),
        Some(RecordedUiInput::Paste {
            text: "hello".to_string()
        })
    );
    assert_eq!(
        recorded_ui_input_from_event(&Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 7,
            row: 3,
            modifiers: KeyModifiers::ALT,
        })),
        Some(RecordedUiInput::Mouse {
            kind: RecordedMouseEventKind::Down {
                button: RecordedMouseButton::Left,
            },
            column: 7,
            row: 3,
            modifiers: vec!["alt".to_string()],
        })
    );
    assert_eq!(
        recorded_ui_input_from_event(&Event::Resize(120, 36)),
        Some(RecordedUiInput::Resize {
            cols: 120,
            rows: 36,
        })
    );
}

#[test]
fn recording_input_source_records_before_returning_event() {
    struct FakeInputSource {
        events: VecDeque<Event>,
    }

    impl TuiInputSource for FakeInputSource {
        fn poll(&self, _timeout: Duration) -> io::Result<bool> {
            Ok(!self.events.is_empty())
        }

        fn read(&mut self) -> io::Result<Event> {
            self.events
                .pop_front()
                .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "no event"))
        }
    }

    let source = FakeInputSource {
        events: VecDeque::from([Event::Resize(80, 24)]),
    };
    let mut recorded = Vec::new();
    let mut source = RecordingInputSource::new(source, |input| {
        recorded.push(input);
        Ok(())
    });

    assert!(source.poll(Duration::ZERO).unwrap());
    assert_eq!(source.read().unwrap(), Event::Resize(80, 24));

    assert_eq!(
        recorded,
        vec![RecordedUiInput::Resize { cols: 80, rows: 24 }]
    );
}
