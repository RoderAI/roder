#[cfg(test)]
mod tests;

use super::mouse_layer::{Dismiss, MenuList, MouseLayer};
use super::*;
use std::collections::BTreeMap;

struct AgentActivity {
    label: String,
    status: &'static str,
    timeline: TimelineState,
}

fn member_status(status: roder_api::teams::TeamMemberStatus) -> &'static str {
    use roder_api::teams::TeamMemberStatus;
    match status {
        TeamMemberStatus::Idle => "idle",
        TeamMemberStatus::Running => "running",
        TeamMemberStatus::Blocked => "blocked",
        TeamMemberStatus::Completed => "completed",
        TeamMemberStatus::Failed => "failed",
        TeamMemberStatus::Interrupted => "interrupted",
        TeamMemberStatus::Closed => "closed",
    }
}

pub(super) fn record_timeline_event(timeline: &mut TimelineState, event: &RoderEvent) {
    use roder_api::inference::InferenceEvent;
    match event {
        RoderEvent::TurnStarted(_) => {
            timeline.flush_streaming_animation();
            timeline.push_system("Turn started");
        }
        RoderEvent::InferenceEventReceived(ev) => match &ev.event {
            InferenceEvent::MessageDelta(delta) => {
                timeline.push_assistant_delta_streaming(&delta.text, delta.phase.clone());
            }
            InferenceEvent::OutputItemCompleted(item) if item["type"] == "message" => {
                timeline.end_assistant_message();
            }
            InferenceEvent::ReasoningDelta(delta) => {
                timeline.push_reasoning_delta_streaming(&delta.text);
            }
            InferenceEvent::HostedToolCallStarted(call) => {
                timeline.record_tool_requested(call.id.clone(), fallback_entry(call.name.clone()));
            }
            InferenceEvent::HostedToolCallCompleted(call) => {
                timeline.record_tool_requested(
                    call.id.clone(),
                    ToolTimelineEntry::new(call.name.clone(), call.arguments.clone()),
                );
                timeline.record_tool_completed(&call.id, false, None);
            }
            InferenceEvent::HostedToolCallUpdated(call) => {
                timeline.record_tool_requested(
                    call.id.clone(),
                    ToolTimelineEntry::new(call.name.clone(), call.arguments.clone()),
                );
                if let Some(result) = &call.result {
                    timeline.record_tool_completed(
                        &call.id,
                        result.is_error,
                        Some(result.output.clone()),
                    );
                }
            }
            _ => {}
        },
        RoderEvent::ToolCallRequested(ev) => {
            timeline.record_tool_requested(
                ev.tool_id.clone(),
                tool_entry_from_display_payload(
                    Some(ev.tool_name.clone()),
                    ev.display_payload.clone(),
                ),
            );
        }
        RoderEvent::ToolCallCompleted(ev) => {
            timeline.record_tool_completed(&ev.tool_id, ev.is_error, ev.output.clone());
        }
        RoderEvent::ToolOutputDelta(ev) => {
            timeline.record_tool_output_delta(&ev.tool_id, &ev.delta);
        }
        RoderEvent::ApprovalRequested(ev) => {
            timeline.record_tool_requested(
                ev.tool_id.clone(),
                fallback_entry(format!("{} needs approval", ev.tool_name)),
            );
        }
        RoderEvent::ApprovalResolved(ev) if !ev.approved => {
            timeline.record_tool_completed(&ev.tool_id, true, None);
        }
        RoderEvent::TurnCompleted(_)
        | RoderEvent::TurnInterrupted(_)
        | RoderEvent::SubagentCompleted(_)
        | RoderEvent::TeamMemberCompleted(_) => {
            timeline.flush_streaming_animation();
        }
        RoderEvent::TurnFailed(ev) => {
            timeline.flush_streaming_animation();
            timeline.push_error(ev.error.clone());
        }
        RoderEvent::SubagentFailed(ev) => {
            timeline.flush_streaming_animation();
            timeline.push_error(ev.error.clone());
        }
        _ => {}
    }
}

/// Draws a timeline outside the main transcript. Animation advances here, so
/// only a visible stream costs anything.
pub(super) fn paint_timeline(
    f: &mut Frame<'_>,
    area: Rect,
    theme: Theme,
    animation_frame: u64,
    timeline: &mut TimelineState,
) {
    timeline.tick_streaming_animation(Instant::now(), area.width);
    let rendered = timeline.render_with_frame(theme, area, animation_frame);
    f.render_widget(
        Paragraph::new(rendered.text)
            .style(theme.text())
            .scroll((rendered.text_scroll, 0))
            .wrap(Wrap { trim: false }),
        area,
    );
    timeline.paint_stream_effects(f.buffer_mut(), area, theme);
}

/// Background streams never share the foreground transcript or turn counters.
#[derive(Default)]
pub(super) struct AgentActivityState {
    agents: BTreeMap<String, AgentActivity>,
    order: Vec<String>,
    open: bool,
    selected: usize,
    offset: usize,
    inspecting: Option<String>,
    stream_notice: Option<&'static str>,
}

impl AgentActivityState {
    pub(super) fn stream_closed(&mut self) -> bool {
        let notice = "Agent updates disconnected. Reopen the thread to reconnect.";
        self.stream_notice.replace(notice) != Some(notice) && self.open
    }

    pub(super) fn stream_lagged(&mut self) -> bool {
        self.stream_notice = Some("Some updates were missed. Agent activity may be incomplete.");
        self.open
    }

    pub(super) fn native(&self, theme: super::Theme) -> Option<NativePanel> {
        if !self.open {
            return None;
        }
        if let Some(agent) = self.inspecting.as_ref().and_then(|id| self.agents.get(id)) {
            let transcript = agent
                .timeline
                .native_messages(theme)
                .iter()
                .map(|m| {
                    format!(
                        "{}  {}\n{}",
                        m.role,
                        m.text,
                        m.detail.as_deref().unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            let description = if transcript.trim().is_empty() {
                match agent.status {
                    "running" => "Waiting for the agent’s first update…",
                    "blocked" => "Waiting for input or approval.",
                    "failed" => "The agent failed before producing output.",
                    _ => "This agent has no recorded output.",
                }
                .to_owned()
            } else {
                transcript
            };
            return Some(NativePanel::new(
                format!("{} · {}", agent.label, agent.status),
                description,
                [],
                usize::MAX,
            ));
        }
        Some(NativePanel::new(
            "Agent activity",
            self.stream_notice.unwrap_or(if self.order.is_empty() {
                "No agents running. Background agents appear here when they start work on this thread."
            } else {
                ""
            }),
            self.order
                .iter()
                .filter_map(|id| self.agents.get(id))
                .map(|a| format!("{} · {}", a.label, a.status)),
            self.selected,
        ))
    }
    pub(super) fn select_native(&mut self, index: usize) {
        self.selected = index;
        self.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    }

    pub fn record(
        &mut self,
        event: &RoderEvent,
        scroll: ScrollSettings,
        settings: TimelineSettings,
    ) {
        let Some(thread_id) = event.thread_id() else {
            return;
        };
        if !self.agents.contains_key(thread_id) {
            self.order.push(thread_id.clone());
        }
        let agent = self
            .agents
            .entry(thread_id.clone())
            .or_insert_with(|| AgentActivity {
                label: short_id(thread_id).to_string(),
                status: "idle",
                timeline: TimelineState::new(scroll, settings),
            });
        record_timeline_event(&mut agent.timeline, event);
        match event {
            RoderEvent::TeamMemberStarted(ev) => {
                agent.label = ev
                    .member
                    .agent_path
                    .clone()
                    .unwrap_or_else(|| ev.member.name.clone());
                agent.status = member_status(ev.member.status);
            }
            RoderEvent::TeamMemberStatusChanged(ev) => {
                agent.status = member_status(ev.status);
            }
            RoderEvent::TeamMemberCompleted(ev) => {
                agent.status = member_status(ev.status);
            }
            RoderEvent::SubagentStarted(ev) => {
                agent.label = format!("{}: {}", ev.agent_type, ev.description);
                agent.status = "running";
            }
            RoderEvent::TurnStarted(_) => {
                agent.status = "running";
            }
            RoderEvent::InferenceEventReceived(_) | RoderEvent::ApprovalResolved(_) => {
                agent.status = "running";
            }
            RoderEvent::ApprovalRequested(_) | RoderEvent::UserInputRequested(_) => {
                agent.status = "blocked";
            }
            RoderEvent::UserInputResolved(_) => {
                agent.status = "running";
            }
            RoderEvent::TurnCompleted(_) | RoderEvent::SubagentCompleted(_) => {
                agent.status = "completed";
            }
            RoderEvent::TurnInterrupted(_) => {
                agent.status = "interrupted";
            }
            RoderEvent::TurnFailed(_) | RoderEvent::SubagentFailed(_) => {
                agent.status = "failed";
            }
            _ => {}
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn count(&self) -> usize {
        self.agents.len()
    }

    pub fn has_visible_animation(&self) -> bool {
        self.open
            && self
                .inspecting
                .as_ref()
                .and_then(|id| self.agents.get(id))
                .is_some_and(|agent| agent.timeline.has_streaming_animation())
    }

    pub fn open(&mut self) {
        self.open = true;
        self.inspecting = None;
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc | KeyCode::Left) {
            if self.inspecting.take().is_none() {
                self.open = false;
            }
            return;
        }
        if let Some(id) = &self.inspecting {
            if let Some(agent) = self.agents.get_mut(id) {
                agent.timeline.handle_key(key);
            }
            return;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.selected = self.selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected = (self.selected + 1).min(self.agents.len().saturating_sub(1));
            }
            KeyCode::Enter | KeyCode::Right => {
                self.inspecting = self.order.get(self.selected).cloned();
                if let Some(agent) = self
                    .inspecting
                    .as_ref()
                    .and_then(|id| self.agents.get_mut(id))
                {
                    agent.timeline.focus_latest();
                }
            }
            _ => {}
        }
    }

    pub(super) fn position(&self) -> (usize, usize) {
        (self.selected, self.order.len())
    }

    pub(super) fn select(&mut self, index: usize) {
        self.selected = index;
    }

    pub(super) fn scrolling_timeline(&mut self) -> Option<&mut TimelineState> {
        let agent = self.agents.get_mut(self.inspecting.as_ref()?)?;
        Some(&mut agent.timeline)
    }

    pub(super) fn scroll(&mut self, mouse: MouseEvent) {
        if let Some(timeline) = self.scrolling_timeline() {
            timeline.handle_mouse(mouse);
        }
    }

    pub(super) fn render(
        &mut self,
        f: &mut Frame<'_>,
        area: Rect,
        theme: Theme,
        animation_frame: u64,
        mouse: &mut MouseLayer,
    ) {
        f.render_widget(Clear, area);
        mouse.modal(
            f,
            area,
            theme,
            format!("agents {:?}", self.inspecting),
            Dismiss::Never,
        );
        let chunks = Layout::vertical([
            Constraint::Length(2),
            Constraint::Min(1),
            Constraint::Length(1),
        ])
        .split(area);
        let title = self
            .inspecting
            .as_ref()
            .and_then(|id| self.agents.get(id))
            .map(|agent| format!(" Agent: {} [{}]", agent.label, agent.status))
            .unwrap_or_else(|| format!(" Agents ({})", self.agents.len()));
        f.render_widget(Paragraph::new(title).style(theme.accent()), chunks[0]);
        if let Some(id) = &self.inspecting {
            if let Some(agent) = self.agents.get_mut(id) {
                paint_timeline(f, chunks[1], theme, animation_frame, &mut agent.timeline);
            }
        } else if self.agents.is_empty() {
            f.render_widget(
                Paragraph::new(" No background agents yet.").style(theme.muted()),
                chunks[1],
            );
        } else {
            // Discovery order keeps the selection stable as new agents arrive.
            let items: Vec<ListItem<'_>> = self
                .order
                .iter()
                .map(|id| {
                    let agent = &self.agents[id];
                    let label = agent.label.split_whitespace().collect::<Vec<_>>().join(" ");
                    ListItem::new(format!(" {}  [{}]  {}", label, agent.status, short_id(id)))
                })
                .collect();
            let mut state = ListState::default()
                .with_offset(self.offset)
                .with_selected(Some(self.selected));
            f.render_stateful_widget(
                List::new(items)
                    .style(theme.text())
                    .highlight_style(theme.selected())
                    .highlight_symbol("> "),
                chunks[1],
                &mut state,
            );
            self.offset = state.offset();
            mouse.list(
                chunks[1],
                MenuList::Agents,
                self.offset,
                self.order.len(),
                |_| 1,
            );
        }
        f.render_widget(
            Paragraph::new(" up/down select  enter/right inspect  left/esc back  (read-only)")
                .style(theme.muted()),
            chunks[2],
        );
        mouse.keys(
            f.buffer_mut(),
            chunks[2],
            &[
                ("enter/right inspect", KeyCode::Enter),
                ("left/esc back", KeyCode::Esc),
            ],
        );
    }
}

impl<C: AppClient> TuiApp<C> {
    /// Return true for events consumed by a background stream. Approval and
    /// input requests still reach the canonical dialogs, regardless of owner.
    pub(super) fn owns_native_event(&self, event: &RoderEvent) -> bool {
        let belongs = |id: &str| {
            id == self.thread_id
                || id == self.focused_thread_id()
                || self.agent_activity.agents.contains_key(id)
                || self.side_chat.owns(id)
                || self.team_ui.member_id_for_thread(id).is_some()
        };
        match event {
            RoderEvent::SubagentStarted(ev) => belongs(&ev.parent_thread_id),
            _ => event.thread_id().is_none_or(|id| belongs(id)),
        }
    }
    pub(super) fn route_background_agent_event(&mut self, event: &RoderEvent) -> bool {
        let Some(thread_id) = event.thread_id() else {
            return false;
        };
        if thread_id == &self.thread_id {
            return false;
        }
        let needs_dialog = matches!(
            event,
            RoderEvent::ApprovalRequested(_)
                | RoderEvent::ApprovalResolved(_)
                | RoderEvent::UserInputRequested(_)
                | RoderEvent::UserInputResolved(_)
        );
        if self.side_chat.record(event) {
            return !needs_dialog;
        }
        match event {
            RoderEvent::InferenceEventReceived(_) => {
                self.team_ui.record_thread_activity(thread_id);
            }
            RoderEvent::TeamMemberStatusChanged(ev) => {
                self.team_ui.set_member_status(&ev.member_id, ev.status);
            }
            RoderEvent::TeamMemberCompleted(ev) => {
                self.team_ui.set_member_status(&ev.member_id, ev.status);
            }
            _ => {}
        }
        if let Some(timeline) = self.team_timeline_for_thread_mut(thread_id) {
            record_timeline_event(timeline, event);
        }
        self.agent_activity
            .record(event, self.scroll_settings, self.timeline_settings);
        !needs_dialog
    }
}
