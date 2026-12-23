//! Composer metadata and the turn status line below it.

use std::time::Instant;

use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};
use roder_app_client::AppClient;

use super::{
    TimelineFocus, TuiApp, composer_text, format_working_elapsed, goals,
    mouse_layer::{MouseAction, MouseLayer, find_text},
    padded_spinner_frame, plural_s, queue_status,
    shortcuts::{self, ComposerShortcutContext},
    working_status_label, working_status_spans,
};

const MENU_BUTTON: &str = " \u{2699} Menu ";

/// Between the model and its effort in the composer.
pub(super) const MODEL_EFFORT_GAP: &str = " — ";

impl<C: AppClient> TuiApp<C> {
    pub(super) fn render_footer(&self, f: &mut Frame<'_>, area: Rect, mouse: &mut MouseLayer) {
        let mut status = area;
        let menu = Span::styled(MENU_BUTTON, self.theme.button());
        let width = menu.width() as u16;
        // Leave narrow panes to the status text.
        if area.width >= 40 {
            status.width -= width + 1;
            let button = Rect::new(area.right() - width, area.y, width, 1);
            f.render_widget(Paragraph::new(menu), button);
            mouse.button(button, MouseAction::OpenMenu);
        }
        f.render_widget(self.footer(), status);
        if self.active_turn_id.is_some() {
            mouse.label(
                f.buffer_mut(),
                status,
                "esc to interrupt",
                MouseAction::Interrupt,
            );
        }
    }

    /// The composer's info line doubles as shortcuts to what it names.
    pub(super) fn register_composer_hints(
        &self,
        f: &mut Frame<'_>,
        composer: Rect,
        model: &str,
        mouse: &mut MouseLayer,
    ) {
        if composer.height < 2 {
            return;
        }
        let info = Rect {
            y: composer.bottom() - 1,
            height: 1,
            ..composer
        };
        let buffer = f.buffer_mut();
        if let Some(label) = find_text(buffer, info, model) {
            // The label ends with the effort, which has a menu of its own.
            let effort = Span::raw(self.reasoning_effort.trim()).width() as u16;
            let mut name = label;
            if effort > 0 {
                name.width = label
                    .width
                    .saturating_sub(effort + Span::raw(MODEL_EFFORT_GAP).width() as u16);
                let effort = Rect {
                    x: label.right().saturating_sub(effort),
                    width: effort,
                    ..label
                };
                mouse.button(effort, MouseAction::OpenReasoning);
            }
            mouse.button(name, MouseAction::OpenModels);
        }
        mouse.label(buffer, info, "? shortcuts", MouseAction::ShowShortcuts);
        mouse.label(buffer, info, "ctrl+t toggle todos", MouseAction::TogglePlan);
        mouse.keys(buffer, info, &[("tab queue", KeyCode::Tab)]);
        let agents = self.agent_activity.count();
        if agents > 0 {
            let hint = format!("left: {agents} agent{}", plural_s(agents));
            mouse.label(buffer, info, &hint, MouseAction::OpenAgents);
        }
    }

    pub(super) fn composer_info_hints(&self) -> Vec<String> {
        let context = match self.timeline.focus() {
            TimelineFocus::Timeline => ComposerShortcutContext::Timeline,
            TimelineFocus::Composer if self.active_turn_id.is_some() => {
                ComposerShortcutContext::Running
            }
            TimelineFocus::Composer => ComposerShortcutContext::Idle,
        };
        let agents = self.agent_activity.count();
        (agents > 0)
            .then(|| format!("left: {agents} agent{}", plural_s(agents)))
            .into_iter()
            .chain(shortcuts::composer_hints(
                context,
                !self.plan_panel.is_empty(),
            ))
            .collect()
    }

    pub(super) fn footer(&self) -> Paragraph<'static> {
        let queued = self.queued_prompt_count();
        let active = self.active_turn_id.is_some();
        let mut spans = if active {
            self.working_spans()
        } else if queued > 0 {
            vec![Span::styled(
                format!(" {}", queue_status(queued)),
                self.theme.subtle(),
            )]
        } else {
            vec![Span::styled(" ready", self.theme.subtle())]
        };

        let mut context = String::new();
        if let Some(summary) = self.timeline.patch_summary() {
            context.push_str(&format!("  /patches {summary}"));
        }
        if active && queued > 0 {
            context.push_str("  ");
            context.push_str(&queue_status(queued));
        }
        if let Some(status) = self.backend_queue_label() {
            context.push_str("  ");
            context.push_str(&status);
        }
        if let Some(hint) = self
            .voice
            .footer_hint(composer_text(&self.composer).trim().is_empty())
        {
            context.push_str(&hint);
        }
        if let Some(roadmap) = &self.roadmap_mode {
            context.push_str(&format!("  roadmap:{}", roadmap.label()));
        }
        if let Some(goal) = &self.current_goal {
            context.push_str(&format!("  goal:{}", goals::goal_footer_label(goal)));
        }
        for status in self.backend_ui.statuses().take(2) {
            context.push_str("  ");
            context.push_str(status);
        }
        if !context.is_empty() {
            spans.push(Span::styled(context, self.theme.subtle()));
        }

        Paragraph::new(Line::from(spans))
    }

    fn working_spans(&self) -> Vec<Span<'static>> {
        let elapsed = self.active_turn_timer.elapsed(Instant::now());
        let status = self
            .working_status
            .terminal_label()
            .unwrap_or_else(|| working_status_label(self.compaction_active));
        let mut spans = vec![Span::styled(
            format!(
                " {} ",
                padded_spinner_frame(self.working_spinner, self.animation_frame)
            ),
            self.theme.running(),
        )];
        spans.extend(working_status_spans(
            status,
            self.animation_frame,
            self.theme,
        ));
        spans.push(Span::styled(
            format!(" ({} - esc to interrupt)", format_working_elapsed(elapsed)),
            self.theme.muted(),
        ));
        spans
    }
}
