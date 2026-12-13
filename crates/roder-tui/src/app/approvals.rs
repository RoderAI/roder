use super::*;

pub(in crate::app) use dialog::ConfirmDialog;

/// One selectable answer for an interactive `request_user_input` question.
#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct UserInputOption {
    pub(in crate::app) label: String,
    pub(in crate::app) description: String,
}

/// One question surfaced by the `request_user_input` tool.
#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct UserInputQuestion {
    pub(in crate::app) id: String,
    pub(in crate::app) header: String,
    pub(in crate::app) question: String,
    pub(in crate::app) options: Vec<UserInputOption>,
    pub(in crate::app) text_input: Option<roder_api::backend::BackendTextInput>,
}

/// Modal state for answering one or more `request_user_input` questions. The
/// runtime blocks the tool call until the client resolves it, so the TUI must
/// present the options and send `thread/resolve_user_input` with the chosen
/// answers (keyed by question id).
#[derive(Debug, Clone)]
pub(in crate::app) struct UserInputDialogState {
    pub(in crate::app) request_id: String,
    pub(in crate::app) turn_id: String,
    pub(in crate::app) questions: Vec<UserInputQuestion>,
    /// Index of the question currently being answered.
    pub(in crate::app) current: usize,
    /// Highlighted option within the current question.
    pub(in crate::app) selected: usize,
    /// Accumulated answers: question id -> chosen option label.
    pub(in crate::app) answers: serde_json::Map<String, serde_json::Value>,
    pub(in crate::app) editor: Option<TextArea<'static>>,
    // Keep edits to a later question while the user revises an earlier one.
    drafts: HashMap<usize, (usize, Option<TextArea<'static>>)>,
}

impl UserInputDialogState {
    /// Parses the raw `questions` payload from a `UserInputRequested` event.
    /// Returns `None` when no answerable question is present.
    pub(in crate::app) fn from_event(
        request_id: String,
        turn_id: String,
        questions: &Value,
    ) -> Option<Self> {
        let parsed: Vec<UserInputQuestion> = questions
            .as_array()
            .map(|items| items.iter().filter_map(parse_user_input_question).collect())
            .unwrap_or_default();
        if parsed.is_empty() {
            return None;
        }
        let editor = dialog::user_input_editor(&parsed[0]);
        Some(Self {
            request_id,
            turn_id,
            questions: parsed,
            current: 0,
            selected: 0,
            answers: serde_json::Map::new(),
            editor,
            drafts: HashMap::new(),
        })
    }

    pub(in crate::app) fn current_question(&self) -> &UserInputQuestion {
        &self.questions[self.current]
    }

    pub(in crate::app) fn select_previous(&mut self) {
        let len = self.current_question().options.len();
        if len == 0 {
            return;
        }
        self.selected = (self.selected + len - 1) % len;
    }

    pub(in crate::app) fn select_next(&mut self) {
        let len = self.current_question().options.len();
        if len == 0 {
            return;
        }
        self.selected = (self.selected + 1) % len;
    }

    pub(super) fn previous(&mut self) {
        if let Some(index) = self.current.checked_sub(1) {
            self.visit(index);
            self.answers.remove(&self.questions[index].id);
        }
    }

    fn visit(&mut self, index: usize) {
        self.drafts
            .insert(self.current, (self.selected, self.editor.take()));
        self.current = index;
        (self.selected, self.editor) = self
            .drafts
            .remove(&index)
            .unwrap_or_else(|| (0, dialog::user_input_editor(self.current_question())));
    }

    /// Records the highlighted option as the answer to the current question and
    /// advances. Returns `true` when every question has been answered, leaving
    /// `answers` ready to send.
    pub(in crate::app) fn commit_current(&mut self) -> bool {
        let question = &self.questions[self.current];
        if let Some(editor) = &self.editor {
            self.answers
                .insert(question.id.clone(), Value::String(composer_text(editor)));
        } else if let Some(option) = question.options.get(self.selected) {
            self.answers
                .insert(question.id.clone(), Value::String(option.label.clone()));
        }
        if self.current + 1 < self.questions.len() {
            self.visit(self.current + 1);
            false
        } else {
            true
        }
    }
}

pub(in crate::app) fn parse_user_input_question(value: &Value) -> Option<UserInputQuestion> {
    let options: Vec<UserInputOption> = value
        .get("options")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|option| {
                    let label = option.get("label").and_then(Value::as_str)?.to_string();
                    let description = option
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    Some(UserInputOption { label, description })
                })
                .collect()
        })
        .unwrap_or_default();
    let text_input = value
        .get("textInput")
        .and_then(|input| serde_json::from_value(input.clone()).ok());
    if options.is_empty() && text_input.is_none() {
        return None;
    }
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("answer")
        .to_string();
    Some(UserInputQuestion {
        id,
        header: value
            .get("header")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        question: value
            .get("question")
            .and_then(Value::as_str)
            .unwrap_or("Select an option")
            .to_string(),
        options,
        text_input,
    })
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum UserInputKeyAction {
    SelectPrevious,
    SelectNext,
    SelectIndex(usize),
    Confirm,
    Cancel,
    Ignore,
}

pub(in crate::app) fn user_input_action_for_key(key: KeyEvent) -> UserInputKeyAction {
    match key.code {
        KeyCode::Up => UserInputKeyAction::SelectPrevious,
        KeyCode::Down => UserInputKeyAction::SelectNext,
        KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            UserInputKeyAction::SelectPrevious
        }
        KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            UserInputKeyAction::SelectNext
        }
        KeyCode::Char(c @ '1'..='9') => {
            UserInputKeyAction::SelectIndex((c as usize) - ('1' as usize))
        }
        KeyCode::Enter => UserInputKeyAction::Confirm,
        KeyCode::Esc => UserInputKeyAction::Cancel,
        _ => UserInputKeyAction::Ignore,
    }
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub(in crate::app) struct ConfirmDialogState {
    pub(in crate::app) dialog: ConfirmDialog,
    pub(in crate::app) selected: Option<ConfirmChoice>,
}

impl ConfirmDialogState {
    pub(super) fn native_choice(&self) -> ConfirmChoice {
        self.selected.unwrap_or(ConfirmChoice::No)
    }

    pub(super) fn terminal_choice(&self) -> ConfirmChoice {
        self.selected.unwrap_or(ConfirmChoice::Yes)
    }

    pub(in crate::app) fn new(dialog: ConfirmDialog) -> Self {
        Self {
            dialog,
            selected: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(in crate::app) enum ConfirmKeyAction {
    Confirm,
    Cancel,
    Select(ConfirmChoice),
    Ignore,
}

pub(in crate::app) fn confirm_action_for_key(
    key: KeyCode,
    selected: ConfirmChoice,
) -> ConfirmKeyAction {
    match key {
        KeyCode::Left => ConfirmKeyAction::Select(ConfirmChoice::Yes),
        KeyCode::Right => ConfirmKeyAction::Select(ConfirmChoice::No),
        KeyCode::Enter if selected == ConfirmChoice::Yes => ConfirmKeyAction::Confirm,
        KeyCode::Enter => ConfirmKeyAction::Cancel,
        KeyCode::Char('y') | KeyCode::Char('Y') => ConfirmKeyAction::Confirm,
        KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => ConfirmKeyAction::Cancel,
        _ => ConfirmKeyAction::Ignore,
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    /// The window presents requests from delegated turns too. Only a request
    /// for the active turn should pause its work timer.
    pub(super) fn pending_prompt_wait(&self, turn: Option<&str>) -> Option<WaitKind> {
        let matches_turn = |id: &str| turn.is_none_or(|active| active == id);
        if self
            .user_input_dialog
            .as_ref()
            .is_some_and(|q| matches_turn(&q.turn_id))
        {
            Some(WaitKind::Question)
        } else if self
            .pending_plan_exit
            .as_ref()
            .is_some_and(|plan| matches_turn(&plan.turn_id))
            || matches!(
                self.confirm_dialog.as_ref().map(|state| &state.dialog),
                Some(ConfirmDialog::ToolApproval { turn_id, .. }) if matches_turn(turn_id)
            )
        {
            Some(WaitKind::Permission)
        } else {
            None
        }
    }

    pub(in crate::app) async fn handle_confirm_key(
        &mut self,
        key: crossterm::event::KeyEvent,
        native: bool,
    ) -> bool {
        let Some(mut state) = self.confirm_dialog.clone() else {
            return false;
        };
        let selected = if native {
            state.native_choice()
        } else {
            state.terminal_choice()
        };
        // A prompt can appear while the user is typing in the composer.
        // Printable keys and modified Return must never answer it in Flash.
        let action = if native
            && (matches!(key.code, KeyCode::Char(_))
                || (key.code == KeyCode::Enter
                    && (!key.modifiers.is_empty()
                        || (matches!(state.dialog, ConfirmDialog::ToolApproval { .. })
                            && state.selected.is_none()))))
        {
            ConfirmKeyAction::Ignore
        } else if native && matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            ConfirmKeyAction::Select(match selected {
                ConfirmChoice::Yes => ConfirmChoice::No,
                ConfirmChoice::No => ConfirmChoice::Yes,
            })
        } else {
            confirm_action_for_key(key.code, selected)
        };
        match action {
            ConfirmKeyAction::Select(choice) => {
                state.selected = Some(choice);
                self.confirm_dialog = Some(state);
            }
            ConfirmKeyAction::Confirm => {
                if !matches!(state.dialog, ConfirmDialog::ToolApproval { .. }) {
                    self.confirm_dialog = None;
                }
                match state.dialog {
                    ConfirmDialog::ReplaceGoal { objective } => {
                        self.replace_goal_objective(&objective).await
                    }
                    ConfirmDialog::Interrupt => self.interrupt_active_turn().await,
                    ConfirmDialog::Exit => return true,
                    ConfirmDialog::ToolApproval { approval_id, .. } => {
                        self.resolve_tool_approval(approval_id, true).await
                    }
                    ConfirmDialog::SwarmPolicySwitch { target_mode, .. } => {
                        self.set_policy_mode(target_mode, "agent-swarm entry").await;
                    }
                }
            }
            ConfirmKeyAction::Cancel => {
                if !matches!(state.dialog, ConfirmDialog::ToolApproval { .. }) {
                    self.confirm_dialog = None;
                }
                match state.dialog {
                    ConfirmDialog::ToolApproval { approval_id, .. } => {
                        self.resolve_tool_approval(approval_id, false).await;
                    }
                    ConfirmDialog::SwarmPolicySwitch { from_mode, .. } => {
                        self.timeline.push_system(format!(
                            "Keeping {} policy mode. Swarm children will each wait for tool \
                             approval; use shift+tab to switch modes if that blocks the fan-out.",
                            policy_mode_label(from_mode)
                        ));
                    }
                    ConfirmDialog::ReplaceGoal { .. }
                    | ConfirmDialog::Interrupt
                    | ConfirmDialog::Exit => {}
                }
            }
            ConfirmKeyAction::Ignore => {}
        }
        false
    }

    pub(in crate::app) fn confirm_dialog_allows_policy_switch(&self) -> bool {
        self.confirm_dialog
            .as_ref()
            .is_some_and(confirm_dialog_allows_policy_switch)
    }

    pub(in crate::app) fn clear_tool_approval_dialog(&mut self, approval_id: &str) {
        let should_clear = self
            .confirm_dialog
            .as_ref()
            .is_some_and(|state| tool_approval_dialog_matches(state, approval_id));
        if should_clear {
            self.confirm_dialog = None;
        }
    }

    pub(in crate::app) async fn handle_user_input_key(&mut self, key: crossterm::event::KeyEvent) {
        let Some(mut state) = self.user_input_dialog.take() else {
            return;
        };
        let action = if state.editor.is_some() {
            dialog::text_user_input_action(&mut state, key)
        } else {
            user_input_action_for_key(key)
        };
        match action {
            UserInputKeyAction::SelectPrevious => {
                state.select_previous();
                self.user_input_dialog = Some(state);
            }
            UserInputKeyAction::SelectNext => {
                state.select_next();
                self.user_input_dialog = Some(state);
            }
            UserInputKeyAction::SelectIndex(index) => {
                if index < state.current_question().options.len() {
                    state.selected = index;
                }
                self.user_input_dialog = Some(state);
            }
            UserInputKeyAction::Confirm | UserInputKeyAction::Cancel => {
                if action == UserInputKeyAction::Confirm && !state.commit_current() {
                    self.user_input_dialog = Some(state);
                    return;
                }
                // Keep the editor and earlier answers available for retry.
                // A subsequent skip must omit the unconfirmed final answer.
                let answers = Value::Object(state.answers.clone());
                state.answers.remove(&state.questions[state.current].id);
                let request_id = state.request_id.clone();
                self.user_input_dialog = Some(state);
                self.resolve_user_input(request_id, answers).await;
            }
            UserInputKeyAction::Ignore => self.user_input_dialog = Some(state),
        }
    }

    /// A terminal event can arrive without a separate request resolution,
    /// for example when another client interrupts a turn during approval.
    pub(in crate::app) fn clear_prompts_for_turn(&mut self, turn_id: &str) {
        if matches!(
            self.confirm_dialog.as_ref().map(|state| &state.dialog),
            Some(ConfirmDialog::ToolApproval { turn_id: pending, .. }) if pending == turn_id
        ) {
            self.confirm_dialog = None;
        }
        if self
            .pending_plan_exit
            .as_ref()
            .is_some_and(|plan| plan.turn_id == turn_id)
        {
            self.pending_plan_exit = None;
        }
        if self
            .user_input_dialog
            .as_ref()
            .is_some_and(|dialog| dialog.turn_id == turn_id)
        {
            self.user_input_dialog = None;
        }
    }

    pub(in crate::app) async fn resolve_user_input(&mut self, request_id: String, answers: Value) {
        let params = ThreadResolveUserInputParams {
            request_id: request_id.clone(),
            answers,
        };
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/resolve_user_input")),
                method: "thread/resolve_user_input".to_string(),
                params: Some(serde_json::to_value(params).unwrap()),
            })
            .await;
        match decode_response::<ThreadResolveUserInputResult>(res) {
            Ok(result) if result.resolved => {}
            Ok(_) => {
                self.record_error(format!("user input not pending: {}", short_id(&request_id)))
            }
            Err(err) => {
                self.record_error(format!("thread/resolve_user_input failed: {err}"));
                return;
            }
        }
        if self
            .user_input_dialog
            .as_ref()
            .is_some_and(|d| d.request_id == request_id)
        {
            self.user_input_dialog = None;
        }
        self.sync_active_turn_wait(Instant::now());
    }

    pub(in crate::app) async fn resolve_tool_approval(
        &mut self,
        approval_id: String,
        approved: bool,
    ) {
        let params = ThreadResolveApprovalParams {
            approval_id: approval_id.clone(),
            approved,
        };
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/resolve_approval")),
                method: "thread/resolve_approval".to_string(),
                params: Some(serde_json::to_value(params).unwrap()),
            })
            .await;
        match decode_response::<ThreadResolveApprovalResult>(res) {
            Ok(result) if result.resolved => {}
            Ok(_) => self.record_error(format!("approval not pending: {}", short_id(&approval_id))),
            Err(err) => {
                self.record_error(format!("thread/resolve_approval failed: {err}"));
                return;
            }
        }
        self.clear_tool_approval_dialog(&approval_id);
        self.sync_active_turn_wait(Instant::now());
    }

    pub(in crate::app) fn render_confirm_dialog(
        &self,
        f: &mut Frame<'_>,
        area: Rect,
        dialog: &ConfirmDialogState,
    ) {
        dialog::render_confirm_dialog(f, area, dialog, self.theme);
    }
}
