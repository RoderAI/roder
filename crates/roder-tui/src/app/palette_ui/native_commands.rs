use super::*;

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) async fn handle_native_command(
        &mut self,
        command: NativeInput,
        host: &mut NativeSurface,
    ) {
        if matches!(command, NativeInput::CancelDictation) {
            self.voice.cancel();
            return;
        }
        if self.confirm_dialog.is_some()
            || self.user_input_dialog.is_some()
            || self.tool_detail_modal.is_some()
        {
            return;
        }
        match command {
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
            NativeInput::MoreHistory => self.load_older_resume_history(),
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
            NativeInput::Queue(id, action) if self.remote_panel.is_attached() => {
                self.change_desktop_queue(id, action).await
            }
            NativeInput::Queue(id, action) => {
                let index = self
                    .visible_queued_prompts()
                    .find(|(_, p)| p.client_id == id)
                    .map(|(i, _)| i);
                if let Some(i) = index {
                    match action {
                        crate::app::NativeQueueAction::Edit => self.edit_queued_prompt_by_index(i),
                        crate::app::NativeQueueAction::Remove => self.delete_queued_prompt(i),
                        crate::app::NativeQueueAction::Steer => self.steer_queued_prompt(i),
                    };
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
                self.composer.insert_str(text);
                if self.image_attachments.is_empty() {
                    self.image_attachments
                        .extend(paths.into_iter().map(crate::app::PromptAttachment::new));
                }
            }
            NativeInput::SelectComposer if self.native_panel().is_none() && !self.show_palette => {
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
            NativeInput::Models => self.open_native_model_picker("models"),
            NativeInput::Effort => self.open_native_model_picker("effort"),
            NativeInput::Permissions => self.open_native_permissions(),
            NativeInput::Commands => {
                self.open_palette().await;
                self.group_native_options();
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
