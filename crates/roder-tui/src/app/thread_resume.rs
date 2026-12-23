mod history;
mod list;
pub(super) use list::{all_threads, threads_list};
#[cfg(test)]
mod pagination_tests;
#[cfg(test)]
mod tests;

use roder_api::lifecycle::{TurnLifecycleSnapshot, TurnLifecycleState};
use roder_protocol::{
    Thread, ThreadHistoryReadParams, ThreadHistoryReadResult, ThreadItemStatus, ThreadReadParams,
    ThreadReadResult, ThreadResumeParams, ThreadResumeResult,
};

use super::*;

// Match ThreadMetadata.message_count, not the item budget (which includes tools).
fn saved_messages(items: &[ResumeItem]) -> usize {
    items
        .iter()
        .filter(|i| matches!(i.item, Item::UserMessage { .. } | Item::AgentMessage { .. }))
        .count()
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
    /// A detached turn can finish between the history read and subscription.
    /// Recheck it with the event receiver live before admitting queued input.
    pub(super) async fn reconcile_detached_turn(&mut self) -> anyhow::Result<()> {
        let Some(active) = self.active_turn_id.as_deref() else {
            return Ok(());
        };
        let read = history::read_thread_snapshot(&self.client, &self.thread_id, false).await?;
        let Some(thread) = read.thread else {
            return Ok(());
        };
        if thread.status.active_turn_id.as_deref() == Some(active) {
            return Ok(());
        }
        // Reload the bounded tail, not the whole transcript. Resume hooks
        // have already fired and must not start a second goal continuation.
        let page = history::request_history_page(&self.client, &self.thread_id, None).await;
        if let Ok(page) = decode_response::<ThreadHistoryReadResult>(page)
            && let Some(latest) = page.thread
            && latest.id == self.thread_id
        {
            let before = history::page_cursor(page.has_more, page.before)?;
            self.apply_resumed_thread(latest, read.lifecycle, before);
        } else {
            self.active_turn_id = thread.status.active_turn_id;
            self.active_turn_timer.reset();
        }
        Ok(())
    }

    pub(super) async fn load_thread(&mut self, thread_id: String) {
        self.resume_in_project(thread_id, false).await;
    }

    pub(super) async fn resume_in_project(&mut self, thread_id: String, switch_project: bool) {
        match read_thread(&self.client, &thread_id).await {
            Ok(read) => match read.thread {
                Some(thread) => {
                    if !self.prepare_thread_policy(&thread.id).await {
                        return;
                    }
                    if switch_project {
                        if self.project.ssh_path().is_none() {
                            let Some(path) = super::surface::checkout(&thread)
                                .and_then(|path| path.into_os_string().into_string().ok())
                            else {
                                self.record_error("Thread has no local checkout. Use its original runner to resume.".into());
                                return;
                            };
                            // Do not change the process cwd: other turns can be running.
                            self.project = super::state::ProjectRoot::Local(path);
                        }
                        self.team_ui = Default::default();
                        self.team_timelines.clear();
                        self.roadmap_mode = None;
                    }
                    self.apply_resumed_thread(thread, read.lifecycle, read.before);
                    if let Ok(result) =
                        super::goals::thread_goal_get(&self.client, &self.thread_id).await
                    {
                        self.current_goal = result.goal;
                    }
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
            if let Some(position) = self.timeline.saved_scroll() {
                self.switcher
                    .scroll
                    .insert(self.thread_id.clone(), position);
            }
            self.voice.cancel();
            self.confirm_dialog = None;
            self.user_input_dialog = None;
            self.current_goal = None;
            self.plan_panel = Default::default();
            self.desktop_queue = Default::default();
            self.agent_activity = super::agent_activity::AgentActivityState::default();
            self.backend_ui.reset();
            self.welcome = super::welcome::Welcome::default();
        }
        self.thread_id = thread_id.clone();
        self.prompt_admission.project_manager =
            (matches!(&self.project, super::state::ProjectRoot::Local(root) if root == &thread.cwd)
                && self.agent_backend == AgentBackendChoice::Roder
                && thread.parent_thread_id.is_none()
                && thread.runner.is_none()
                && super::surface::project::is_manager(&thread)
                && thread
                    .tool_allowlist
                    .iter()
                    .all(|name| name.starts_with("project_")))
            .then(|| thread_id.clone());
        self.thread_checkout = super::surface::checkout(&thread);
        self.active_turn_id = active_turn_id;
        self.last_completed_turn = last_completed_turn(&thread, &lifecycle);
        self.active_turn_timer = TurnTimer::default();
        if let Some(active) = &self.active_turn_id {
            let started = thread
                .turns
                .iter()
                .flatten()
                .find(|turn| turn.id == *active)
                .and_then(|turn| turn.started_at)
                .and_then(|time| time::OffsetDateTime::from_unix_timestamp(time).ok());
            self.start_active_turn_timer(Instant::now());
            self.active_turn_timer.server_start = started;
        } else {
            self.progress.set(super::TerminalProgress::Idle);
        }
        self.reset_active_turn_counters();
        self.working_status.resume(&thread, &lifecycle);
        self.context_counter_hovered = false;
        self.tool_names.clear();
        self.exec_session_tools.clear();
        self.stdin_tool_sessions.clear();
        self.hidden_stdin_tools.clear();
        self.prompt_admission.reset_rendered_thread(&thread_id);
        self.last_user_prompt = None;
        if self.drafts.enabled() {
            self.sync_draft_focus();
        } else {
            self.image_attachments.clear();
        }
        self.timeline = TimelineState::default();
        if self.project_cwd().is_some() {
            self.mention = Default::default();
            self.workspace_id = thread.workspace_id.clone();
            self.root_id = thread.root_id.clone();
        }
        if let super::state::ProjectRoot::Ssh(path) = &mut self.project {
            path.clone_from(&thread.cwd);
            self.timeline
                .set_image_origin(super::media::ImageOrigin::Ssh);
        } else {
            self.timeline
                .set_image_origin(super::media::ImageOrigin::from_thread(&thread));
        }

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

        if self.thread_title.is_none() {
            self.thread_title = title_from_thread(&thread);
        }
        let mut seen = HashMap::new();
        let items = take_unseen_items(
            thread.turns.unwrap_or_default(),
            self.active_turn_id.as_deref(),
            &mut seen,
        );
        let item_count = items.len();
        let (older_items, visible_items) = split_resume_items(items, self.provider != "pi");
        self.resume_history = ResumeHistoryState {
            older_items,
            loaded_items: visible_items.len(),
            loaded_messages: saved_messages(&visible_items),
            total_items: item_count,
            before,
            seen,
            consumed_cursors: HashSet::new(),
            revision: self.resume_history.revision.saturating_add(1),
            error: None,
            pending: None,
        };
        self.replay_resume_items(&visible_items);

        self.timeline.push_terminal_notice(format!(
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
                .push_terminal_notice("scroll up to load older saved items.");
        }
        if let Some(warning) = lifecycle_recovery_warning(&thread_id, &lifecycle) {
            self.timeline.push_system(warning);
        }
        self.timeline.follow_latest();
        if let Some(position) = self.switcher.scroll.remove(&thread_id) {
            self.timeline.restore_scroll(position);
        }
        self.push_event(format!("resumed thread {}", short_id(&thread_id)));
    }

    pub(super) fn load_older_resume_history_if_needed(&mut self) {
        if self.timeline.scroll_offset() == 0 {
            self.load_older_resume_history();
        }
    }

    pub(super) fn load_older_resume_history(&mut self) {
        if self.focused_thread_id() != self.thread_id
            || self.resume_history.pending.is_some()
            || !self.resume_history.has_older_items()
        {
            return;
        }
        self.resume_history.error = None;

        if !self.resume_history.older_items.is_empty() {
            let batch_start = self
                .resume_history
                .older_items
                .len()
                .saturating_sub(RESUME_OLDER_BATCH_ITEMS);
            let batch = self.resume_history.older_items.split_off(batch_start);
            self.prepend_resume_batch(batch);
            self.resume_history.revision = self.resume_history.revision.saturating_add(1);
            return;
        }

        if let Some(before) = self.resume_history.before.clone() {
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

    pub(super) async fn poll_older_resume_history(&mut self, terminal: bool) -> bool {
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
        self.resume_history.revision = self.resume_history.revision.saturating_add(1);
        if self.focused_thread_id() == self.thread_id {
            let result = result.and_then(|page| self.apply_older_resume_page(page));
            if let Err(error) = result {
                let message = format!("could not load older saved items: {error}");
                if terminal {
                    self.record_error(message);
                } else {
                    self.resume_history.error = Some(message);
                }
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
            before.as_ref().is_none_or(|next| {
                Some(next) != self.resume_history.before.as_ref()
                    && !self.resume_history.consumed_cursors.contains(next)
            }),
            "history cursor did not advance"
        );
        if let Some(previous) = self.resume_history.before.take() {
            self.resume_history.consumed_cursors.insert(previous);
        }
        self.resume_history.before = before;
        let batch = take_unseen_items(
            thread.turns.unwrap_or_default(),
            thread.status.active_turn_id.as_deref(),
            &mut self.resume_history.seen,
        );
        self.resume_history.total_items += batch.len();
        self.prepend_resume_batch(batch);
        Ok(())
    }

    fn prepend_resume_batch(&mut self, batch: Vec<ResumeItem>) {
        if batch.is_empty() {
            return;
        }
        // Home or a wheel event can request a page before the next frame.
        self.timeline.refresh_scroll_anchor(self.theme);
        self.resume_history.loaded_items += batch.len();
        self.resume_history.loaded_messages += saved_messages(&batch);
        self.timeline.prepend_history(batch);
        self.timeline.refresh_scroll_anchor(self.theme);
    }

    fn replay_resume_items(&mut self, items: &[ResumeItem]) {
        for saved in items {
            self.push_item(saved);
        }
    }

    fn push_item(&mut self, saved: &ResumeItem) {
        match &saved.item {
            Item::UserMessage { text, images, .. } => {
                let display = super::file_context::display(text);
                self.last_user_prompt = Some(PendingPrompt::with_images(
                    display.clone(),
                    text.clone(),
                    images.clone(),
                ));
                self.timeline
                    .restore_user(display, images, saved.turn.clone());
            }
            Item::AgentMessage { text, phase, .. } => {
                self.timeline.restore_assistant(
                    text.clone(),
                    phase.clone(),
                    saved.completed_reply.clone(),
                );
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

use history::*;
pub(super) use history::{
    ResumeItem, SeenTurn, read_thread, reasoning_blocks_text, routing_decision_summary,
};
