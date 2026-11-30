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
        child: spawn_recording_command("printf audio").unwrap(),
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
        child: spawn_recording_command("printf audio").unwrap(),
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
        child: spawn_recording_command("printf audio").unwrap(),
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
        child: spawn_recording_command("printf audio").unwrap(),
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
        child: spawn_recording_command("printf audio").unwrap(),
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
        child: spawn_recording_command("printf audio").unwrap(),
        started_at: Instant::now() - Duration::from_secs(2),
        last_space_at: Instant::now() - MANUAL_STOP_KEY_GAP - Duration::from_millis(1),
        refreshed_by_hold: true,
    });

    assert_eq!(
        state.handle_key(space(KeyEventKind::Press), true),
        VoiceKeyAction::Consumed
    );
}
