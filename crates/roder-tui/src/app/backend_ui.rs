use std::collections::BTreeMap;
use std::io::Write;

use crossterm::{execute, terminal::SetTitle};
use ratatui::{text::Line, widgets::Paragraph};
use roder_api::backend::{
    BackendQueueCounts, BackendQueueUpdate, BackendUiAction, BackendUiLevel, BackendUiUpdate,
    BackendWidgetPlacement,
};
use roder_api::events::BackendModelUpdated;
use roder_app_server::AppClient;

use super::{AgentBackendChoice, Theme, TuiApp, composer_textarea};

const MAX_KEYS: usize = 16;
const MAX_WIDGET_LINES: usize = 4;

#[derive(Default)]
pub(super) struct BackendUiState {
    statuses: BTreeMap<String, String>,
    widgets: BTreeMap<String, (BackendWidgetPlacement, Vec<String>)>,
    title: Option<String>,
    emitted_title: Option<String>,
    pending_queue: Option<(String, BackendQueueCounts)>,
}

impl BackendUiState {
    pub(super) fn native_widgets(&self) -> Vec<String> {
        self.widgets
            .values()
            .flat_map(|(_, lines)| lines.iter().cloned())
            .chain(self.statuses.values().cloned())
            .collect()
    }
    pub(super) fn reset(&mut self) {
        self.statuses.clear();
        self.widgets.clear();
        self.title = None;
        self.pending_queue = None;
    }

    pub(super) fn statuses(&self) -> impl Iterator<Item = &str> {
        self.statuses.values().map(String::as_str)
    }

    pub(super) fn widget(
        &self,
        placement: BackendWidgetPlacement,
        theme: Theme,
        max_lines: usize,
    ) -> (Paragraph<'static>, u16) {
        let lines: Vec<_> = self
            .widgets
            .values()
            .filter(|(position, _)| *position == placement)
            .flat_map(|(_, lines)| lines)
            .take(max_lines.min(MAX_WIDGET_LINES))
            .map(|line| Line::styled(line.clone(), theme.subtle()))
            .collect();
        let height = lines.len() as u16;
        (Paragraph::new(lines), height)
    }

    pub(super) fn flush_title(&mut self, writer: &mut impl Write) -> std::io::Result<()> {
        if self.title != self.emitted_title {
            execute!(writer, SetTitle(self.title.as_deref().unwrap_or("Roder")))?;
            self.emitted_title.clone_from(&self.title);
        }
        Ok(())
    }
}

fn plain_text(text: &str, limit: usize) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect()
}

fn update_key<T>(map: &mut BTreeMap<String, T>, key: String, value: Option<T>) {
    let key = plain_text(&key, 128);
    if key.is_empty() {
        return;
    }
    match value {
        Some(value) if map.len() < MAX_KEYS || map.contains_key(&key) => {
            map.insert(key, value);
        }
        None => {
            map.remove(&key);
        }
        _ => {}
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(super) fn apply_backend_model(&mut self, update: BackendModelUpdated) {
        if self.agent_backend != AgentBackendChoice::Pi
            || update.model_provider != "pi"
            || update.thread_id != self.focused_thread_id()
        {
            return;
        }
        self.model = update.model;
        self.reasoning_effort = update.reasoning;
        self.model_context_window =
            super::context_window_from_options(&self.model_options, &self.provider, &self.model);
    }

    pub(super) fn apply_backend_queue(&mut self, update: BackendQueueUpdate) {
        if self.agent_backend == AgentBackendChoice::Pi
            && update.thread_id == self.thread_id
            && self.active_turn_id.as_deref() == Some(&update.turn_id)
        {
            self.backend_ui.pending_queue = Some((update.turn_id, update.pending));
        }
    }

    pub(super) fn backend_queue_label(&self) -> Option<String> {
        let (turn_id, pending) = self.backend_ui.pending_queue.as_ref()?;
        if self.active_turn_id.as_deref() != Some(turn_id)
            || *pending == BackendQueueCounts::default()
        {
            return None;
        }
        Some(format!(
            "Pi queue: {} steering, {} follow-up",
            pending.steering, pending.follow_up
        ))
    }

    pub(super) fn apply_backend_ui(&mut self, update: BackendUiUpdate) {
        if self.agent_backend != AgentBackendChoice::Pi || update.thread_id != self.thread_id {
            return;
        }
        match update.action {
            BackendUiAction::Notice { level, message } => {
                let message = plain_text(&message, 2048);
                match level {
                    BackendUiLevel::Info => self.timeline.push_system(format!("Pi: {message}")),
                    BackendUiLevel::Warning => {
                        self.timeline.push_system(format!("Pi warning: {message}"))
                    }
                    BackendUiLevel::Error => self.timeline.push_error(format!("Pi: {message}")),
                }
            }
            BackendUiAction::Status { key, text } => {
                update_key(
                    &mut self.backend_ui.statuses,
                    key,
                    text.map(|text| plain_text(&text, 80)),
                );
            }
            BackendUiAction::Widget {
                key,
                lines,
                placement,
            } => {
                let value = lines.map(|lines| {
                    (
                        placement,
                        lines
                            .iter()
                            .take(MAX_WIDGET_LINES)
                            .map(|line| plain_text(line, 240))
                            .collect(),
                    )
                });
                update_key(&mut self.backend_ui.widgets, key, value);
            }
            BackendUiAction::Title { title } => {
                let title = plain_text(&title, 160);
                self.backend_ui.title = (!title.is_empty()).then_some(title);
            }
            BackendUiAction::ComposerText { text } => {
                if self.composer.is_empty() && self.image_attachments.is_empty() {
                    let text: String = text
                        .chars()
                        .filter(|c| !c.is_control() || matches!(*c, '\n' | '\t'))
                        .collect();
                    self.composer = composer_textarea(self.theme);
                    self.composer.insert_str(text);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::composer_text;
    use super::*;

    #[test]
    fn backend_model_updates_only_apply_to_the_selected_pi_thread() {
        let mut app = super::super::tests::test_app().with_agent_backend(AgentBackendChoice::Pi);
        let initial = app.model.clone();
        let mut update = BackendModelUpdated {
            thread_id: "other".into(),
            turn_id: None,
            model_provider: "pi".into(),
            model: "custom/reasoning".into(),
            reasoning: "max".into(),
        };
        app.apply_backend_model(update.clone());
        assert_eq!(app.model, initial);
        update.thread_id.clone_from(&app.thread_id);
        app.apply_backend_model(update);
        assert_eq!(app.model, "custom/reasoning");
        assert_eq!(app.reasoning_effort, "max");
    }

    #[test]
    fn queue_counts_apply_only_to_the_current_turn_and_disappear_when_idle() {
        let mut app = super::super::tests::test_app().with_agent_backend(AgentBackendChoice::Pi);
        app.active_turn_id = Some("current".into());
        let update = |thread_id, turn_id: &str, steering, follow_up| BackendQueueUpdate {
            thread_id,
            turn_id: turn_id.into(),
            pending: BackendQueueCounts {
                steering,
                follow_up,
            },
        };
        let thread = app.thread_id.clone();
        app.apply_backend_queue(update("other-thread".into(), "current", 1, 1));
        app.apply_backend_queue(update(thread.clone(), "stale", 1, 1));
        assert_eq!(app.backend_queue_label(), None);
        app.apply_backend_queue(update(thread.clone(), "current", 1, 2));
        assert_eq!(
            app.backend_queue_label().as_deref(),
            Some("Pi queue: 1 steering, 2 follow-up")
        );
        app.apply_backend_queue(update(thread.clone(), "current", 0, 0));
        assert_eq!(app.backend_queue_label(), None);
        app.apply_backend_queue(update(thread, "current", 1, 0));
        app.active_turn_id = None;
        assert_eq!(app.backend_queue_label(), None);
    }

    #[test]
    fn composer_update_never_overwrites_a_draft_or_targets_another_thread() {
        let mut app = super::super::tests::test_app().with_agent_backend(AgentBackendChoice::Pi);
        let update = |thread_id| BackendUiUpdate {
            thread_id,
            turn_id: None,
            action: BackendUiAction::ComposerText {
                text: "a\nb".into(),
            },
        };
        let id = app.thread_id.clone();
        app.apply_backend_ui(update("not-current".into()));
        assert_eq!(composer_text(&app.composer), "");
        app.composer.insert_str("draft");
        app.apply_backend_ui(update(id.clone()));
        assert_eq!(composer_text(&app.composer), "draft");
        app.composer = composer_textarea(app.theme);
        app.apply_backend_ui(update(id));
        assert_eq!(composer_text(&app.composer), "a\nb");
    }

    #[test]
    fn title_strips_controls_and_restores_default_after_thread_switch() {
        let mut ui = BackendUiState {
            title: Some(plain_text("Test\x1b\x07 title", 160)),
            ..Default::default()
        };
        let mut output = Vec::new();
        ui.flush_title(&mut output).unwrap();
        assert_eq!(String::from_utf8_lossy(&output), "\x1b]0;Test title\x07");
        ui.reset();
        output.clear();
        ui.flush_title(&mut output).unwrap();
        assert_eq!(String::from_utf8_lossy(&output), "\x1b]0;Roder\x07");
    }
}
