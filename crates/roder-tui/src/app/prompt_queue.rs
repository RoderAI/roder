mod paste;

use super::*;
pub(in crate::app) use paste::{image_attachments_from_paste, is_image_path};

pub(in crate::app) fn image_inputs_from_attachments(
    attachments: &[PromptAttachment],
) -> anyhow::Result<Vec<InputImage>> {
    attachments
        .iter()
        .filter(|a| a.is_image())
        .map(|attachment| {
            let path = match attachment {
                PromptAttachment::File(path) => path,
                PromptAttachment::Inline(image) => return Ok(image.clone()),
            };
            let bytes =
                std::fs::read(path).map_err(|err| anyhow::anyhow!("{}: {err}", path.display()))?;
            let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
            Ok(InputImage {
                image_url: format!("data:{};base64,{encoded}", mime_type_for_image_path(path)),
            })
        })
        .collect()
}

pub(in crate::app) fn mime_type_for_image_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("tif" | "tiff") => "image/tiff",
        Some("heic") => "image/heic",
        Some("heif") => "image/heif",
        Some("avif") => "image/avif",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    }
}

pub(in crate::app) fn transcript_message_with_image_attachments(
    text: &str,
    attachments: &[PromptAttachment],
) -> String {
    if attachments.is_empty() {
        return text.to_string();
    }
    let labels = attachments
        .iter()
        .map(PromptAttachment::label)
        .collect::<Vec<_>>()
        .join(", ");
    let kind = if attachments.iter().all(PromptAttachment::is_image) {
        "image"
    } else {
        "file"
    };
    let line = format!("attached {kind}{}: {labels}", plural_s(attachments.len()));
    if text.is_empty() {
        line
    } else {
        format!("{text}\n{line}")
    }
}

pub(in crate::app) fn plural_s(count: usize) -> &'static str {
    if count == 1 { "" } else { "s" }
}

pub(in crate::app) async fn run_shell_command(
    command: String,
    root: Option<&Path>,
) -> anyhow::Result<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let mut process = Command::new(shell);
    if let Some(root) = root {
        process.current_dir(root);
    }
    let output = tokio::time::timeout(
        Duration::from_secs(120),
        process.arg("-lc").arg(&command).output(),
    )
    .await
    .map_err(|_| anyhow::anyhow!("timed out after 120s"))??;
    let mut text = String::new();
    if !output.stdout.is_empty() {
        text.push_str(&String::from_utf8_lossy(&output.stdout));
    }
    if !output.stderr.is_empty() {
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&String::from_utf8_lossy(&output.stderr));
    }
    let text = text.trim_end();
    let text = if text.is_empty() { "(no output)" } else { text };
    let text = truncate_for_transcript(text, 8_000);
    if output.status.success() {
        Ok(text)
    } else {
        Err(anyhow::anyhow!(
            "exit status {}: {}",
            output
                .status
                .code()
                .map(|code| code.to_string())
                .unwrap_or_else(|| "signal".to_string()),
            text
        ))
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn submit_prompt(&mut self) {
        if self.queue_paused() && !self.has_prepared_prompt() {
            self.resume_local_queue();
            return;
        }
        if self.maybe_plan_workflow_from_composer().await {
            return;
        }

        if self.active_turn_id.is_none()
            && self.image_attachments.is_empty()
            && let Some(command) = shell_command_from_input(&composer_text(&self.composer))
        {
            self.composer = composer_textarea(self.theme);
            self.slash_command_selection = 0;
            self.run_shell_command(command).await;
            return;
        }

        let Some(pending) = self.take_prepared_prompt() else {
            return;
        };

        if self.active_turn_id.is_some() {
            self.steer_prepared_prompt(pending);
        } else {
            self.start_prepared_prompt(pending).await;
        }
    }

    pub(in crate::app) fn take_prepared_prompt(&mut self) -> Option<PendingPrompt> {
        let pending = self.prepare_prompt()?;
        self.clear_prepared_prompt();
        Some(pending)
    }

    pub(super) fn clear_prepared_prompt(&mut self) {
        self.image_attachments.clear();
        self.composer = composer_textarea(self.theme);
        self.slash_command_selection = 0;
        self.mention.popup = None;
    }

    pub(super) fn prepare_prompt(&mut self) -> Option<PendingPrompt> {
        let text = composer_text(&self.composer).trim().to_string();
        if text.is_empty() && self.image_attachments.is_empty() {
            return None;
        }
        let images = match image_inputs_from_attachments(&self.image_attachments) {
            Ok(images) => images,
            Err(err) => {
                self.timeline
                    .push_error(format!("image attachment failed: {err}"));
                return None;
            }
        };
        let message = match super::file_context::with_files(&text, &self.image_attachments) {
            Ok(message) => message,
            Err(err) => {
                self.record_error(format!("File attachment failed: {err}"));
                return None;
            }
        };
        let attachments = &self.image_attachments;
        let display = transcript_message_with_image_attachments(&text, attachments);
        let message = self
            .roadmap_mode
            .as_ref()
            .map(|roadmap| roadmap.prompt_context(&message))
            .unwrap_or(message);
        // When persistent swarm mode is on, the swarm reminder is injected
        // server-side (see Runtime::set_agent_swarm_mode), so the displayed
        // prompt and the sent message stay identical here.
        let mut pending = PendingPrompt::with_images(display, message, images);
        pending.preview_paths = attachments
            .iter()
            .filter(|a| a.is_image())
            .filter_map(|attachment| attachment.path().map(Path::to_owned))
            .collect();
        Some(pending)
    }

    pub(in crate::app) fn has_prepared_prompt(&self) -> bool {
        !composer_text(&self.composer).trim().is_empty() || !self.image_attachments.is_empty()
    }

    pub(in crate::app) fn queue_current_prompt(&mut self) -> bool {
        let Some(pending) = self.take_prepared_prompt() else {
            return false;
        };
        self.queue_prepared_prompt(pending);
        true
    }

    pub(in crate::app) async fn queue_or_start_current_prompt(&mut self) -> bool {
        let Some(pending) = self.take_prepared_prompt() else {
            return false;
        };
        if self.should_queue_prepared_prompt() {
            self.queue_prepared_prompt(pending);
        } else {
            self.start_prepared_prompt(pending).await;
        }
        true
    }

    pub(in crate::app) fn should_queue_prepared_prompt(&self) -> bool {
        !self.can_dispatch_prompt()
    }

    pub(in crate::app) fn queue_prepared_prompt(&mut self, mut pending: PendingPrompt) {
        pending
            .thread_id
            .get_or_insert_with(|| self.focused_thread_id().to_string());
        // A branch can supply only embedded images, without local file paths.
        if pending.preview_paths.is_empty()
            && let Some(image) = pending.images.first()
            && let Some(path) = super::tool_timeline::cache_inline(image)
        {
            pending.preview_paths.push(path);
        }
        self.queued_prompts.push(pending);
        self.push_event(queue_status(self.queued_prompt_count()));
    }

    pub(super) fn change_local_queue(&mut self, id: u64, action: NativeQueueAction) -> bool {
        let position = |id| {
            self.visible_queued_prompts()
                .find(|(_, p)| p.client_id == id)
                .map(|(i, _)| i)
        };
        let Some(index) = position(id) else {
            return false;
        };
        match action {
            NativeQueueAction::Edit => self.edit_queued_prompt_by_index(index),
            NativeQueueAction::Remove => self.delete_queued_prompt(index),
            NativeQueueAction::Steer => self.steer_queued_prompt(index),
            NativeQueueAction::Move { target_id, after } => {
                // Validate both IDs against the same thread before removing anything.
                let Some(target) = position(target_id).filter(|&target| target != index) else {
                    return false;
                };
                let destination = target - usize::from(index < target) + usize::from(after);
                let Some(prompt) = self.queued_prompts.remove(index) else {
                    return false;
                };
                self.queued_prompts.insert(destination, prompt);
                true
            }
        }
    }

    pub(in crate::app) fn can_edit_queued_prompt(&self) -> bool {
        self.timeline.focus() == TimelineFocus::Composer
            && !self.has_prepared_prompt()
            && self.queued_prompt_count() > 0
    }

    pub(super) fn rotate_queue(&mut self, up: bool) -> bool {
        let mut ids = self.visible_queued_prompts().map(|(_, p)| p.client_id);
        let Some(first) = ids.next() else {
            return false;
        };
        let Some(last) = ids.last() else { return false };
        let (id, target_id) = if up { (first, last) } else { (last, first) };
        self.change_local_queue(
            id,
            NativeQueueAction::Move {
                target_id,
                after: up,
            },
        )
    }

    pub(in crate::app) fn edit_latest_queued_prompt(&mut self) -> bool {
        let Some(index) = self.visible_queued_prompts().last().map(|(index, _)| index) else {
            return false;
        };
        self.edit_queued_prompt_by_index(index)
    }

    pub(in crate::app) fn edit_queued_prompt_by_index(&mut self, index: usize) -> bool {
        let Some(pending) = self.queued_prompts.remove(index) else {
            return false;
        };
        self.edit_queued_prompt(pending, Some(index))
    }

    pub(in crate::app) fn edit_queued_prompt(
        &mut self,
        pending: PendingPrompt,
        restore_index: Option<usize>,
    ) -> bool {
        if self.has_prepared_prompt() {
            if let Some(index) = restore_index {
                self.queued_prompts.insert(index, pending);
            } else {
                self.queued_prompts.push(pending);
            }
            self.record_error("Clear the composer before editing a queued prompt.".to_string());
            return false;
        }
        self.composer = composer_textarea(self.theme);
        self.composer.insert_str(pending.message);
        self.image_attachments = pending
            .images
            .into_iter()
            .map(PromptAttachment::Inline)
            .collect();
        self.slash_command_selection = 0;
        self.timeline.focus_composer();
        self.push_event(queue_status(self.queued_prompt_count()));
        true
    }

    pub(in crate::app) fn delete_queued_prompt(&mut self, index: usize) -> bool {
        if self.queued_prompts.remove(index).is_none() {
            return false;
        }
        self.push_event(queue_status(self.queued_prompt_count()));
        true
    }

    pub(in crate::app) fn steer_queued_prompt(&mut self, index: usize) -> bool {
        if self.active_turn_id.is_none() {
            return false;
        }
        let Some(pending) = self.queued_prompts.remove(index) else {
            return false;
        };
        self.steer_prepared_prompt(pending);
        self.push_event(queue_status(self.queued_prompt_count()));
        true
    }

    pub(in crate::app) fn handle_paste(&mut self, text: String) {
        if self.source_copy_active() {
            return;
        }
        if self.agent_activity.is_open() {
            return;
        }
        if self.tool_detail_modal.is_some() || self.timeline.patches_open() {
            return;
        }
        if self.confirm_dialog.is_some() {
            return;
        }
        if self.show_provider_popup {
            if self.provider_popup_screen == ProviderPopupScreen::ContextWindow {
                self.context_settings.paste(&text);
                return;
            }
            self.provider_menu_filter
                .push_str(&text.replace(['\r', '\n'], " "));
            if self.provider_popup_screen != ProviderPopupScreen::ApiKey {
                self.clamp_provider_menu_selection();
            }
            return;
        }
        if let Some(attachments) =
            image_attachments_from_paste(&text, self.project.local_dir().as_deref())
        {
            let mut added = 0usize;
            for attachment in attachments {
                if !self
                    .image_attachments
                    .iter()
                    .any(|existing| existing == &attachment)
                {
                    self.image_attachments.push(attachment);
                    added += 1;
                }
            }
            if added > 0 {
                self.push_event(format!("attached {added} image{}", plural_s(added)));
            }
            return;
        }
        self.composer.set_yank_text(text);
        self.composer.paste();
        self.slash_command_selection = 0;
    }

    pub(in crate::app) async fn run_shell_command(&mut self, command: String) {
        self.timeline.push_shell(command.clone());
        self.push_event(format!("shell command started: {command}"));
        let result = if let Some(cwd) = self.project.ssh_path() {
            let response=self.client.send_request(JsonRpcRequest{
                jsonrpc:"2.0".into(),id:Some(1.into()),method:"command/exec".into(),
                params:Some(serde_json::json!({"command":["sh","-lc",command],"cwd":cwd,"timeoutMs":120000,"outputBytesCap":16000})),
            }).await;
            decode_response::<roder_protocol::CommandExecResponse>(response).and_then(|r| {
                let text = format!("{}{}", r.stdout, r.stderr);
                anyhow::ensure!(r.exit_code == 0, "exit status {}: {}", r.exit_code, text);
                Ok(text)
            })
        } else {
            run_shell_command(command.clone(), self.project.local_dir().as_deref()).await
        };
        match result {
            Ok(output) => {
                self.timeline.push_shell_output(output);
                self.push_event(format!("shell command finished: {command}"));
            }
            Err(err) => {
                self.record_error(format!("shell command failed: {err}"));
            }
        }
    }
}
