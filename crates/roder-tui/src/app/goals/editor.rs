use super::*;
use crate::app::mouse_layer::{Dismiss, MouseAction, MouseLayer};
use crate::app::{
    Event, KeyCode, KeyModifiers, TextArea, centered_rect, composer_text, should_handle_key_event,
};
use ratatui::{
    Frame,
    layout::Rect,
    widgets::{Block, Borders, Clear},
};

pub(in crate::app) struct GoalEditor {
    thread: String,
    original: Option<ThreadGoal>,
    input: TextArea<'static>,
    error: Option<String>,
}

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) fn open_goal_editor(&mut self) {
        let mut input = composer_textarea(self.theme);
        input.remove_block();
        input.set_placeholder_text("What should this thread accomplish?");
        if let Some(goal) = &self.current_goal {
            input.insert_str(&goal.objective);
        }
        self.goal_editor = Some(GoalEditor {
            thread: self.thread_id.clone(),
            original: self.current_goal.clone(),
            input,
            error: None,
        });
    }

    pub(in crate::app) async fn handle_goal_editor(&mut self, event: Event) {
        let Some(mut editor) = self.goal_editor.take() else {
            return;
        };
        if editor.thread != self.thread_id {
            return;
        }
        match event {
            Event::Paste(text) => {
                editor
                    .input
                    .insert_str(text.replace("\r\n", "\n").replace('\r', "\n"));
                editor.error = None;
            }
            Event::Key(key) if should_handle_key_event(key) => match (key.code, key.modifiers) {
                (KeyCode::Esc, _) | (KeyCode::Char('c'), KeyModifiers::CONTROL) => return,
                (KeyCode::Enter, KeyModifiers::NONE) => {
                    let objective = composer_text(&editor.input);
                    match self
                        .save_edited_goal(editor.original.as_ref(), objective.trim())
                        .await
                    {
                        Ok(()) => return,
                        Err(err) => editor.error = Some(err.to_string()),
                    }
                }
                (KeyCode::Char('j'), KeyModifiers::CONTROL) | (KeyCode::Enter, _) => {
                    editor.input.insert_newline();
                }
                _ => {
                    editor.error = None;
                    editor.input.input(key);
                }
            },
            _ => {}
        }
        self.goal_editor = Some(editor);
    }

    async fn save_edited_goal(
        &mut self,
        original: Option<&ThreadGoal>,
        objective: &str,
    ) -> anyhow::Result<()> {
        roder_api::goals::validate_thread_goal_objective(objective)?;
        self.current_goal = thread_goal_get(&self.client, &self.thread_id).await?.goal;
        let unchanged = match (original, self.current_goal.as_ref()) {
            (None, None) => true,
            (Some(a), Some(b)) => {
                a.created_at == b.created_at && a.status == b.status && a.objective == b.objective
            }
            _ => false,
        };
        anyhow::ensure!(unchanged, "Goal changed. Esc to close, then reopen.");
        let status = original.map_or(ThreadGoalStatus::Active, |goal| {
            edited_goal_status(goal.status)
        });
        self.current_goal = thread_goal_set(
            &self.client,
            ThreadGoalSetParams {
                thread_id: self.thread_id.clone(),
                objective: Some(objective.to_owned()),
                status: Some(status),
                token_budget: None,
            },
        )
        .await?
        .goal;
        self.timeline
            .push_system(goal_summary(self.current_goal.as_ref()));
        Ok(())
    }

    pub(in crate::app) fn render_goal_editor(
        &self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        let Some(editor) = &self.goal_editor else {
            return;
        };
        let area = centered_rect(area, area.width.min(76), area.height.min(9));
        let block = Block::default()
            .borders(if self.theme.borders_visible {
                Borders::ALL
            } else {
                Borders::TOP | Borders::BOTTOM
            })
            .border_type(self.theme.border_type)
            .style(self.theme.dialog_surface())
            .border_style(self.theme.dialog())
            .title(" Thread goal ")
            .title_bottom(
                editor
                    .error
                    .as_deref()
                    .unwrap_or(" Enter save · Ctrl+J newline · Esc cancel "),
            );
        let inner = block.inner(area);
        f.render_widget(Clear, area);
        f.render_widget(block, area);
        if !inner.is_empty() {
            f.render_widget(&editor.input, inner);
        }
        mouse.modal(
            f,
            area,
            self.theme,
            "goal",
            Dismiss::Button(MouseAction::key(KeyCode::Esc)),
        );
        if editor.error.is_none() && area.height > 0 {
            let hints = Rect::new(area.x, area.bottom() - 1, area.width, 1);
            mouse.keys(
                f.buffer_mut(),
                hints,
                &[("Enter save", KeyCode::Enter), ("Esc cancel", KeyCode::Esc)],
            );
            mouse.label(
                f.buffer_mut(),
                hints,
                "Ctrl+J newline",
                MouseAction::ctrl('j'),
            );
        }
    }
}
