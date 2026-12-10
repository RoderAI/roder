use super::*;

pub(in crate::app) fn image_attachments_from_paste(text: &str) -> Option<Vec<PromptAttachment>> {
    let tokens = shell_like_tokens(text);
    if tokens.is_empty() {
        return None;
    }
    let mut attachments = Vec::new();
    for token in tokens {
        let path = image_path_from_token(&token)?;
        if !attachments
            .iter()
            .any(|existing: &PromptAttachment| existing.path() == Some(path.as_path()))
        {
            attachments.push(PromptAttachment::new(path));
        }
    }
    (!attachments.is_empty()).then_some(attachments)
}

pub(in crate::app) fn image_path_from_token(token: &str) -> Option<PathBuf> {
    let path = if let Some(uri) = token.strip_prefix("file://") {
        path_from_file_uri(uri)?
    } else {
        expand_home_path(token)
    };
    is_image_path(&path).then_some(path)
}

pub(in crate::app) fn path_from_file_uri(uri: &str) -> Option<PathBuf> {
    let decoded = percent_decode(uri)?;
    #[cfg(windows)]
    {
        let path = decoded.strip_prefix('/').filter(|path| {
            let bytes = path.as_bytes();
            bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        });
        Some(PathBuf::from(path.unwrap_or(&decoded)))
    }
    #[cfg(not(windows))]
    {
        Some(PathBuf::from(decoded))
    }
}

pub(in crate::app) fn is_image_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
        return false;
    };
    let image_ext = matches!(
        ext.to_ascii_lowercase().as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "tif"
            | "tiff"
            | "heic"
            | "heif"
            | "avif"
            | "svg"
    );
    if !image_ext {
        return false;
    }
    path.is_absolute()
        || path.exists()
        || path.starts_with(".")
        || path.starts_with("..")
        || path.to_string_lossy().starts_with('~')
}

pub(in crate::app) fn shell_like_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut chars = text.trim().chars().peekable();
    while let Some(ch) = chars.next() {
        match (ch, quote) {
            ('\\', _) => {
                if chars.peek().is_some_and(|next| shell_escape_char(*next)) {
                    let next = chars.next().expect("peeked next shell escape");
                    current.push(next);
                } else {
                    current.push(ch);
                }
            }
            ('\'' | '"', None) => quote = Some(ch),
            ('\'' | '"', Some(active)) if active == ch => quote = None,
            (ch, None) if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

pub(in crate::app) fn shell_escape_char(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '\\' | '\'' | '"')
}

pub(in crate::app) fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).copied()?;
            let lo = bytes.get(i + 2).copied()?;
            decoded.push(hex_value(hi)? * 16 + hex_value(lo)?);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

pub(in crate::app) fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(in crate::app) fn expand_home_path(value: &str) -> PathBuf {
    if let Some(stripped) = value.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(stripped);
    }
    PathBuf::from(value)
}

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

pub(in crate::app) async fn run_shell_command(command: String) -> anyhow::Result<String> {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let output = tokio::time::timeout(
        Duration::from_secs(120),
        Command::new(shell).arg("-lc").arg(&command).output(),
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
        let attachments = std::mem::take(&mut self.image_attachments);
        self.composer = composer_textarea(self.theme);
        self.slash_command_selection = 0;
        self.mention.popup = None;
        let display = transcript_message_with_image_attachments(&text, &attachments);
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
        self.queued_prompts.push(pending);
        self.push_event(queue_status(self.queued_prompt_count()));
    }

    pub(in crate::app) fn can_edit_queued_prompt(&self) -> bool {
        self.timeline.focus() == TimelineFocus::Composer
            && composer_text(&self.composer).trim().is_empty()
            && self.queued_prompt_count() > 0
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
        if !pending.images.is_empty() {
            if let Some(index) = restore_index {
                self.queued_prompts.insert(index, pending);
            } else {
                self.queued_prompts.push(pending);
            }
            self.record_error("queued image prompts cannot be edited in place yet.".to_string());
            return false;
        }
        self.composer = composer_textarea(self.theme);
        self.composer.insert_str(pending.message);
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
        if self.tool_detail_modal.is_some() {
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
        if let Some(attachments) = image_attachments_from_paste(&text) {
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
        let result = if let Some(cwd) = &self.ssh_workspace {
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
            run_shell_command(command.clone()).await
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
