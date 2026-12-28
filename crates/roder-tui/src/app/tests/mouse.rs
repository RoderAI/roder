//! Drives the mouse through painted frames, so targets and pixels are tested together.

use super::*;
use crate::app::mouse_layer::{MenuList, MouseAction};

pub(in crate::app) struct Screen(Terminal<TestBackend>);

impl Screen {
    pub(in crate::app) fn new(width: u16, height: u16) -> Self {
        Self(Terminal::new(TestBackend::new(width, height)).unwrap())
    }

    pub(in crate::app) fn draw<C: AppClient>(&mut self, app: &mut TuiApp<C>) -> String {
        self.0.draw(|frame| app.render(frame)).unwrap();
        let buffer = self.0.backend().buffer();
        (0..buffer.area.height)
            .map(|row| {
                buffer_row_cells(buffer, row)
                    .iter()
                    .map(|cell| cell.symbol.as_str())
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub(in crate::app) async fn send<C: AppClient>(
        &mut self,
        app: &mut TuiApp<C>,
        kind: MouseEventKind,
        (column, row): (u16, u16),
    ) -> bool {
        let exit = app
            .handle_input_event(Event::Mouse(MouseEvent {
                kind,
                column,
                row,
                modifiers: KeyModifiers::NONE,
            }))
            .await;
        self.draw(app);
        exit
    }

    async fn click_at<C: AppClient>(&mut self, app: &mut TuiApp<C>, at: (u16, u16)) -> bool {
        self.send(app, MouseEventKind::Down(MouseButton::Left), at)
            .await;
        self.send(app, MouseEventKind::Up(MouseButton::Left), at)
            .await
    }

    /// Click the target painted for `action`.
    pub(in crate::app) async fn click<C: AppClient>(
        &mut self,
        app: &mut TuiApp<C>,
        action: &MouseAction,
    ) -> bool {
        let at = app
            .mouse
            .position_of(action)
            .unwrap_or_else(|| panic!("no target for {action:?}"));
        self.click_at(app, (at.x, at.y)).await
    }
}

fn menu_app() -> (TuiApp<LocalAppClient>, Screen) {
    let mut app = test_app();
    app.provider_menu_items = main_provider_menu_items();
    app.select_provider_menu_index(Some(0));
    app.show_provider_popup = true;
    let mut screen = Screen::new(100, 30);
    screen.draw(&mut app);
    (app, screen)
}

#[tokio::test]
async fn the_menu_button_opens_a_menu_that_the_mouse_can_navigate_and_close() {
    let mut app = test_app();
    let mut screen = Screen::new(100, 30);
    assert!(screen.draw(&mut app).contains("Menu"));
    screen.click(&mut app, &MouseAction::OpenMenu).await;
    assert!(app.show_provider_popup);

    let settings = app
        .provider_menu_items
        .iter()
        .position(|item| matches!(item, ProviderMenuItem::Settings))
        .unwrap();
    let row = MouseAction::Row(MenuList::Provider, settings);
    screen.click(&mut app, &row).await;
    assert_eq!(app.provider_popup_screen, ProviderPopupScreen::Settings);

    screen
        .click(&mut app, &MouseAction::key(KeyCode::Esc))
        .await;
    assert_eq!(app.provider_popup_screen, ProviderPopupScreen::Main);
    screen.click_at(&mut app, (0, 0)).await;
    assert!(!app.show_provider_popup);
}

#[tokio::test]
async fn hovering_moves_a_menu_selection_and_the_wheel_stops_at_the_ends() {
    let (mut app, mut screen) = menu_app();
    let at = app
        .mouse
        .position_of(&MouseAction::Row(MenuList::Provider, 3))
        .unwrap();
    screen
        .send(&mut app, MouseEventKind::Moved, (at.x, at.y))
        .await;
    assert_eq!(app.provider_state.selected(), Some(3));

    for _ in 0..30 {
        screen
            .send(&mut app, MouseEventKind::ScrollDown, (at.x, at.y))
            .await;
    }
    assert_eq!(
        app.provider_state.selected(),
        Some(app.provider_menu_items.len() - 1)
    );
    for _ in 0..30 {
        screen
            .send(&mut app, MouseEventKind::ScrollUp, (0, 0))
            .await;
    }
    assert_eq!(app.provider_state.selected(), Some(0));
}

#[tokio::test]
async fn the_exit_dialog_answers_to_its_buttons() {
    let mut app = test_app();
    let mut screen = Screen::new(100, 30);
    let answer = |yes| MouseAction::Confirm {
        dialog: ConfirmDialog::Exit,
        yes,
    };
    app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
    screen.draw(&mut app);
    assert!(!screen.click(&mut app, &answer(false)).await);
    assert!(app.confirm_dialog.is_none());

    app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
    screen.draw(&mut app);
    assert!(screen.click(&mut app, &answer(true)).await);
}

#[tokio::test]
async fn a_tool_approval_ignores_clicks_outside_its_buttons() {
    let mut app = test_app();
    let mut screen = Screen::new(100, 30);
    app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::ToolApproval {
        turn_id: "turn".into(),
        approval_id: "approval".into(),
        tool_name: "shell".into(),
        reason: Some("  Approve  ".into()),
    }));
    screen.draw(&mut app);
    for at in [(0, 0), (99, 29), (50, 12)] {
        screen.click_at(&mut app, at).await;
        assert!(app.confirm_dialog.is_some(), "{at:?}");
    }
    let dialog = app.confirm_dialog.as_ref().unwrap().dialog.clone();
    let yes = MouseAction::Confirm { dialog, yes: true };
    let at = app.mouse.position_of(&yes).unwrap();
    let text = screen.draw(&mut app);
    let row = text.lines().nth(at.y.into()).unwrap();
    assert!(row.contains("Cancel"), "not the quoted reason: {row}");
}

#[tokio::test]
async fn the_footer_and_composer_hints_open_what_they_name() {
    let mut app = test_app();
    let mut screen = Screen::new(100, 30);
    screen.draw(&mut app);
    screen.click(&mut app, &MouseAction::ShowShortcuts).await;
    assert!(app.show_shortcuts_dialog);
    screen.click(&mut app, &MouseAction::CloseShortcuts).await;
    assert!(!app.show_shortcuts_dialog);

    screen.click(&mut app, &MouseAction::OpenModels).await;
    assert_eq!(app.provider_popup_screen, ProviderPopupScreen::Models);
    app.show_provider_popup = false;

    app.active_turn_id = Some("turn".into());
    screen.draw(&mut app);
    screen.click(&mut app, &MouseAction::Interrupt).await;
    assert!(matches!(
        app.confirm_dialog.as_ref().map(|state| &state.dialog),
        Some(ConfirmDialog::Interrupt)
    ));
}

#[tokio::test]
async fn slash_command_rows_follow_the_pointer_without_blocking_the_transcript() {
    let mut app = test_app();
    app.refresh_command_catalog().await;
    app.composer.insert_str("/");
    let mut screen = Screen::new(100, 40);
    screen.draw(&mut app);
    let index = 1;
    let at = app
        .mouse
        .position_of(&MouseAction::Row(MenuList::Slash, index))
        .unwrap();
    screen
        .send(&mut app, MouseEventKind::Moved, (at.x, at.y))
        .await;
    assert_eq!(app.slash_command_selection, index);
    assert!(!app.mouse.modal_open());
}

#[tokio::test]
async fn edited_files_open_from_their_rows() {
    let mut app = test_app();
    app.timeline.push_user("change files");
    app.timeline.record_tool_requested(
        "patch".into(),
        ToolTimelineEntry::new(
            "apply_patch",
            "*** Begin Patch\n*** Add File: a\n+a\n*** Add File: b\n+bravo\n*** End Patch",
        ),
    );
    app.timeline.record_tool_completed("patch", false, None);
    app.open_live_diff();
    let mut screen = Screen::new(100, 30);
    screen.draw(&mut app);
    screen
        .click(&mut app, &MouseAction::Row(MenuList::Patches, 1))
        .await;
    assert!(screen.draw(&mut app).contains("bravo"));
    screen
        .click(&mut app, &MouseAction::key(KeyCode::Char('q')))
        .await;
    assert!(!app.timeline.patches_open());
}

/// The centre of `text` in `row` of the screen.
fn position_in_row(screen: &str, row: usize, text: &str) -> (u16, u16) {
    let line = screen.lines().nth(row).unwrap();
    let at = line
        .find(text)
        .unwrap_or_else(|| panic!("no {text:?} in {line:?}"));
    let start = line[..at].chars().count();
    ((start + text.chars().count() / 2) as u16, row as u16)
}

fn app_with_reasoning_model() -> TuiApp<LocalAppClient> {
    let mut app = test_app();
    app.provider = "codex".into();
    app.model = "gpt-6.2-sol".into();
    app.reasoning_effort = "high".into();
    let mut option = test_provider_option("codex", "Codex", "gpt-6.2-sol");
    option.reasoning_options = ["low", "high"]
        .map(|effort| ReasoningEffortDescriptor {
            effort: effort.into(),
            description: effort.into(),
        })
        .into();
    app.model_options = vec![option];
    app
}

#[tokio::test]
async fn the_model_and_its_effort_open_their_own_menus_from_both_rows() {
    let mut screen = Screen::new(120, 30);
    let text = screen.draw(&mut app_with_reasoning_model());
    let composer = text
        .lines()
        .position(|line| line.contains(" — High"))
        .unwrap();
    for (row, label, expected) in [
        (0, "codex/gpt-6.2-sol", ProviderPopupScreen::Models),
        (0, "reasoning high", ProviderPopupScreen::Reasoning),
        (composer, "GPT-6.2", ProviderPopupScreen::Models),
        (composer, "High", ProviderPopupScreen::Reasoning),
    ] {
        let mut app = app_with_reasoning_model();
        let text = screen.draw(&mut app);
        screen
            .click_at(&mut app, position_in_row(&text, row, label))
            .await;
        assert!(app.show_provider_popup, "{label}");
        assert_eq!(app.provider_popup_screen, expected, "{label}");
        // Looking at a menu changes nothing.
        assert_eq!(app.model, "gpt-6.2-sol", "{label}");
        assert_eq!(app.reasoning_effort, "high", "{label}");
        if expected == ProviderPopupScreen::Reasoning {
            assert_eq!(app.provider_state.selected(), Some(1), "current effort");
        }
    }
}

#[tokio::test]
async fn reasoning_without_a_choice_explains_itself_and_auto_opens_the_models() {
    let mut app = app_with_reasoning_model();
    app.model_options[0].reasoning_options.clear();
    let mut screen = Screen::new(120, 30);
    screen.draw(&mut app);
    screen.click(&mut app, &MouseAction::OpenReasoning).await;
    assert!(!app.show_provider_popup);
    assert!(rendered_timeline_text(&mut app).contains("no reasoning effort to choose"));

    let mut app = app_with_reasoning_model();
    app.native_models.set_route(Some(&ModelSelectionMode::Auto {
        option_id: "auto".into(),
        label: "Auto".into(),
        router_id: "local".into(),
        baseline: roder_api::inference::ModelSelection::roder("codex", "gpt-6.2-sol"),
        profile: None,
        reasoning: None,
    }));
    screen.draw(&mut app);
    screen.click(&mut app, &MouseAction::OpenReasoning).await;
    assert_eq!(app.provider_popup_screen, ProviderPopupScreen::Models);
}
