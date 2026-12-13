use super::*;

#[test]
fn keyboard_enhancements_request_all_keys_for_command_backspace() {
    assert!(
        keyboard_enhancement_flags().contains(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
    );
    assert!(
        keyboard_enhancement_flags()
            .contains(KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES)
    );
    assert!(keyboard_enhancement_flags().contains(KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS));
}

#[test]
fn key_release_events_are_ignored() {
    let press = KeyEvent::new_with_kind(
        KeyCode::Char('p'),
        KeyModifiers::CONTROL,
        KeyEventKind::Press,
    );
    let repeat = KeyEvent::new_with_kind(
        KeyCode::Char('p'),
        KeyModifiers::CONTROL,
        KeyEventKind::Repeat,
    );
    let release = KeyEvent::new_with_kind(
        KeyCode::Char('p'),
        KeyModifiers::CONTROL,
        KeyEventKind::Release,
    );

    assert!(should_handle_key_event(press));
    assert!(should_handle_key_event(repeat));
    assert!(!should_handle_key_event(release));
}

#[test]
fn timeline_mouse_click_takes_precedence_over_text_selection() {
    let mut app = test_app();
    app.timeline.record_tool_requested(
        "call_1".to_string(),
        ToolTimelineEntry::new("shell", r#"{"command":"printf hello"}"#),
    );
    app.timeline
        .record_tool_completed("call_1", false, Some("hello".to_string()));

    let transcript_area = Rect::new(0, 1, 100, 18);
    let _ = app.transcript(transcript_area);

    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: 2,
        row: transcript_area.y,
        modifiers: KeyModifiers::empty(),
    });

    assert!(app.tool_detail_modal.is_some());
    assert!(app.mouse_selection.is_none());
}

#[test]
fn user_input_dialog_parses_questions_and_options() {
    let state = UserInputDialogState::from_event(
        "req-1".to_string(),
        "turn-1".to_string(),
        &sample_user_input_questions(),
    )
    .expect("dialog parses");
    assert_eq!(state.questions.len(), 2);
    assert_eq!(state.current_question().id, "release");
    assert_eq!(state.current_question().options[0].label, "fix-first");
    assert_eq!(
        state.current_question().options[1].description,
        "Release and follow up."
    );
}

#[test]
fn user_input_dialog_ignores_questions_without_options() {
    let state = UserInputDialogState::from_event(
        "req-1".to_string(),
        "turn-1".to_string(),
        &serde_json::json!([{ "id": "free", "question": "Anything?" }]),
    );
    assert!(
        state.is_none(),
        "questions without options are not answerable"
    );
}

#[test]
fn user_input_dialog_edits_and_submits_multiline_text() {
    let questions = serde_json::json!([{
        "id": "body",
        "question": "Edit text",
        "textInput": {"placeholder": "", "prefill": "one\ntwo", "multiline": true}
    }]);
    let mut state = UserInputDialogState::from_event("req".into(), "turn".into(), &questions)
        .expect("text questions are answerable");
    let key = |code| crossterm::event::KeyEvent::new(code, KeyModifiers::NONE);
    assert!(matches!(
        dialog::text_user_input_action(&mut state, key(KeyCode::Enter)),
        UserInputKeyAction::Ignore,
    ));
    dialog::paste_user_input(&mut state, "three");
    assert!(matches!(
        dialog::text_user_input_action(&mut state, key(KeyCode::F(2))),
        UserInputKeyAction::Confirm,
    ));
    assert!(state.commit_current());
    assert_eq!(state.answers["body"], "one\ntwo\nthree");
}

#[test]
fn user_input_dialog_navigation_wraps() {
    let mut state = UserInputDialogState::from_event(
        "req-1".to_string(),
        "turn-1".to_string(),
        &sample_user_input_questions(),
    )
    .unwrap();
    assert_eq!(state.selected, 0);
    state.select_previous();
    assert_eq!(
        state.selected, 1,
        "up from the first option wraps to the last"
    );
    state.select_next();
    assert_eq!(state.selected, 0, "down wraps back to the first option");
}

#[test]
fn user_input_dialog_collects_answers_across_questions() {
    let mut state = UserInputDialogState::from_event(
        "req-1".to_string(),
        "turn-1".to_string(),
        &sample_user_input_questions(),
    )
    .unwrap();
    // Answer the first question with its second option.
    state.select_next();
    assert!(!state.commit_current(), "more questions remain");
    assert_eq!(state.current, 1);
    assert_eq!(state.selected, 0, "selection resets for the next question");
    // Answer the second question with its first option.
    assert!(state.commit_current(), "all questions answered");
    assert_eq!(state.answers["release"], "ship-anyway");
    assert_eq!(state.answers["scope"], "claude-code");
}

#[test]
fn user_input_key_mapping_matches_navigation_and_selection() {
    assert_eq!(
        user_input_action_for_key(KeyEvent::from(KeyCode::Up)),
        UserInputKeyAction::SelectPrevious
    );
    assert_eq!(
        user_input_action_for_key(KeyEvent::from(KeyCode::Down)),
        UserInputKeyAction::SelectNext
    );
    assert_eq!(
        user_input_action_for_key(KeyEvent::from(KeyCode::Char('2'))),
        UserInputKeyAction::SelectIndex(1)
    );
    assert_eq!(
        user_input_action_for_key(KeyEvent::from(KeyCode::Enter)),
        UserInputKeyAction::Confirm
    );
    assert_eq!(
        user_input_action_for_key(KeyEvent::from(KeyCode::Esc)),
        UserInputKeyAction::Cancel
    );
}

#[test]
fn confirm_dialog_defaults_to_yes_to_preserve_enter_confirm() {
    let state = ConfirmDialogState::new(ConfirmDialog::Interrupt);

    assert_eq!(state.terminal_choice(), ConfirmChoice::Yes);
    assert_eq!(
        confirm_action_for_key(KeyCode::Enter, state.terminal_choice()),
        ConfirmKeyAction::Confirm
    );
}

#[test]
fn swarm_policy_gating_classifies_modes() {
    assert!(policy_mode_gates_swarm(PolicyMode::Default));
    assert!(policy_mode_gates_swarm(PolicyMode::Plan));
    assert!(!policy_mode_gates_swarm(PolicyMode::AcceptAll));
    assert!(!policy_mode_gates_swarm(PolicyMode::Bypass));
    // The recommended switch target is always a non-gating mode.
    for mode in [
        PolicyMode::Default,
        PolicyMode::Plan,
        PolicyMode::AcceptAll,
        PolicyMode::Bypass,
    ] {
        assert!(!policy_mode_gates_swarm(swarm_policy_switch_target(mode)));
    }
}

#[test]
fn entering_swarm_from_gating_mode_offers_policy_switch() {
    let mut app = test_app();
    app.policy_mode = PolicyMode::Default;
    app.swarm_mode = true;

    app.maybe_prompt_swarm_policy_switch();

    match app.confirm_dialog.as_ref().map(|state| &state.dialog) {
        Some(ConfirmDialog::SwarmPolicySwitch {
            from_mode,
            target_mode,
        }) => {
            assert_eq!(*from_mode, PolicyMode::Default);
            assert_eq!(*target_mode, PolicyMode::AcceptAll);
        }
        other => panic!("expected a swarm policy-switch dialog, got {other:?}"),
    }
}

#[test]
fn entering_swarm_from_non_gating_mode_does_not_prompt() {
    let mut app = test_app();
    app.policy_mode = PolicyMode::Bypass;
    app.swarm_mode = true;

    app.maybe_prompt_swarm_policy_switch();

    assert!(
        app.confirm_dialog.is_none(),
        "Bypass already runs unattended, so no policy-switch prompt is needed"
    );
}

#[test]
fn swarm_policy_prompt_does_not_clobber_an_open_dialog() {
    let mut app = test_app();
    app.policy_mode = PolicyMode::Plan;
    app.swarm_mode = true;
    app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Interrupt));

    app.maybe_prompt_swarm_policy_switch();

    assert!(
        matches!(
            app.confirm_dialog.as_ref().map(|state| &state.dialog),
            Some(ConfirmDialog::Interrupt)
        ),
        "an already-open modal must take precedence over the swarm prompt"
    );
}

#[test]
fn confirm_dialog_arrow_keys_select_yes_and_no() {
    assert_eq!(
        confirm_action_for_key(KeyCode::Left, ConfirmChoice::No),
        ConfirmKeyAction::Select(ConfirmChoice::Yes)
    );
    assert_eq!(
        confirm_action_for_key(KeyCode::Right, ConfirmChoice::Yes),
        ConfirmKeyAction::Select(ConfirmChoice::No)
    );
    assert_eq!(
        confirm_action_for_key(KeyCode::Enter, ConfirmChoice::No),
        ConfirmKeyAction::Cancel
    );
}

#[test]
fn confirm_dialog_keeps_y_and_n_quickbinds() {
    assert_eq!(
        confirm_action_for_key(KeyCode::Char('y'), ConfirmChoice::No),
        ConfirmKeyAction::Confirm
    );
    assert_eq!(
        confirm_action_for_key(KeyCode::Char('n'), ConfirmChoice::Yes),
        ConfirmKeyAction::Cancel
    );
}

#[test]
fn approval_confirm_dialog_allows_policy_mode_shortcut() {
    let approval = ConfirmDialogState::new(ConfirmDialog::ToolApproval {
        turn_id: "turn-1".into(),
        approval_id: "approval-1".to_string(),
        tool_name: "write_file".to_string(),
        reason: None,
    });
    let exit = ConfirmDialogState::new(ConfirmDialog::Exit);

    assert!(confirm_dialog_allows_policy_switch(&approval));
    assert!(!confirm_dialog_allows_policy_switch(&exit));
    assert!(is_policy_mode_shortcut_key(KeyEvent::new(
        KeyCode::BackTab,
        KeyModifiers::SHIFT
    )));
}

#[test]
fn plan_panel_toggle_key_uses_ctrl_t() {
    assert!(is_plan_panel_toggle_key(KeyEvent::new(
        KeyCode::Char('t'),
        KeyModifiers::CONTROL
    )));
    assert!(!is_plan_panel_toggle_key(KeyEvent::new(
        KeyCode::Char('t'),
        KeyModifiers::NONE
    )));
    assert!(!is_plan_panel_toggle_key(KeyEvent::new(
        KeyCode::Char('l'),
        KeyModifiers::CONTROL
    )));
}

#[test]
fn raw_tool_name_accepts_plain_tool_ids_only() {
    assert!(is_raw_tool_name("update_plan"));
    assert!(is_raw_tool_name("web-search.v1"));
    assert!(!is_raw_tool_name(""));
    assert!(!is_raw_tool_name("Update Plan awaiting approval"));
    assert!(!is_raw_tool_name("Grep path: crates query: thing"));
}

#[test]
fn session_tool_helpers_accept_namespaced_tool_ids() {
    assert!(is_stdin_tool("write_stdin"));
    assert!(is_stdin_tool("functions.write_stdin"));
    assert!(is_exec_session_tool("exec_command"));
    assert!(is_exec_session_tool("functions.exec_command"));
    assert!(!is_exec_session_tool("shell"));
}

#[test]
fn write_stdin_updates_original_exec_tool_in_timeline() {
    let mut app = test_app();
    app.record_tool_requested_with_id(
        "call_exec".to_string(),
        ToolTimelineEntry::new("exec_command", r#"{"cmd":"npm test"}"#),
    );
    app.record_tool_completed(
        "call_exec",
        false,
        Some(
            "Exit code: still running\nStatus: running\nWall time: 0.100 seconds\nSession id: 7\nOutput:\nstart"
                .to_string(),
        ),
    );
    app.record_tool_requested_with_id(
        "call_stdin".to_string(),
        ToolTimelineEntry::new("write_stdin", r#"{"session_id":7}"#),
    );
    app.record_tool_completed(
        "call_stdin",
        false,
        Some(
            "Exit code: still running\nStatus: running\nWall time: 0.200 seconds\nSession id: 7\nOutput:\ndone"
                .to_string(),
        ),
    );

    let rows = app
        .timeline
        .render(app.theme, Rect::new(0, 0, 100, 20))
        .text
        .lines
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>();

    assert_eq!(rows.iter().filter(|row| row.contains("↻")).count(), 1);
    assert!(rows.iter().any(|row| row.contains("Run  npm test")));
    assert!(rows.iter().any(|row| row.contains("done")));
    assert!(!rows.iter().any(|row| row.contains("Write Stdin")));
    assert!(app.exec_session_tools.contains_key(&7));

    app.record_tool_requested_with_id(
        "call_stdin_done".to_string(),
        ToolTimelineEntry::new("write_stdin", r#"{"session_id":7}"#),
    );
    app.record_tool_completed(
        "call_stdin_done",
        false,
        Some(
            "Exit code: 0\nStatus: completed\nWall time: 0.300 seconds\nSession id: 7\nOutput:\n(no output)"
                .to_string(),
        ),
    );
    assert!(!app.exec_session_tools.contains_key(&7));
}
