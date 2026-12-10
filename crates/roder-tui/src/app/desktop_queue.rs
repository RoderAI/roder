use super::*;
#[derive(Default)]
pub(super) struct DesktopQueue {
    pub(super) rows: Vec<(u64, String)>,
    next_poll: Option<Instant>,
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
        if let Ok(Some(display)) = self
            .desktop_queue_call::<Option<String>>(
                serde_json::json!({"action":"delivered","threadId":thread,"turnId":turn}),
            )
            .await
        {
            self.timeline.push_user(display);
            self.thread_message_count = self.thread_message_count.saturating_add(1);
        }
    }
    pub(super) async fn sync_desktop_queue(&mut self) -> bool {
        // A follow-up cannot overtake the initial start RPC while it is in flight.
        if !self.pending_turn_requests.is_empty() {
            return false;
        }
        let thread = self.focused_thread_id().to_owned();
        let prompt = self.queued_prompts.pop_front_for(&thread);
        let now = Instant::now();
        if prompt.is_none() && self.desktop_queue.next_poll.is_some_and(|t| now < t) {
            return false;
        }
        self.desktop_queue.next_poll = Some(now + Duration::from_millis(750));
        let params = if let Some(p) = &prompt {
            serde_json::json!({"action":"add","threadId":thread,"display":p.display,"input":pending_turn_input(p.message.clone(),p.images.clone())})
        } else {
            serde_json::json!({"action":"list","threadId":thread})
        };
        match self.desktop_queue_call::<Vec<(u64, String)>>(params).await {
            Ok(rows) => {
                let changed = rows != self.desktop_queue.rows;
                self.desktop_queue.rows = rows;
                changed
            }
            Err(e) => {
                if let Some(p) = prompt {
                    self.edit_queued_prompt(p, None);
                    self.record_error(format!("Queue submission could not be confirmed: {e}"));
                    true
                } else {
                    false
                }
            }
        }
    }
    pub(super) async fn change_desktop_queue(&mut self, id: u64, action: NativeQueueAction) {
        if matches!(action, NativeQueueAction::Edit) && self.has_prepared_prompt() {
            self.record_error(
                "Send or clear the current draft before editing a queued message.".into(),
            );
            return;
        }
        let steer = matches!(action, NativeQueueAction::Steer);
        let params = serde_json::json!({"action":if steer{"steer"}else{"take"},"threadId":self.focused_thread_id(),"id":id,"turnId":self.active_turn_id});
        match self.desktop_queue_call::<Vec<TurnInputItem>>(params).await {
            Ok(input) => {
                if matches!(action, NativeQueueAction::Edit) {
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
                self.desktop_queue.rows.retain(|r| r.0 != id);
            }
            Err(err) => self.record_error(err.to_string()),
        }
        self.desktop_queue.next_poll = None;
    }
}
