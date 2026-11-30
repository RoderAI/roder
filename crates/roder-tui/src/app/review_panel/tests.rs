use super::*;
use roder_api::review::{ReviewCodeLocation, ReviewLineRange};

fn finding(title: &str, priority: ReviewPriority, start: u32, end: u32) -> ReviewFinding {
    ReviewFinding {
        title: title.to_string(),
        body: "why this is wrong".to_string(),
        confidence_score: Some(0.8),
        priority,
        code_location: ReviewCodeLocation {
            absolute_file_path: "/repo/src/lib.rs".into(),
            line_range: ReviewLineRange { start, end },
        },
    }
}

fn panel() -> ReviewPanelState {
    ReviewPanelState::new(
        "review-1".to_string(),
        ReviewOutput {
            findings: vec![
                finding("first", ReviewPriority::P0, 10, 12),
                finding("second", ReviewPriority::P2, 40, 40),
            ],
            overall_correctness: Some("patch is incorrect".to_string()),
            overall_explanation: Some("two problems".to_string()),
            overall_confidence_score: Some(0.7),
        },
    )
}

fn press(state: &mut ReviewPanelState, code: KeyCode) -> ReviewPanelAction {
    state.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
}

#[test]
fn every_finding_starts_kept() {
    assert_eq!(panel().kept_indexes(), vec![0, 1]);
}

#[test]
fn space_toggles_only_the_selected_finding() {
    let mut state = panel();
    press(&mut state, KeyCode::Char(' '));
    assert_eq!(state.kept_indexes(), vec![1]);
    press(&mut state, KeyCode::Down);
    press(&mut state, KeyCode::Char(' '));
    assert!(state.kept_indexes().is_empty());
    press(&mut state, KeyCode::Char(' '));
    assert_eq!(state.kept_indexes(), vec![1]);
}

#[test]
fn keep_all_and_drop_all_apply_to_every_finding() {
    let mut state = panel();
    press(&mut state, KeyCode::Char('d'));
    assert!(state.kept_indexes().is_empty());
    press(&mut state, KeyCode::Char('a'));
    assert_eq!(state.kept_indexes(), vec![0, 1]);
}

#[test]
fn navigation_clamps_at_both_ends() {
    let mut state = panel();
    press(&mut state, KeyCode::Up);
    assert_eq!(state.selected(), Some(0));
    press(&mut state, KeyCode::End);
    assert_eq!(state.selected(), Some(1));
    press(&mut state, KeyCode::Down);
    assert_eq!(state.selected(), Some(1));
    press(&mut state, KeyCode::Home);
    assert_eq!(state.selected(), Some(0));
}

#[test]
fn enter_opens_detail_and_escape_returns_to_the_list_before_closing() {
    let mut state = panel();
    assert_eq!(
        press(&mut state, KeyCode::Enter),
        ReviewPanelAction::Handled
    );
    assert_eq!(state.view, ReviewPanelView::Detail);
    assert_eq!(press(&mut state, KeyCode::Esc), ReviewPanelAction::Handled);
    assert_eq!(state.view, ReviewPanelView::List);
    assert_eq!(press(&mut state, KeyCode::Esc), ReviewPanelAction::Close);
}

#[test]
fn p_requests_a_publish() {
    let mut state = panel();
    assert_eq!(
        press(&mut state, KeyCode::Char('p')),
        ReviewPanelAction::Publish
    );
}

#[test]
fn empty_review_reports_nothing_to_publish() {
    let state = ReviewPanelState::new("review-2".to_string(), ReviewOutput::default());
    assert_eq!(state.status, ReviewPanelStatus::Empty);
    assert!(state.kept_indexes().is_empty());
    assert_eq!(state.selected(), None);
}

#[test]
fn transcript_lists_every_finding_with_its_location() {
    let state = panel();
    let transcript = findings_transcript("uncommitted changes", &state.output);
    assert!(transcript.contains("Review of uncommitted changes:"));
    assert!(transcript.contains("- [P0] first — /repo/src/lib.rs:10-12"));
    assert!(transcript.contains("- [P2] second — /repo/src/lib.rs:40"));
}

#[test]
fn transcript_of_a_clean_review_says_so() {
    let transcript = findings_transcript("commit abc", &ReviewOutput::default());
    assert!(transcript.contains("No findings."));
}
