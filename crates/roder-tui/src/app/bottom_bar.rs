//! Composer metadata and the turn status line below it.

use std::time::Instant;

use ratatui::{
    text::{Line, Span},
    widgets::Paragraph,
};
use roder_app_server::AppClient;

use super::{
    TimelineFocus, TuiApp, composer_text, format_working_elapsed, goals, padded_spinner_frame,
    plural_s, queue_status,
    shortcuts::{self, ComposerShortcutContext},
    truncate, working_status_label, working_status_spans,
};

impl<C: AppClient> TuiApp<C> {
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
        if active && queued > 0 {
            context.push_str("  ");
            context.push_str(&queue_status(queued));
        }
        if let Some(status) = self.backend_queue_label() {
            context.push_str("  ");
            context.push_str(&status);
        }
        if let Some(pending) = &self.pending_plan_exit {
            let summary = pending
                .plan_summary
                .as_deref()
                .or_else(|| pending.next_steps.first().map(String::as_str))
                .unwrap_or("plan exit");
            context.push_str(&format!(
                "  exit plan? y approve / n reject: {}",
                truncate(summary, 36)
            ));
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
            .working_status_override
            .as_deref()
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
