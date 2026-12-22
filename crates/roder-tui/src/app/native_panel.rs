use super::*;

pub struct NativePanel {
    pub confirmation: bool,
    pub question_progress: Option<(usize, usize)>,
    pub request_id: Option<String>,
    pub title: String,
    pub field: Option<(String, String)>,
    pub description: String,
    pub options: Vec<NativeOption>,
    pub selected: usize,
}

pub struct NativeOption {
    pub label: String,
    pub description: String,
    pub enabled: bool,
    key: Option<KeyCode>,
}

impl NativePanel {
    pub(super) fn for_request(mut self, id: String) -> Self {
        self.request_id = Some(id);
        self
    }
    pub(super) fn keys(mut self, actions: &[(&str, KeyCode)]) -> Self {
        self.options
            .extend(actions.iter().map(|(label, key)| NativeOption {
                label: (*label).into(),
                description: String::new(),
                enabled: true,
                key: Some(*key),
            }));
        self
    }
    pub(super) fn new(
        title: impl Into<String>,
        description: impl Into<String>,
        labels: impl IntoIterator<Item = String>,
        selected: usize,
    ) -> Self {
        Self {
            confirmation: false,
            question_progress: None,
            request_id: None,
            field: None,
            title: title.into(),
            description: description.into(),
            options: labels
                .into_iter()
                .map(|label| NativeOption {
                    label,
                    description: String::new(),
                    enabled: true,
                    key: None,
                })
                .collect(),
            selected,
        }
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn native_panel(&self) -> Option<NativePanel> {
        if let Some(menu) = &self.claude_menu {
            return Some(menu.native());
        }
        if let Some(tool) = &self.tool_detail_modal {
            return Some(tool.native());
        }
        if let Some(dialog) = &self.user_input_dialog {
            let q = dialog.questions.get(dialog.current)?;
            let mut panel = NativePanel::new(
                q.header.clone(),
                q.question.clone(),
                q.options.iter().map(|o| o.label.clone()),
                dialog.selected,
            )
            .for_request(format!("{}:{}", dialog.request_id, q.id));
            panel.question_progress = Some((dialog.current + 1, dialog.questions.len()));
            for (option, source) in panel.options.iter_mut().zip(&q.options) {
                option.description.clone_from(&source.description);
            }
            if q.text_input.is_none() {
                if let Some(editor) = &dialog.editor {
                    panel.field = Some(("Type your answer…".into(), editor.lines().join("\n")));
                    panel = panel.keys(&[("Submit answer", KeyCode::Enter)]);
                } else {
                    panel.options.push(NativeOption {
                        label: "Write my own answer…".into(),
                        description: String::new(),
                        enabled: true,
                        key: None,
                    });
                }
            }
            if let (Some(editor), Some(input)) = (&dialog.editor, &q.text_input) {
                panel.field = Some((
                    if input.placeholder.is_empty() {
                        "Answer".into()
                    } else {
                        input.placeholder.clone()
                    },
                    editor.lines().join("\n"),
                ));
                panel = panel.keys(&[(
                    "Submit answer",
                    if input.multiline {
                        KeyCode::F(2)
                    } else {
                        KeyCode::Enter
                    },
                )]);
            }
            return Some(panel);
        }
        if let Some(state) = &self.confirm_dialog {
            let (heading, detail, action) = match &state.dialog {
                ConfirmDialog::Exit => (
                    "Close this thread?".into(),
                    "The workspace daemon keeps running. You can reopen the conversation from the thread sidebar."
                        .into(),
                    "Close thread".into(),
                ),
                other => {
                    let copy = dialog::dialog_copy(other);
                    (copy.heading, copy.detail, copy.confirm_label)
                }
            };
            let mut panel = NativePanel::new(
                heading,
                detail,
                [
                    action,
                    if matches!(state.dialog, ConfirmDialog::ToolApproval { .. }) {
                        "Deny"
                    } else {
                        "Cancel"
                    }
                    .into(),
                ],
                usize::from(state.native_choice() == ConfirmChoice::No),
            );
            panel.confirmation = true;
            if let ConfirmDialog::ToolApproval { approval_id, .. } = &state.dialog {
                if state.selected.is_none() {
                    panel.selected = usize::MAX;
                }
                panel = panel.for_request(approval_id.clone());
            }
            return Some(panel);
        }
        if let Some(panel) = self.native_copy_panel() {
            return Some(panel);
        }
        if let Some(panel) = self.agent_activity.native(self.theme) {
            return Some(panel);
        }
        if self.show_shortcuts_dialog {
            return Some(NativePanel::new(
                "Keyboard shortcuts",
                shortcuts::native_help_text(),
                [],
                0,
            ));
        }
        if let Some(panel) = &self.plugin_browser {
            return Some(panel.native());
        }
        if let Some(panel) = &self.chrome_panel {
            return Some(panel.native());
        }
        if let Some(panel) = &self.review_panel {
            return Some(panel.native());
        }
        if let Some(panel) = self.workflows.native() {
            return Some(panel);
        }
        if self.show_provider_popup {
            let mut description = self.provider_menu_filter.clone();
            if self.provider_popup_screen == ProviderPopupScreen::ApiKey {
                description = "•".repeat(description.chars().count());
            } else if self.provider_popup_screen == ProviderPopupScreen::ContextWindow {
                description.clone_from(&self.context_settings.input);
            }
            return Some(NativePanel {
                confirmation: false,
                question_progress: None,
                request_id: None,
                title: self.provider_popup_title().trim().to_string(),
                field: Some((
                    (match self.provider_popup_screen {
                        ProviderPopupScreen::ApiKey => "API key",
                        ProviderPopupScreen::ContextWindow => "Context window",
                        _ => "Filter settings",
                    })
                    .into(),
                    description,
                )),
                description: String::new(),
                options: self
                    .filtered_provider_menu_items()
                    .iter()
                    .map(|item| NativeOption {
                        label: item.label(),
                        description: String::new(),
                        enabled: item.is_selectable(),
                        key: None,
                    })
                    .collect(),
                selected: self.provider_state.selected().unwrap_or(0),
            });
        }
        if !self.show_palette
            && let Some(roadmap) = &self.roadmap_mode
        {
            return Some(roadmap.native_panel(&self.events));
        }
        None
    }

    pub(super) async fn run_native_panel_action(
        &mut self,
        host: &mut NativeSurface,
        title: String,
        request_id: Option<String>,
        index: usize,
        label: String,
    ) -> bool {
        let Some(panel) = self.native_panel() else {
            return false;
        };
        if panel.request_id != request_id
            || panel.title != title
            || !panel
                .options
                .get(index)
                .is_some_and(|o| o.enabled && o.label == label)
        {
            return false;
        }
        if let Some(key) = panel.options[index].key {
            return self
                .handle_input_event(Event::Key(KeyEvent::new(key, KeyModifiers::NONE)))
                .await;
        }
        if let Some(dialog) = &mut self.user_input_dialog {
            if dialog.current_question().text_input.is_none() {
                if index == dialog.current_question().options.len() {
                    dialog.editor = Some(TextArea::default());
                    dialog.selected = index;
                    return false;
                }
                dialog.editor = None;
            }
            dialog.selected = index;
        } else if let Some(dialog) = &mut self.confirm_dialog {
            dialog.selected = Some(if index == 0 {
                ConfirmChoice::Yes
            } else {
                ConfirmChoice::No
            });
        } else if self.agent_activity.is_open() {
            self.agent_activity.select_native(index);
            return false;
        } else if let Some(browser) = &mut self.plugin_browser {
            browser.select_native(index);
            return false;
        } else if let Some(review) = &mut self.review_panel {
            review.select_native(index);
            return false;
        } else if self.workflows.overlay_visible() {
            if !self.workflows.select_native(index) {
                return false;
            }
        } else if self.show_provider_popup {
            self.provider_state.select(Some(index));
            if self.provider_popup_screen == ProviderPopupScreen::ApiKey {
                // Enter would save a pasted key instead of running the row.
                self.select_current_provider_menu_item().await;
                return false;
            }
        } else if let Some(roadmap) = &mut self.roadmap_mode {
            if let Err(err) = roadmap.select_native(index) {
                self.record_error(err.to_string());
            }
            return false;
        }
        self.handle_input_event_on(
            Event::Key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
            Some(host),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn flash_approval_ignores_typing_and_requires_explicit_focus() {
        let mut app = super::super::tests::test_app();
        app.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::ToolApproval {
            turn_id: "t".into(),
            approval_id: "a".into(),
            tool_name: "edit".into(),
            reason: None,
        }));
        for code in [KeyCode::Char('y'), KeyCode::Char('n'), KeyCode::Enter] {
            app.handle_confirm_key(KeyEvent::new(code, KeyModifiers::NONE), true)
                .await;
            assert!(app.confirm_dialog.is_some());
        }
        app.handle_confirm_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), true)
            .await;
        app.handle_confirm_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SUPER), true)
            .await;
        let p = app.native_panel().unwrap();
        assert_eq!(p.options[p.selected].label, "Approve");
        assert_eq!(p.options[1].label, "Deny");
        assert!(matches!(
            confirm_action_for_key(KeyCode::Char('y'), ConfirmChoice::No),
            ConfirmKeyAction::Confirm
        ));
    }

    #[tokio::test]
    async fn flash_custom_answer_preserves_choices_and_advances() {
        let mut app = super::super::tests::test_app();
        let mut host = NativeSurface::new().0;
        let questions = super::super::tests::sample_user_input_questions();
        app.user_input_dialog =
            UserInputDialogState::from_event("req".into(), "turn".into(), &questions);
        let p = app.native_panel().unwrap();
        let last = p.options.len() - 1;
        assert_eq!(p.options[last].label, "Write my own answer…");
        app.run_native_panel_action(
            &mut host,
            p.title,
            p.request_id,
            last,
            p.options[last].label.clone(),
        )
        .await;
        let dialog = app.user_input_dialog.as_mut().unwrap();
        assert!(!dialog.commit_current());
        assert_eq!(dialog.current, 0);
        dialog.editor.as_mut().unwrap().insert_str("custom");
        assert!(!dialog.commit_current());
        assert_eq!(dialog.answers[&dialog.questions[0].id], "custom");
        dialog.previous();
        assert_eq!(app.native_panel().unwrap().field.unwrap().1, "custom");
    }

    #[tokio::test]
    async fn flash_previous_revises_answers_and_preserves_later_drafts() {
        let mut app = super::super::tests::test_app();
        let mut host = NativeSurface::new().0;
        let mut questions = super::super::tests::sample_user_input_questions();
        questions[1] = serde_json::json!({"id":"body","textInput":{"placeholder":"","prefill":"","multiline":true}});
        app.user_input_dialog =
            UserInputDialogState::from_event("req".into(), "t".into(), &questions);
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        for code in [KeyCode::Down, KeyCode::Enter, KeyCode::Char('x')] {
            app.handle_input_event_on(key(code), Some(&mut host)).await;
        }
        assert_eq!(app.native_panel().unwrap().question_progress, Some((2, 2)));
        app.handle_input_event_on(key(KeyCode::Esc), Some(&mut host))
            .await;
        let q = app.user_input_dialog.as_ref().unwrap();
        assert_eq!(q.selected, 1);
        assert!(q.answers.is_empty());
        app.handle_input_event_on(key(KeyCode::Up), Some(&mut host))
            .await;
        app.handle_input_event_on(key(KeyCode::Enter), Some(&mut host))
            .await;
        let q = app.user_input_dialog.as_ref().unwrap();
        assert_eq!(q.answers["release"], "fix-first");
        assert_eq!(composer_text(q.editor.as_ref().unwrap()), "x");
        app.handle_native_command(
            NativeInput::NavigateQuestion {
                request_id: "req:release".into(),
                skip_remaining: true,
            },
            &mut host,
        )
        .await;
        assert!(app.user_input_dialog.is_some());
    }

    #[tokio::test]
    async fn flash_exit_requires_an_explicit_close_choice() {
        let mut app = super::super::tests::test_app();
        let (mut host, _port) = NativeSurface::new();
        let key = |code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
        for dismiss in [KeyCode::Esc, KeyCode::Enter] {
            app.handle_input_event_on(key(KeyCode::Esc), Some(&mut host))
                .await;
            let panel = app.native_panel().unwrap();
            assert!(panel.confirmation);
            assert_eq!(panel.title, "Close this thread?");
            assert!(panel.description.contains("daemon"));
            assert_eq!(panel.options[panel.selected].label, "Cancel");
            assert!(
                !app.handle_input_event_on(key(dismiss), Some(&mut host))
                    .await
            );
            assert!(app.confirm_dialog.is_none());
        }
        app.handle_input_event_on(key(KeyCode::Esc), Some(&mut host))
            .await;
        app.handle_input_event_on(key(KeyCode::Tab), Some(&mut host))
            .await;
        let panel = app.native_panel().unwrap();
        assert_eq!(panel.options[panel.selected].label, "Close thread");
        assert!(
            app.handle_input_event_on(key(KeyCode::Enter), Some(&mut host))
                .await
        );
    }
}
