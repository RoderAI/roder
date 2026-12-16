use super::*;

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn handle_native_command(
        &mut self,
        command: NativeInput,
        host: &mut NativeSurface,
    ) {
        if let NativeInput::ThreadRenamed {
            backend,
            thread,
            title,
        } = command
        {
            if backend == self.agent_backend.id() && thread == self.thread_id {
                self.thread_title = Some(title);
            }
            return;
        }
        if let NativeInput::SystemAppearance { dark } = command {
            if host.system_dark.replace(dark) != Some(dark) {
                // Update the rollback palette without interrupting a live preview.
                if let Some((theme, id)) = &mut host.theme_before_preview {
                    std::mem::swap(theme, &mut self.theme);
                    std::mem::swap(id, &mut self.active_theme_id);
                    self.follow_system_theme(dark);
                    std::mem::swap(theme, &mut self.theme);
                    std::mem::swap(id, &mut self.active_theme_id);
                } else {
                    self.follow_system_theme(dark);
                }
            }
            return;
        }
        // A theme change is independent of the focused dialog or running turn.
        if let NativeInput::PreviewTheme(_) | NativeInput::SetTheme(_) = &command {
            // Restore the exact original first, including when a project lacks
            // the next stylesheet or the original file has changed on disk.
            if let Some((theme, original)) = host.theme_before_preview.take() {
                self.theme = theme;
                self.active_theme_id = original;
            }
            match command {
                NativeInput::PreviewTheme(Some(id)) => {
                    let original = (self.theme, self.active_theme_id.clone());
                    if self.load_session_theme(&id) {
                        host.theme_before_preview = Some(original);
                    }
                }
                NativeInput::SetTheme(id) if !self.load_session_theme(&id) => {
                    self.push_event(format!("theme: cannot load {id} (not found or bad CSS)"));
                }
                _ => {}
            }
            return;
        }
        if matches!(command, NativeInput::CancelDictation) {
            self.voice.cancel();
            return;
        }
        // Background prefetch is independent of any modal that opened in the meantime.
        if let NativeInput::MoreHistory { thread } = command {
            if thread == self.thread_id {
                self.load_older_resume_history();
            }
            return;
        }
        if let NativeInput::NavigateQuestion {
            request_id,
            skip_remaining,
        } = command
        {
            if self.native_panel().is_some_and(|p| {
                p.question_progress.is_some() && p.request_id.as_ref() == Some(&request_id)
            }) {
                if skip_remaining {
                    self.handle_user_input_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
                        .await;
                } else if let Some(dialog) = &mut self.user_input_dialog {
                    dialog.previous();
                }
            }
            return;
        }
        if self.confirm_dialog.is_some()
            || self.user_input_dialog.is_some()
            || self.tool_detail_modal.is_some()
        {
            return;
        }
        if self.desktop_queue.editing().is_some()
            && matches!(
                command,
                NativeInput::Queue(_, _)
                    | NativeInput::SteerComposer(_)
                    | NativeInput::QueueComposer
                    | NativeInput::TeamMember(_)
                    | NativeInput::Threads
                    | NativeInput::Commands
                    | NativeInput::Settings
                    | NativeInput::ToggleDictation
                    | NativeInput::Suggestion(_)
            )
        {
            return;
        }
        match command {
            NativeInput::Goal { expected, action } => {
                self.apply_goal_action(&expected, action).await;
            }
            NativeInput::FinishQueueEdit { id, save } => {
                self.finish_queue_edit(id, save).await;
            }
            NativeInput::ToggleDictation if !self.show_palette && self.native_panel().is_none() => {
                self.toggle_dictation();
            }
            NativeInput::SteerComposer(turn) if self.active_turn_id.as_ref() == Some(&turn) => {
                if let Some(pending) = self.take_prepared_prompt() {
                    self.steer_prepared_prompt(pending);
                }
            }
            NativeInput::QueueComposer => {
                self.queue_or_start_current_prompt().await;
            }
            NativeInput::OpenTool(id) => {
                if let Some(detail) = self.timeline.detail_for_tool_id(&id) {
                    self.tool_detail_modal = Some(crate::app::ToolDetailModal::new(
                        detail,
                        self.scroll_settings,
                    ));
                }
            }
            NativeInput::TeamMember(id) => {
                self.voice.cancel();
                self.save_focused_team_timeline();
                self.team_ui.focus_member(&id);
                self.load_focused_team_timeline();
                self.timeline.focus_composer();
            }
            NativeInput::Mention(id) => {
                if let Some((_, items, _)) = self.mention_matches()
                    && let Some(i) = items.iter().position(|m| m.insert == id)
                    && let Some(p) = &mut self.mention.popup
                {
                    p.selection = i;
                    self.accept_mention();
                }
            }
            NativeInput::Queue(id, action) => {
                if matches!(action, NativeQueueAction::Edit) && self.has_prepared_prompt() {
                    self.record_error(
                        "Send or clear the current draft before editing a queued message.".into(),
                    );
                } else if self.remote_panel.is_attached() {
                    self.change_desktop_queue(id, action).await;
                } else {
                    self.change_local_queue(id, action);
                }
            }
            NativeInput::PasteImage { extension, bytes } => {
                match crate::app::tool_timeline::cache_clipboard_image(extension, &bytes) {
                    Ok(path) => {
                        let image = crate::app::PromptAttachment::new(path);
                        if !self.image_attachments.contains(&image) {
                            self.image_attachments.push(image);
                        }
                    }
                    Err(error) => self.record_error(format!("Paste image: {error}")),
                }
            }
            NativeInput::AttachFiles(paths) => {
                for path in paths {
                    let path = match crate::app::tool_timeline::cache_attachment(&path) {
                        Ok(path) => path,
                        Err(error) => {
                            self.record_error(format!("Attach {}: {error}", path.display()));
                            continue;
                        }
                    };
                    let image = crate::app::PromptAttachment::new(path);
                    if !self.image_attachments.contains(&image) {
                        self.image_attachments.push(image);
                    }
                }
            }
            NativeInput::RemoveAttachment(i, name)
                if self
                    .image_attachments
                    .get(i)
                    .is_some_and(|a| a.label() == name) =>
            {
                self.image_attachments.remove(i);
            }
            NativeInput::RestoreDraft {
                thread,
                text,
                paths,
            } if thread == self.thread_id && self.composer.is_empty() => {
                self.mention.popup = None;
                self.composer.insert_str(text);
                if self.image_attachments.is_empty() {
                    self.image_attachments
                        .extend(paths.into_iter().map(crate::app::PromptAttachment::new));
                }
            }
            NativeInput::SelectComposer if self.native_panel().is_none() && !self.show_palette => {
                self.mention.popup = None;
                self.composer.select_all()
            }
            NativeInput::PositionComposer {
                thread,
                line,
                column,
                extend,
            } if thread == self.focused_thread_id()
                && self.native_panel().is_none()
                && !self.show_palette =>
            {
                if extend {
                    if self.composer.selection_range().is_none() {
                        self.composer.start_selection();
                    }
                } else {
                    self.composer.cancel_selection();
                }
                self.composer.move_cursor(tui_textarea::CursorMove::Jump(
                    line.min(u16::MAX as usize) as u16,
                    column.min(u16::MAX as usize) as u16,
                ));
                self.update_mention_popup(true).await;
            }
            NativeInput::Suggestion(name)
                if self
                    .slash_command_matches()
                    .unwrap_or_default()
                    .iter()
                    .any(|c| c.name == name) =>
            {
                self.composer = composer_textarea(self.theme);
                self.composer.insert_str(format!("/{name} "));
            }
            NativeInput::Threads => {
                self.open_resume_palette().await;
                self.group_native_options();
            }
            NativeInput::ClosePicker if self.native_models.picker.is_some() => {
                self.close_palette();
            }
            NativeInput::ClosePicker => self.mention.popup = None,
            NativeInput::Models => self.open_native_model_picker("models"),
            NativeInput::Effort => self.open_native_model_picker("effort"),
            NativeInput::Commands | NativeInput::Accounts | NativeInput::Settings => {
                self.open_palette().await;
                self.group_native_options();
                self.add_accounts(host);
                let source = match command {
                    NativeInput::Settings => Some("settings"),
                    NativeInput::Accounts if host.local_project().is_some() => Some("accounts"),
                    NativeInput::Accounts => Some("models"),
                    _ => None,
                };
                if let Some(source) = source {
                    self.palette_source_filter = Some(source.into());
                    self.focus_palette_query();
                }
            }
            NativeInput::SelectModelQuery(selected)
                if self.show_palette && self.palette_source_filter.as_deref() == Some("models") =>
            {
                self.native_models.query_selected = selected && !self.palette_query.is_empty();
            }
            NativeInput::Filter(source)
                if self.show_palette && self.native_models.picker.is_none() =>
            {
                self.palette_source_filter = source;
                self.palette_state.select(Some(0));
                self.clamp_palette_selection();
            }
            NativeInput::Select { source, id } if self.show_palette => {
                let action = self
                    .palette_matches()
                    .into_iter()
                    .find(|m| m.entry.source_id == source && m.entry.item.id == id)
                    .map(|m| m.entry.action.clone());
                if let Some(action) = action {
                    self.accept_palette_action(action, Some(host)).await;
                }
            }
            _ => {}
        }
    }
}
