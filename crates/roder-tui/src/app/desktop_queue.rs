use super::*;

const POLL_INTERVAL: Duration = Duration::from_millis(750);

// Give all idle tabs a common deadline so the runtime can wake once per
// refresh interval. The first queue read and user actions are still immediate.
fn next_refresh(now: Instant) -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let elapsed = now.saturating_duration_since(*START.get_or_init(|| now));
    let phase = elapsed.as_nanos() % POLL_INTERVAL.as_nanos();
    now + (POLL_INTERVAL - Duration::from_nanos(phase as u64))
}

#[derive(Default)]
pub(super) struct DesktopQueue {
    thread_id: Option<String>,
    pub(super) rows: Vec<(u64, String)>,
    pub(super) previews: HashMap<u64, PathBuf>,
    images: super::tool_timeline::StoredImages,
    next_poll: Option<Instant>,
    edit: Option<QueueEdit>,
}

struct QueueEdit {
    id: u64,
    thread: String,
    token: String,
    warned: bool,
}

impl DesktopQueue {
    pub(super) fn time_until_refresh(&self, now: Instant) -> Duration {
        self.next_poll
            .map(|deadline| deadline.saturating_duration_since(now))
            .unwrap_or(POLL_INTERVAL)
    }

    pub(super) fn editing(&self) -> Option<u64> {
        self.edit.as_ref().map(|edit| edit.id)
    }

    pub(super) fn edit_uncertain(&self) -> bool {
        self.edit.as_ref().is_some_and(|edit| edit.warned)
    }

    pub(super) fn has_rows_for(&self, thread: &str) -> bool {
        self.thread_id.as_deref() == Some(thread) && !self.rows.is_empty()
    }
}

impl<C: AppClient> TuiApp<C> {
    async fn desktop_queue_call<T: serde::de::DeserializeOwned>(
        &self,
        params: Value,
    ) -> anyhow::Result<T> {
        decode_response(
            self.client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: Some(1.into()),
                    method: "desktop/queue".into(),
                    params: Some(params),
                })
                .await,
        )
    }
    pub(super) async fn show_dispatched_prompt(&mut self, thread: &str, turn: &str) {
        if let Ok(Some((display, images))) = self
            .desktop_queue_call::<Option<(String, Vec<String>)>>(
                serde_json::json!({"action":"delivered","threadId":thread,"turnId":turn}),
            )
            .await
        {
            self.timeline.push_user(display);
            self.timeline.attach_embedded_images(images.into_iter());
            self.thread_message_count = self.thread_message_count.saturating_add(1);
        }
    }
    async fn replace_desktop_rows(
        &mut self,
        rows: Vec<(u64, String)>,
        added: Option<&PendingPrompt>,
    ) -> bool {
        if rows == self.desktop_queue.rows {
            return false;
        }
        // Refresh changed rows, retaining previews during ordinary reorders.
        let prior: HashMap<_, _> = self
            .desktop_queue
            .rows
            .iter()
            .map(|(id, text)| (*id, text))
            .collect();
        let mut known: HashSet<_> = rows
            .iter()
            .filter(|(id, text)| prior.get(id).copied() == Some(text))
            .map(|r| r.0)
            .collect();
        let live: HashSet<_> = rows.iter().map(|r| r.0).collect();
        self.desktop_queue
            .previews
            .retain(|id, _| known.contains(id));
        // The daemon appends under the same lock used to return the rows.
        if let Some(prompt) = added
            && let Some(&(id, _)) = rows.last()
        {
            known.insert(id);
            if let Some(path) = prompt.preview_paths.first() {
                self.desktop_queue.previews.insert(id, path.clone());
            }
        }
        self.desktop_queue.rows = rows;
        // A newly attached window has no client-side preview paths. Request
        // only the first embedded image of each previously unseen message.
        let missing: Vec<_> = self
            .desktop_queue
            .rows
            .iter()
            .map(|r| r.0)
            .filter(|id| !known.contains(id))
            .collect();
        if !missing.is_empty() {
            let params = serde_json::json!({
                "action": "previews", "threadId": self.focused_thread_id(), "ids": missing,
            });
            if let Ok(previews) = self.desktop_queue_call::<Vec<(u64, String)>>(params).await {
                for (id, url) in previews {
                    if live.contains(&id)
                        && !known.contains(&id)
                        && let Some(path) = self.desktop_queue.images.materialize(&url)
                    {
                        self.desktop_queue.previews.insert(id, path);
                    }
                }
            }
        }
        true
    }
    async fn transfer_desktop_prompts(&mut self) -> bool {
        let mut changed = false;
        while !self.queued_prompts.is_empty() {
            // Never let a follow-up overtake a start or steer on its own
            // thread. Other threads can transfer even after focus moved.
            let Some(index) = self.queued_prompts.iter().position(|prompt| {
                let thread = prompt
                    .thread_id
                    .as_deref()
                    .unwrap_or_else(|| self.focused_thread_id());
                !self.drafts.paused(thread)
                    && !self
                        .pending_turn_requests
                        .iter()
                        .any(|r| r.thread_id == thread)
            }) else {
                break;
            };
            let prompt = self
                .queued_prompts
                .remove(index)
                .expect("located queued prompt");
            let thread = prompt
                .thread_id
                .as_deref()
                .unwrap_or_else(|| self.focused_thread_id())
                .to_owned();
            let params = serde_json::json!({
                "action":"add", "threadId":thread, "display":prompt.display,
                "afterTurnId": self.active_turn_id.as_deref().filter(|_| thread == self.focused_thread_id()),
                "input":pending_turn_input(prompt.message.clone(),prompt.images.clone()),
            });
            match self.desktop_queue_call(params).await {
                Ok(rows) => {
                    if self.desktop_queue.thread_id.as_deref() == Some(&thread) {
                        self.desktop_queue.next_poll = Some(next_refresh(Instant::now()));
                        changed |= self.replace_desktop_rows(rows, Some(&prompt)).await;
                    }
                }
                Err(error) => {
                    // A missing acknowledgement can mean the daemon already
                    // accepted this item. Never auto-replay it or replace a draft.
                    self.prompt_admission
                        .retain_recovery(thread.clone(), prompt);
                    self.record_error(format!(
                        "Queue submission for {thread} could not be confirmed: {error}. Check the queue and history before /retry or /retry discard."
                    ));
                    self.desktop_queue.next_poll = None;
                    changed = true;
                }
            }
        }
        changed
    }

    pub(super) async fn flush_desktop_queue(&mut self) {
        if let Some(id) = self.desktop_queue.editing() {
            self.finish_queue_edit(id, false).await;
        }
        // A native window can disconnect between submitting the first turn and
        // its acknowledgement. Wait only for admission (with its normal timeout),
        // never for inference. Already transferred rows belong to the daemon.
        while !self.queued_prompts.is_empty() {
            self.finish_turn_requests_if_ready().await;
            self.transfer_desktop_prompts().await;
            if !self.queued_prompts.is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    }

    pub(super) async fn sync_desktop_queue(&mut self) -> bool {
        let thread = self.focused_thread_id().to_owned();
        let mut changed = false;
        if self.desktop_queue.thread_id.as_deref() != Some(&thread) {
            if let Some(id) = self.desktop_queue.editing() {
                self.finish_queue_edit(id, false).await;
            }
            changed = !self.desktop_queue.rows.is_empty();
            self.desktop_queue = DesktopQueue {
                thread_id: Some(thread.clone()),
                ..Default::default()
            };
        }
        changed |= self.transfer_desktop_prompts().await;
        // Reads are safe even when writes are waiting on a turn receipt.
        let now = Instant::now();
        if self.desktop_queue.next_poll.is_some_and(|t| now < t) {
            return changed;
        }
        self.desktop_queue.next_poll = Some(next_refresh(now));
        let mut params = serde_json::json!({"action":"list","threadId":thread});
        if let Some(edit) = &self.desktop_queue.edit {
            params["token"] = Value::String(edit.token.clone());
        }
        match self.desktop_queue_call(params).await {
            Ok(rows) => {
                if let Some(edit) = &mut self.desktop_queue.edit {
                    changed |= std::mem::take(&mut edit.warned);
                }
                changed |= self.replace_desktop_rows(rows, None).await;
            }
            Err(err) => {
                if let Some(edit) = &mut self.desktop_queue.edit
                    && !std::mem::replace(&mut edit.warned, true)
                {
                    self.record_error(format!("Queue pause could not be confirmed: {err}"));
                    changed = true;
                }
            }
        }
        changed
    }
    pub(super) async fn change_desktop_queue(&mut self, id: u64, action: NativeQueueAction) {
        let method = match action {
            NativeQueueAction::Move { target_id, after } => {
                let params = serde_json::json!({
                    "action": "move",
                    "threadId": self.focused_thread_id(),
                    "id": id,
                    "targetId": target_id,
                    "after": after,
                });
                match self.desktop_queue_call(params).await {
                    Ok(rows) => {
                        self.replace_desktop_rows(rows, None).await;
                    }
                    Err(err) => {
                        // A different window or dispatch may have claimed either prompt.
                        self.desktop_queue.next_poll = None;
                        self.record_error(err.to_string());
                    }
                }
                return;
            }
            NativeQueueAction::Edit => {
                self.start_queue_edit(id).await;
                return;
            }
            NativeQueueAction::Remove => "take",
            NativeQueueAction::Steer => "steer",
        };
        let params = serde_json::json!({"action":method,"threadId":self.focused_thread_id(),"id":id,"turnId":self.active_turn_id});
        match self.desktop_queue_call::<Vec<TurnInputItem>>(params).await {
            Ok(input) => {
                // The daemon has already sent the steer. Unlike a queued start,
                // it won't produce a new turn-start notification for display.
                if method == "steer"
                    && let Some((_, display)) = self.desktop_queue.rows.iter().find(|r| r.0 == id)
                {
                    self.timeline
                        .push_prompt(format!("steer: {display}"), NativePrompt::Steer);
                    self.timeline.attach_embedded_images(
                        input.into_iter().filter_map(|part| part.image_url),
                    );
                    self.thread_message_count = self.thread_message_count.saturating_add(1);
                }
                self.desktop_queue.rows.retain(|r| r.0 != id);
                self.desktop_queue.previews.remove(&id);
            }
            Err(err) => self.record_error(err.to_string()),
        }
        self.desktop_queue.next_poll = None;
    }

    async fn start_queue_edit(&mut self, id: u64) {
        if self.desktop_queue.edit.is_some() || self.has_prepared_prompt() {
            return;
        }
        let thread = self.focused_thread_id().to_owned();
        let params = serde_json::json!({"action":"edit","threadId":thread,"id":id});
        match self
            .desktop_queue_call::<(String, Vec<TurnInputItem>)>(params)
            .await
        {
            Ok((token, input)) => {
                self.voice.cancel();
                self.desktop_queue.edit = Some(QueueEdit {
                    id,
                    token,
                    thread,
                    warned: false,
                });
                self.composer = composer_textarea(self.theme);
                for part in input {
                    if let Some(text) = part.text {
                        match super::file_context::edit(&text) {
                            Ok((prompt, attachments)) => {
                                self.composer.insert_str(prompt);
                                self.image_attachments.extend(attachments);
                            }
                            Err(_) => {
                                self.composer.insert_str(text);
                            }
                        }
                    }
                    if let Some(image_url) = part.image_url {
                        let image = InputImage { image_url };
                        let attachment = super::tool_timeline::cache_inline(&image)
                            .map(PromptAttachment::new)
                            .unwrap_or_else(|| PromptAttachment::Inline(image));
                        self.image_attachments.push(attachment);
                    }
                }
            }
            Err(err) => self.record_error(err.to_string()),
        }
    }

    pub(super) async fn finish_queue_edit(&mut self, id: u64, save: bool) {
        let Some(edit) = self.desktop_queue.edit.as_ref().filter(|e| e.id == id) else {
            return;
        };
        if save && edit.thread != self.focused_thread_id() {
            return;
        }
        let mut params = serde_json::json!({
            "action": if save { "saveEdit" } else { "cancelEdit" },
            "threadId": edit.thread, "id": id, "token": edit.token,
        });
        if save {
            if !self.has_prepared_prompt() {
                self.record_error("Add text or an attachment before saving.".into());
                return;
            }
            let Some(prompt) = self.prepare_prompt() else {
                return;
            };
            params["display"] = Value::String(prompt.display);
            params["input"] = serde_json::json!(pending_turn_input(prompt.message, prompt.images));
        }
        match self.desktop_queue_call(params).await {
            Ok(rows) => {
                if save {
                    // Even an edit retaining the attachment name can change its image.
                    self.desktop_queue.rows.retain(|r| r.0 != id);
                }
                self.replace_desktop_rows(rows, None).await;
            }
            Err(err) if save => {
                if let Some(edit) = &mut self.desktop_queue.edit {
                    edit.warned = true;
                }
                self.record_error(format!("Queue edit could not be confirmed: {err}"));
                return;
            }
            Err(err) => self.record_error(format!(
                "The queue will resume when the edit expires: {err}"
            )),
        }
        self.clear_prepared_prompt();
        self.desktop_queue.edit = None;
        self.desktop_queue.next_poll = None;
    }

    pub(super) async fn edit_queue_key(&mut self, id: u64, key: KeyEvent) {
        if self.handle_mention_key(key) {
            return;
        }
        if key.code == KeyCode::Esc || (key.code == KeyCode::Enter && key.modifiers.is_empty()) {
            self.finish_queue_edit(id, key.code == KeyCode::Enter).await;
        } else {
            if !super::composer::native_edit(&mut self.composer, key) {
                handle_composer_key(&mut self.composer, key);
            }
            self.update_mention_popup(true).await;
        }
    }
}
