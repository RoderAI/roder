use super::*;

fn space(kind: KeyEventKind) -> KeyEvent {
    KeyEvent::new_with_kind(KeyCode::Char(' '), KeyModifiers::NONE, kind)
}

#[test]
fn voice_command_parser_matches_claude_style_modes() {
    assert_eq!(
        VoiceCommandAction::parse("").unwrap(),
        VoiceCommandAction::Toggle
    );
    assert_eq!(
        VoiceCommandAction::parse("hold").unwrap(),
        VoiceCommandAction::Enable(VoiceMode::Hold)
    );
    assert_eq!(
        VoiceCommandAction::parse("tap").unwrap(),
        VoiceCommandAction::Enable(VoiceMode::Tap)
    );
    assert_eq!(
        VoiceCommandAction::parse("off").unwrap(),
        VoiceCommandAction::Disable
    );
    assert!(VoiceCommandAction::parse("translate").is_err());
}

#[tokio::test]
async fn hold_mode_starts_on_first_blank_space_and_stops_on_release() {
    let mut state = VoiceState {
        enabled: true,
        record_command: Some("printf audio".to_string()),
        ..VoiceState::default()
    };
    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), true),
        VoiceKeyAction::Start
    );
    state.recording = Some(VoiceRecording {
        process: spawn_recording_command("printf audio").unwrap(),
        trigger: VoiceTrigger::Keyboard,
        started_at: Instant::now(),
        last_space_at: Instant::now(),
        refreshed_by_hold: false,
    });
    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), true),
        VoiceKeyAction::Consumed
    );
    assert_eq!(
        state.handle_key(space(KeyEventKind::Repeat), true),
        VoiceKeyAction::Consumed
    );
    assert_eq!(
        state.handle_key(space(KeyEventKind::Release), true),
        VoiceKeyAction::Stop
    );
}

#[tokio::test]
async fn tap_mode_toggles_when_composer_is_empty() {
    let mut state = VoiceState {
        enabled: true,
        mode: VoiceMode::Tap,
        record_command: Some("printf audio".to_string()),
        ..VoiceState::default()
    };
    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), false),
        VoiceKeyAction::Pass
    );
    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), true),
        VoiceKeyAction::Start
    );
    state.recording = Some(VoiceRecording {
        process: spawn_recording_command("printf audio").unwrap(),
        trigger: VoiceTrigger::Keyboard,
        started_at: Instant::now(),
        last_space_at: Instant::now(),
        refreshed_by_hold: false,
    });
    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), false),
        VoiceKeyAction::Stop
    );
}

#[tokio::test]
async fn hold_mode_without_refresh_does_not_idle_stop() {
    let mut state = VoiceState {
        enabled: true,
        hold_idle_stop: Duration::from_millis(100),
        ..VoiceState::default()
    };
    let started_at = Instant::now() - Duration::from_secs(5);
    state.recording = Some(VoiceRecording {
        process: spawn_recording_command("printf audio").unwrap(),
        trigger: VoiceTrigger::Keyboard,
        started_at,
        last_space_at: started_at,
        refreshed_by_hold: false,
    });

    assert!(state.take_idle_hold_recording(Instant::now()).is_none());
}

#[tokio::test]
async fn hold_mode_idle_stops_after_refresh_gap() {
    let mut state = VoiceState {
        enabled: true,
        hold_idle_stop: Duration::from_millis(100),
        ..VoiceState::default()
    };
    let started_at = Instant::now() - Duration::from_secs(5);
    state.recording = Some(VoiceRecording {
        process: spawn_recording_command("printf audio").unwrap(),
        trigger: VoiceTrigger::Keyboard,
        started_at,
        last_space_at: Instant::now() - Duration::from_millis(150),
        refreshed_by_hold: true,
    });

    assert!(state.take_idle_hold_recording(Instant::now()).is_some());
}

#[tokio::test]
async fn hold_mode_second_space_after_gap_stops_recording() {
    let mut state = VoiceState {
        enabled: true,
        ..VoiceState::default()
    };
    state.recording = Some(VoiceRecording {
        process: spawn_recording_command("printf audio").unwrap(),
        trigger: VoiceTrigger::Keyboard,
        started_at: Instant::now() - Duration::from_secs(2),
        last_space_at: Instant::now() - MANUAL_STOP_KEY_GAP - Duration::from_millis(1),
        refreshed_by_hold: false,
    });

    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), true),
        VoiceKeyAction::Stop
    );
}

#[tokio::test]
async fn hold_mode_refresh_prevents_space_from_toggling_stop() {
    let mut state = VoiceState {
        enabled: true,
        ..VoiceState::default()
    };
    state.recording = Some(VoiceRecording {
        process: spawn_recording_command("printf audio").unwrap(),
        trigger: VoiceTrigger::Keyboard,
        started_at: Instant::now() - Duration::from_secs(2),
        last_space_at: Instant::now() - MANUAL_STOP_KEY_GAP - Duration::from_millis(1),
        refreshed_by_hold: true,
    });

    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), true),
        VoiceKeyAction::Consumed
    );
}

#[cfg(unix)]
mod dictation {
    use super::*;
    use crate::app::tests::{RecordingClient, test_app_with_client};
    use crate::app::{NativeInput, NativeSurface};
    use std::sync::Arc;

    fn app(command: &str) -> TuiApp<RecordingClient> {
        let runtime = Arc::new(roder_core::Runtime::fake().unwrap());
        let server = Arc::new(roder_app_server::AppServer::new(runtime));
        let mut app = test_app_with_client(RecordingClient::new(), server);
        app.voice.record_command = Some(command.into());
        app.composer.insert_str("Draft");
        app
    }

    async fn wait_for_capture(app: &mut TuiApp<RecordingClient>) {
        let capture = &mut app.voice.recording.as_mut().unwrap().process;
        tokio::time::timeout(Duration::from_secs(5), async {
            while capture.exit_status().is_none() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("fixture recorder exits without blocking on its output pipe");
    }

    async fn wait_for_transcript(app: &mut TuiApp<RecordingClient>) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while app.voice.is_busy() {
                app.finish_voice_transcription_if_ready().await;
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("mock transcription");
    }

    #[tokio::test]
    async fn click_records_then_appends_to_draft_without_enabling_keyboard_shortcuts() {
        let mut app = app("printf audio");
        let (mut host, _) = NativeSurface::new();
        app.handle_native_command(NativeInput::ToggleDictation, &mut host)
            .await;
        assert_eq!(
            app.native_view_state().dictation,
            NativeDictation::Recording
        );
        assert!(!app.voice.enabled);
        wait_for_capture(&mut app).await;
        app.handle_native_command(NativeInput::ToggleDictation, &mut host)
            .await;
        assert_eq!(
            app.native_view_state().dictation,
            NativeDictation::Transcribing
        );
        app.handle_native_command(NativeInput::ToggleDictation, &mut host)
            .await;
        wait_for_transcript(&mut app).await;
        let frame = app.native_view_state();
        assert_eq!(frame.dictation, NativeDictation::Idle);
        assert_eq!(frame.composer, "Draft dictated text");
        assert!(!app.voice.enabled);
        let requests = app.client.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "speech/transcribe");
        assert_eq!(
            requests[0].params.as_ref().unwrap()["audio"]["bytesBase64"],
            "YXVkaW8="
        );
    }

    #[tokio::test]
    async fn return_confirms_once_without_sending_the_draft() {
        let mut app = app("printf audio");
        let (mut host, _) = NativeSurface::new();
        app.handle_native_command(NativeInput::ToggleDictation, &mut host)
            .await;
        wait_for_capture(&mut app).await;
        assert!(app.native_view_state().recording_info.is_some());
        for _ in 0..2 {
            app.handle_input_event_on(
                crossterm::event::Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
                Some(&mut host),
            )
            .await;
            assert_eq!(
                app.native_view_state().dictation,
                NativeDictation::Transcribing
            );
        }
        wait_for_transcript(&mut app).await;
        assert_eq!(app.native_view_state().composer, "Draft dictated text");
        let requests = app.client.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "speech/transcribe");
        let params = requests[0].params.as_ref().unwrap();
        assert!(params["provider"].is_null() && params["model"].is_null());
    }

    #[tokio::test]
    async fn cancel_or_escape_discards_audio_without_starting_transcription() {
        let mut app = app("cat");
        let (mut host, _) = NativeSurface::new();
        app.voice.enabled = true;
        for cancel in [true, false] {
            app.handle_native_command(NativeInput::ToggleDictation, &mut host)
                .await;
            assert!(!app.handle_voice_key(space(KeyEventKind::Release)));
            assert_eq!(
                app.native_view_state().dictation,
                NativeDictation::Recording
            );
            if cancel {
                app.handle_native_command(NativeInput::CancelDictation, &mut host)
                    .await;
            } else {
                app.handle_input_event_on(
                    crossterm::event::Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
                    Some(&mut host),
                )
                .await;
            }
            assert_eq!(app.native_view_state().dictation, NativeDictation::Idle);
            assert!(app.confirm_dialog.is_none());
        }
        assert_eq!(app.native_view_state().composer, "Draft");
        assert!(app.client.requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn recorder_failure_does_not_send_partial_audio_or_change_the_draft() {
        let mut app = app("sh -c 'printf partial; echo denied >&2; exit 1'");
        app.toggle_dictation();
        wait_for_capture(&mut app).await;
        app.poll_voice_recording(Instant::now());
        wait_for_transcript(&mut app).await;
        assert_eq!(app.native_view_state().composer, "Draft");
        assert!(app.events.iter().any(|line| line.contains("denied")));
        assert!(app.client.requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn empty_audio_returns_to_idle_without_contacting_the_provider() {
        let mut app = app("true");
        app.toggle_dictation();
        wait_for_capture(&mut app).await;
        app.toggle_dictation();
        wait_for_transcript(&mut app).await;
        assert_eq!(app.native_view_state().dictation, NativeDictation::Idle);
        assert_eq!(app.native_view_state().composer, "Draft");
        assert!(app.events.iter().any(|line| line.contains("no audio")));
        assert!(app.client.requests.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn spaces_in_picker_search_do_not_start_the_recorder() {
        let mut app = app("cat");
        app.composer = composer_textarea(app.theme);
        app.voice.enabled = true;
        let (mut host, _) = NativeSurface::new();
        app.handle_native_command(NativeInput::Models, &mut host)
            .await;
        app.handle_input_event_on(
            crossterm::event::Event::Key(space(KeyEventKind::Press)),
            Some(&mut host),
        )
        .await;
        assert_eq!(app.native_view_state().dictation, NativeDictation::Idle);
        assert_eq!(app.native_view_state().palette.unwrap().query, " ");
        app.handle_input_event_on(
            crossterm::event::Event::Key(space(KeyEventKind::Press)),
            None,
        )
        .await;
        assert_eq!(app.native_view_state().dictation, NativeDictation::Idle);
        assert_eq!(app.native_view_state().palette.unwrap().query, "  ");
    }

    #[tokio::test]
    async fn late_transcript_after_cancel_is_not_inserted() {
        // A recorder that writes more than a pipe buffer must not stall.
        let mut app = app("dd if=/dev/zero bs=1024 count=256");
        let (mut host, _) = NativeSurface::new();
        app.toggle_dictation();
        wait_for_capture(&mut app).await;
        app.toggle_dictation();
        app.client.next_request().await;
        app.handle_native_command(NativeInput::CancelDictation, &mut host)
            .await;
        app.finish_voice_transcription_if_ready().await;
        assert_eq!(app.native_view_state().dictation, NativeDictation::Idle);
        assert_eq!(app.native_view_state().composer, "Draft");
    }
}
