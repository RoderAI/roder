mod history;
#[cfg(test)]
mod pagination_tests;
#[cfg(test)]
mod tests;

use roder_api::lifecycle::{TurnLifecycleSnapshot, TurnLifecycleState};
use roder_protocol::{
    Thread, ThreadHistoryReadParams, ThreadHistoryReadResult, ThreadItemStatus, ThreadListParams,
    ThreadListResult, ThreadReadParams, ThreadReadResult, ThreadResumeParams, ThreadResumeResult,
};

use super::*;

pub(super) async fn threads_list<C>(client: &C) -> anyhow::Result<Vec<Thread>>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/list")),
            method: "thread/list".to_string(),
            params: Some(
                serde_json::to_value(ThreadListParams {
                    limit: Some(100),
                    cursor: None,
                })
                .unwrap(),
            ),
        })
        .await;
    let mut threads = decode_response::<ThreadListResult>(res)?.data;
    threads.retain(|thread| {
        !thread.preview.trim().is_empty() || !thread.name.as_deref().unwrap_or("").trim().is_empty()
    });
    threads.sort_by_key(|thread| std::cmp::Reverse(thread.updated_at));
    Ok(threads)
}

pub(super) async fn commands_list<C>(
    client: &C,
    thread_id: &str,
) -> anyhow::Result<Vec<CommandDescriptor>>
where
    C: AppClient,
{
    let res = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("commands/list")),
            method: "commands/list".to_string(),
            params: Some(serde_json::json!({"threadId": thread_id})),
        })
        .await;
    Ok(decode_response::<CommandsListResult>(res)?.commands)
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn load_thread(&mut self, thread_id: String) {
        match read_thread(&self.client, &thread_id).await {
            Ok(read) => match read.thread {
                Some(thread) => {
                    self.apply_resumed_thread(thread, read.lifecycle, read.before);
                    self.refresh_thread_state().await;
                }
                None => self.record_error(format!("thread not found: {}", short_id(&thread_id))),
            },
            Err(err) => self.record_error(format!("thread resume failed: {err}")),
        }
    }

    pub(super) fn apply_thread(&mut self, thread: Thread) {
        self.apply_thread_with_lifecycle(thread, TurnLifecycleSnapshot::default());
    }

    pub(super) fn apply_thread_with_lifecycle(
        &mut self,
        thread: Thread,
        lifecycle: TurnLifecycleSnapshot,
    ) {
        self.apply_resumed_thread(thread, lifecycle, None);
    }

    pub(super) fn apply_resumed_thread(
        &mut self,
        thread: Thread,
        lifecycle: TurnLifecycleSnapshot,
        before: Option<String>,
    ) {
        let thread_id = thread.id.clone();
        let active_turn_id = thread.status.active_turn_id.clone();
        if self.thread_id != thread_id {
            self.voice.cancel();
            self.confirm_dialog = None;
            self.user_input_dialog = None;
            self.desktop_queue = Default::default();
            self.agent_activity = super::agent_activity::AgentActivityState::default();
            self.backend_ui.reset();
            self.welcome = super::welcome::Welcome::default();
        }
        self.thread_id = thread_id.clone();
        self.active_turn_id = active_turn_id;
        self.active_turn_timer = TurnTimer::default();
        if self.active_turn_id.is_some() {
            self.active_turn_timer.start(Instant::now());
            self.progress.set(super::TerminalProgress::Working);
        } else {
            self.progress.set(super::TerminalProgress::Idle);
        }
        self.current_turn_input_tokens = 0;
        self.current_turn_output_tokens = 0;
        self.current_turn_reasoning_tokens = None;
        self.current_turn_total_tokens = 0;
        self.context_counter_hovered = false;
        self.tool_names.clear();
        self.exec_session_tools.clear();
        self.stdin_tool_sessions.clear();
        self.hidden_stdin_tools.clear();
        self.prompt_admission.reset_rendered_thread(&thread_id);
        self.last_user_prompt = None;
        self.image_attachments.clear();
        self.timeline = TimelineState::default();
        if self.ssh_workspace.is_some() {
            self.ssh_workspace = Some(thread.cwd.clone());
            self.workspace_id = thread.workspace_id.clone();
            self.root_id = thread.root_id.clone();
            self.timeline
                .set_image_origin(super::media::ImageOrigin::Ssh);
        } else {
            self.timeline
                .set_image_origin(super::media::ImageOrigin::from_thread(&thread));
        }
        self.resume_history = ResumeHistoryState::default();

        if !thread.model_provider.trim().is_empty() {
            self.provider = thread.model_provider.clone();
        }
        if !thread.model.trim().is_empty() {
            self.model = thread.model.clone();
        }
        if self.provider == "pi" {
            self.model_context_window = super::context_window_from_options(
                &self.model_options,
                &self.provider,
                &self.model,
            );
        }
        self.native_models.set_route(thread.selection_mode.as_ref());
        if let Some(
            ModelSelectionMode::Manual {
                reasoning: Some(level),
                ..
            }
            | ModelSelectionMode::Auto {
                reasoning: Some(level),
                ..
            },
        ) = &thread.selection_mode
        {
            self.reasoning_effort.clone_from(level);
        }
        if self.provider == roder_api::catalog::PROVIDER_CLAUDE_CODE {
            self.thread_tokens = thread.usage.as_ref().map_or(0, |usage| usage.total_tokens);
            self.context_window_tokens = thread
                .turns
                .as_deref()
                .unwrap_or_default()
                .iter()
                .rev()
                .find_map(|turn| {
                    turn.usage
                        .as_ref()
                        .map(|usage| u64::from(usage.context_window_tokens()))
                })
                .unwrap_or_default();
        }
        self.thread_title = thread
            .name
            .clone()
            .filter(|title| !title.trim().is_empty())
            .or_else(|| (!thread.preview.trim().is_empty()).then(|| thread.preview.clone()));
        self.thread_message_count = message_count_from_thread(&thread);

        let mut seen = HashSet::new();
        let items = take_unseen_items(thread.turns.as_deref().unwrap_or_default(), &mut seen);
        let item_count = items.len();
        let (older_items, visible_items) = split_resume_items(items, self.provider != "pi");
        self.resume_history = ResumeHistoryState {
            older_items,
            loaded_items: visible_items.len(),
            total_items: item_count,
            before,
            seen,
            pending: None,
        };
        self.replay_resume_items(&visible_items);

        if self.thread_title.is_none() {
            self.thread_title = title_from_thread(&thread);
        }

        self.timeline.push_resume_notice(format!(
            "resumed thread {} with {item_count} {}saved item{}.",
            short_id(&thread_id),
            if self.resume_history.before.is_some() {
                "recent "
            } else {
                ""
            },
            plural_s(item_count),
        ));
        if self.resume_history.has_older_items() {
            self.timeline
                .push_resume_notice("scroll up to load older saved items.");
        }
        if let Some(warning) = lifecycle_recovery_warning(&thread_id, &lifecycle) {
            self.timeline.push_system(warning);
        }
        self.timeline.follow_latest();
        self.push_event(format!("resumed thread {}", short_id(&thread_id)));
    }

    pub(super) fn load_older_resume_history_if_needed(&mut self) {
        if self.timeline.scroll_offset() == 0 {
            self.load_older_resume_history();
        }
    }

    pub(super) fn load_older_resume_history(&mut self) {
        if self.focused_thread_id() != self.thread_id {
            return;
        }

        if !self.resume_history.older_items.is_empty() {
            let batch_start = self
                .resume_history
                .older_items
                .len()
                .saturating_sub(RESUME_OLDER_BATCH_ITEMS);
            let batch = self.resume_history.older_items.split_off(batch_start);
            self.prepend_resume_batch(&batch);
            return;
        }

        if self.resume_history.pending.is_none()
            && let Some(before) = self.resume_history.before.clone()
        {
            let client = self.client.clone();
            let thread_id = self.thread_id.clone();
            self.resume_history.pending = Some(tokio::spawn(async move {
                let response = tokio::time::timeout(
                    Duration::from_secs(15),
                    request_history_page(&client, &thread_id, Some(before)),
                )
                .await
                .map_err(|_| anyhow::anyhow!("history request timed out"))?;
                decode_response(response)
            }));
        }
    }

    pub(super) async fn poll_older_resume_history(&mut self) -> bool {
        if !self
            .resume_history
            .pending
            .as_ref()
            .is_some_and(|pending| pending.is_finished())
        {
            return false;
        }
        let pending = self
            .resume_history
            .pending
            .take()
            .expect("finished history request");
        let result = pending
            .await
            .map_err(anyhow::Error::new)
            .and_then(|result| result);
        if self.focused_thread_id() == self.thread_id {
            let result = result.and_then(|page| self.apply_older_resume_page(page));
            if let Err(error) = result {
                self.record_error(format!("could not load older saved items: {error}"));
            }
        }
        true
    }

    fn apply_older_resume_page(&mut self, page: ThreadHistoryReadResult) -> anyhow::Result<()> {
        let thread = page
            .thread
            .filter(|thread| thread.id == self.thread_id)
            .ok_or_else(|| anyhow::anyhow!("thread history is unavailable"))?;
        let before = page_cursor(page.has_more, page.before)?;
        anyhow::ensure!(
            before.is_none() || before != self.resume_history.before,
            "history cursor did not advance"
        );
        self.resume_history.before = before;
        let batch = take_unseen_items(
            thread.turns.as_deref().unwrap_or_default(),
            &mut self.resume_history.seen,
        );
        self.resume_history.total_items += batch.len();
        self.prepend_resume_batch(&batch);
        Ok(())
    }

    fn prepend_resume_batch(&mut self, batch: &[Item]) {
        if batch.is_empty() {
            return;
        }
        // GPUI maintains its own variable-height list. Only measure terminal cells
        // when a terminal viewport has actually laid out this timeline.
        let before_height =
            (self.timeline.last_viewport_height() > 0).then(|| self.timeline_rendered_height());
        let before_scroll = self.timeline.scroll_offset();
        self.replay_older_resume_items(batch);
        self.resume_history.loaded_items += batch.len();
        if let Some(before_height) = before_height {
            let after_height = self.timeline_rendered_height();
            self.timeline.preserve_scroll_after_prepend(
                before_scroll,
                after_height.saturating_sub(before_height),
            );
        }
    }

    fn replay_resume_items(&mut self, items: &[Item]) {
        for item in items {
            self.push_item(item);
        }
    }

    fn replay_older_resume_items(&mut self, items: &[Item]) {
        for item in items.iter().rev() {
            self.prepend_item(item);
        }
    }

    fn timeline_rendered_height(&mut self) -> usize {
        let width = self.last_frame_width.max(1);
        let height = self.timeline.last_viewport_height().max(1);
        let _ = self
            .timeline
            .render_with_frame(self.theme, Rect::new(0, 0, width, height), 0);
        self.timeline.visual_height()
    }

    fn push_item(&mut self, item: &Item) {
        match item {
            Item::UserMessage { text, images, .. } => {
                let display = super::file_context::display(text);
                self.last_user_prompt = Some(PendingPrompt::with_images(
                    display.clone(),
                    text.clone(),
                    images.clone(),
                ));
                self.timeline.restore_user(display, images, false);
            }
            Item::AgentMessage { text, phase, .. } => {
                self.timeline
                    .push_assistant_delta_immediate(text, phase.clone());
            }
            Item::Reasoning {
                content, summary, ..
            } => {
                let text = if content.is_empty() {
                    reasoning_blocks_text(summary)
                } else {
                    reasoning_blocks_text(content)
                };
                if !text.trim().is_empty() {
                    self.timeline.push_reasoning_delta(&text);
                }
            }
            Item::ToolExecution {
                tool_call_id,
                tool_name,
                status,
                input,
                output,
                error,
                ..
            } => {
                let tool_id = tool_call_id.clone();
                if !self.tool_names.contains_key(&tool_id) {
                    let arguments = input.as_ref().map(ToString::to_string).unwrap_or_default();
                    self.record_tool_requested_with_id(
                        tool_id.clone(),
                        ToolTimelineEntry::new(tool_name.clone(), arguments),
                    );
                }
                if !matches!(status, ThreadItemStatus::InProgress) {
                    self.record_tool_completed(
                        &tool_id,
                        matches!(status, ThreadItemStatus::Failed),
                        error.clone().or_else(|| output.clone()),
                    );
                }
            }
            Item::RoutingDecision { decision, .. } => {
                self.timeline
                    .push_system(routing_decision_summary(decision));
            }
            Item::Compaction { .. } => {}
            Item::Error { message, .. } => {
                self.timeline.push_error(message.clone());
            }
            Item::Raw { payload, .. } => {
                if let Some(text) = payload.as_str().filter(|text| !text.trim().is_empty()) {
                    self.timeline.push_system(text.to_string());
                }
            }
        }
    }

    fn prepend_item(&mut self, item: &Item) {
        match item {
            Item::UserMessage { text, images, .. } => {
                self.timeline
                    .restore_user(super::file_context::display(text), images, true);
            }
            Item::AgentMessage { text, phase, .. } => {
                self.timeline.prepend_assistant(text.clone(), phase.clone());
            }
            Item::Reasoning {
                content, summary, ..
            } => {
                let text = if content.is_empty() {
                    reasoning_blocks_text(summary)
                } else {
                    reasoning_blocks_text(content)
                };
                if !text.trim().is_empty() {
                    self.timeline.prepend_reasoning(text);
                }
            }
            Item::ToolExecution {
                id,
                tool_name,
                status,
                input,
                output,
                error,
                ..
            } => {
                if !is_stdin_tool(tool_name) {
                    let arguments = input.as_ref().map(ToString::to_string).unwrap_or_default();
                    self.timeline.prepend_saved_tool(
                        format!("history:{id}"),
                        ToolTimelineEntry::new(tool_name.clone(), arguments),
                        *status,
                        error.clone().or_else(|| output.clone()),
                    );
                }
            }
            Item::RoutingDecision { decision, .. } => {
                self.timeline
                    .prepend_system(routing_decision_summary(decision));
            }
            Item::Compaction { .. } => {}
            Item::Error { message, .. } => {
                self.timeline.prepend_error(message.clone());
            }
            Item::Raw { payload, .. } => {
                if let Some(text) = payload.as_str().filter(|text| !text.trim().is_empty()) {
                    self.timeline.prepend_system(text.to_string());
                }
            }
        }
    }

    pub(super) fn thread_exit_summary(&self) -> TuiExitSummary {
        let title = self
            .thread_title
            .clone()
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| format!("Thread {}", short_id(&self.thread_id)));
        TuiExitSummary {
            thread_id: self.thread_id.clone(),
            title,
            model: model_ref_label(self.agent_backend.id(), &self.provider, &self.model),
            message_count: self.thread_message_count,
            resume_command: format!("roder resume {}", self.thread_id),
        }
    }
}

pub(super) use history::read_thread;
use history::*;
