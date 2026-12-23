mod completions;

use super::*;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn handle_input_event(&mut self, event: Event) -> bool {
        self.handle_input_event_on(event, None).await
    }

    pub(super) async fn handle_input_event_on(
        &mut self,
        event: Event,
        host: Option<&mut NativeSurface>,
    ) -> bool {
        let event = match event {
            Event::Key(key) => Event::Key(crate::key_layout::latin_shortcut(key)),
            other => other,
        };
        if self.goal_editor.is_some() && matches!(event, Event::Key(_) | Event::Paste(_)) {
            self.handle_goal_editor(event).await;
            return false;
        }
        match event {
            Event::Key(key) if self.command_key.observe(key) => {}
            Event::FocusLost | Event::FocusGained => {
                self.command_key = transcript_hyperlinks::CommandKey::default();
                self.mouse.clear_pointer();
            }
            Event::Key(key) => return self.handle_key_event(key, host).await,
            Event::Paste(text) if self.user_input_dialog.is_some() => {
                if let Some(state) = self.user_input_dialog.as_mut() {
                    dialog::paste_user_input(state, &text);
                }
            }
            Event::Paste(text) if self.side_chat.is_open() && self.confirm_dialog.is_none() => {
                self.side_chat.paste(&text);
            }
            Event::Paste(text) if self.claude_menu.is_some() => {
                self.paste_claude_menu(text).await;
            }
            Event::Paste(text) if self.show_palette => self.paste_palette_query(&text),
            Event::Paste(text) => {
                self.handle_paste(text);
                if host.is_some() && self.native_panel().is_none() {
                    self.update_mention_popup(true).await;
                }
            }
            Event::Mouse(mouse) => return self.handle_mouse_event(mouse, host).await,
            _ => {}
        }
        false
    }

    pub(super) async fn handle_key_event(
        &mut self,
        key: KeyEvent,
        host: Option<&mut NativeSurface>,
    ) -> bool {
        if self.claude_menu.is_some() && should_handle_key_event(key) {
            self.handle_claude_menu_key(key).await;
            return false;
        }
        if host.is_some()
            && self.voice.is_busy()
            && matches!(key.code, KeyCode::Esc | KeyCode::Enter)
            && should_handle_key_event(key)
            && !self.show_palette
            && self.native_panel().is_none()
        {
            if key.code == KeyCode::Esc {
                self.voice.cancel();
            } else {
                self.toggle_dictation();
            }
            return false;
        }
        if key.code == KeyCode::Char(' ')
            && !self.side_chat.is_open()
            && (self.voice.is_busy()
                || (!self.show_palette && (host.is_none() || self.native_panel().is_none())))
            && self.handle_voice_key(key)
        {
            return false;
        }
        if !should_handle_key_event(key) {
            return false;
        }
        if let Some(modal) = self.tool_detail_modal.as_mut() {
            match modal.handle_key(key) {
                ToolDetailAction::Close => self.tool_detail_modal = None,
                ToolDetailAction::Handled => {}
            }
        } else if host.is_some()
            && key.code == KeyCode::Esc
            && let Some(dialog) = self.user_input_dialog.as_mut()
        {
            dialog.previous();
        } else if self.user_input_dialog.is_some() {
            self.handle_user_input_key(key).await;
        } else if host.is_none()
            && self.confirm_dialog_allows_policy_switch()
            && is_policy_mode_shortcut_key_in(&self.keymap, key)
        {
            self.cycle_policy_mode().await;
        } else if self.confirm_dialog.is_some() {
            if self.handle_confirm_key(key, host.is_some()).await {
                return true;
            }
        } else if self.side_chat.is_open() {
            self.handle_side_chat_key(key);
        } else if self.timeline.patches_open() {
            self.timeline.patch_key(key.code);
        } else if self.handle_source_copy_key(key) {
            // Copy mode owns navigation until explicitly dismissed.
        } else if self.agent_activity.is_open() {
            self.agent_activity.handle_key(key);
        } else if self.show_shortcuts_dialog {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
                self.show_shortcuts_dialog = false;
            } else if shortcuts::shortcut_dialog_close_key(key) {
                self.show_shortcuts_dialog = false;
            }
        } else if self.plugin_browser.is_some() {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                self.plugin_browser = None;
                self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
            } else {
                self.handle_plugin_browser_key(key).await;
            }
        } else if self.chrome_panel.is_some() {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                self.chrome_panel = None;
                self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
            } else {
                self.handle_chrome_panel_key(key).await;
            }
        } else if self.review_panel.is_some() {
            if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
                self.review_panel = None;
                self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
            } else {
                self.handle_review_panel_key(key).await;
            }
        } else if self.workflows.overlay_visible() {
            if self.handle_workflow_key(key).await {
                return false;
            }
        } else if self.show_palette {
            self.handle_palette_key(key, host).await;
        } else if host.is_some()
            && let Some(id) = self.desktop_queue.editing()
        {
            self.edit_queue_key(id, key).await;
        } else if host.is_none()
            && !self.show_provider_popup
            && key.modifiers == KeyModifiers::CONTROL
            && matches!(key.code, KeyCode::Char('g' | 'o'))
            && !palette_ui::is_palette_open_key_in(&self.keymap, key)
        {
            if key.code == KeyCode::Char('g') {
                self.open_goal_editor();
            } else {
                self.open_thread_switcher().await;
            }
        } else if palette_ui::is_palette_open_key_in(&self.keymap, key) {
            if let Some(host) = host {
                self.handle_native_command(NativeInput::Commands, host)
                    .await;
            } else {
                self.open_palette().await;
            }
        } else if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('p') {
            if self.show_provider_popup {
                // Toggling the popup off short-circuits the
                // normal Esc path, so revert any in-progress
                // theme preview here too.
                self.cancel_theme_preview();
                self.show_provider_popup = false;
            } else {
                self.open_provider_popup().await;
            }
        } else if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('l') {
            self.show_event_log = !self.show_event_log;
            self.push_event(if self.show_event_log {
                "event log shown".to_string()
            } else {
                "event log hidden".to_string()
            });
        } else if is_plan_panel_toggle_key(key) {
            self.toggle_plan_panel();
        } else if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Exit));
        } else if host.is_none()
            && is_policy_mode_shortcut_key_in(&self.keymap, key)
            && self.roadmap_mode.is_none()
        {
            // In roadmap mode shift-tab navigates panes instead
            // of cycling policy modes.
            self.cycle_policy_mode().await;
        } else if self.show_provider_popup {
            if key.code == KeyCode::Enter
                && let Some(host) = host
                && self.provider_popup_screen == ProviderPopupScreen::Reasoning
                && self.provider_state.selected().is_some_and(|i| {
                    matches!(
                        self.filtered_provider_menu_items().get(i),
                        Some(ProviderMenuItem::Reasoning(_))
                    )
                })
            {
                self.publish_switching_model(host);
            }
            self.handle_provider_popup_key(key).await;
        } else if self.roadmap_mode.is_some() && self.handle_roadmap_key(key).await {
            return false;
        } else {
            self.handle_composer_area_key(key, host.is_some()).await;
        }
        false
    }

    pub(super) async fn handle_provider_popup_key(&mut self, key: KeyEvent) {
        if self.provider_popup_screen == ProviderPopupScreen::ContextWindow {
            self.handle_context_settings_key(key).await;
            return;
        }
        match key.code {
            KeyCode::Esc => self.close_or_back_provider_popup(),
            KeyCode::Char('o')
                if matches!(
                    self.provider_popup_screen,
                    ProviderPopupScreen::ApiKey
                        | ProviderPopupScreen::WebSearch
                        | ProviderPopupScreen::Providers
                ) && key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.open_api_key_page().await;
            }
            // Without a key, Enter runs the highlighted row like any other menu.
            KeyCode::Enter
                if self.provider_popup_screen == ProviderPopupScreen::ApiKey
                    && !self.provider_menu_filter.trim().is_empty() =>
            {
                self.submit_api_key().await;
            }
            KeyCode::Backspace if self.provider_popup_screen == ProviderPopupScreen::ApiKey => {
                self.provider_menu_filter.pop();
            }
            KeyCode::Char(c)
                if self.provider_popup_screen == ProviderPopupScreen::ApiKey
                    && !key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.provider_menu_filter.push(c);
            }
            KeyCode::Delete if self.provider_popup_screen == ProviderPopupScreen::Providers => {
                if let Some(selected) = self.provider_state.selected() {
                    if let Some(ProviderMenuItem::Provider(provider)) =
                        self.filtered_provider_menu_items().get(selected).cloned()
                    {
                        self.clear_or_logout_provider(provider).await;
                    }
                }
            }
            KeyCode::Char('d') | KeyCode::Char('r')
                if self.provider_popup_screen == ProviderPopupScreen::Providers
                    && key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                if let Some(selected) = self.provider_state.selected() {
                    if let Some(ProviderMenuItem::Provider(provider)) =
                        self.filtered_provider_menu_items().get(selected).cloned()
                    {
                        self.clear_or_logout_provider(provider).await;
                    }
                }
            }
            _ if is_dialog_menu_previous_key(key) => {
                self.select_previous_provider_menu_item();
            }
            _ if is_dialog_menu_next_key(key) => {
                self.select_next_provider_menu_item();
            }
            KeyCode::Enter => self.select_current_provider_menu_item().await,
            KeyCode::Backspace => {
                self.provider_menu_filter.pop();
                self.provider_state = ListState::default();
                self.clamp_provider_menu_selection();
                self.preview_highlighted_theme();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.provider_menu_filter.push(c);
                self.provider_state = ListState::default();
                self.clamp_provider_menu_selection();
                self.preview_highlighted_theme();
            }
            _ => {}
        }
    }

    async fn handle_composer_area_key(&mut self, key: KeyEvent, native: bool) {
        if key.code == KeyCode::Left
            && key.modifiers.is_empty()
            && !self.timeline.is_focused()
            && composer_text(&self.composer).is_empty()
        {
            self.agent_activity.open();
            return;
        }
        if is_team_focus_next_key(key) {
            self.cycle_team_focus(true);
            return;
        }
        if is_team_focus_previous_key(key) {
            self.cycle_team_focus(false);
            return;
        }
        if self.handle_mention_key(key) {
            return;
        }
        if native && super::composer::native_edit(&mut self.composer, key) {
            self.slash_command_selection = 0;
            self.update_mention_popup(true).await;
            return;
        }
        if self.handle_workflow_trigger_key(key).await {
            return;
        }
        // The terminal's start-of-line completion list is never drawn in Flash.
        if !native && self.handle_inline_completion_key(key).await {
            return;
        }
        if self.handle_slash_command_key(key).await {
            return;
        }
        // Decide after processing the latest keystrokes. The last published
        // frame can predate a just-typed mention when Enter follows quickly.
        let queue_enter = native
            && key.code == KeyCode::Enter
            && key.modifiers.is_empty()
            && (self.active_turn_id.is_some() || !self.pending_turn_requests.is_empty());
        if queue_enter || composer_queue_key(key, self.has_prepared_prompt()) {
            self.queue_or_start_current_prompt().await;
            return;
        }
        if shortcuts::should_open_shortcuts_dialog(
            key,
            composer_text(&self.composer).trim().is_empty(),
            self.timeline.focus() == TimelineFocus::Composer,
        ) {
            self.show_shortcuts_dialog = true;
            return;
        }
        if self.active_turn_id.is_some()
            && let Some(shortcut) = active_turn_prompt_shortcut(key, self.has_prepared_prompt())
        {
            match shortcut {
                ActiveTurnPromptShortcut::Queue => {
                    self.queue_or_start_current_prompt().await;
                }
            }
            return;
        }
        if !native
            && key.modifiers == KeyModifiers::ALT
            && matches!(key.code, KeyCode::Up | KeyCode::Down)
            && self.rotate_queue(key.code == KeyCode::Up)
        {
            return;
        }
        if key.code == KeyCode::Up && self.can_edit_queued_prompt() {
            self.edit_latest_queued_prompt();
            return;
        }
        if key.code == KeyCode::Tab {
            self.timeline.focus_latest();
            return;
        }
        if self.timeline.is_focused() && self.timeline.handle_key(key) {
            if matches!(
                key.code,
                KeyCode::PageUp | KeyCode::Home | KeyCode::Up | KeyCode::Char('k' | '[' | '{')
            ) {
                self.load_older_resume_history_if_needed();
            }
            return;
        }
        match key.code {
            KeyCode::Esc => {
                self.confirm_dialog = if self.active_turn_id.is_some() {
                    Some(ConfirmDialogState::new(ConfirmDialog::Interrupt))
                } else {
                    Some(ConfirmDialogState::new(ConfirmDialog::Exit))
                };
            }
            KeyCode::Backspace
                if composer_text(&self.composer).is_empty()
                    && !self.image_attachments.is_empty() =>
            {
                if let Some(attachment) = self.image_attachments.pop() {
                    self.push_event(format!("detached image {}", attachment.label()));
                }
            }
            _ => match handle_composer_key(&mut self.composer, key) {
                ComposerKeyAction::Submit => self.submit_prompt().await,
                action => {
                    if action == ComposerKeyAction::Edited {
                        self.slash_command_selection = 0;
                    }
                    self.timeline.focus_composer();
                    self.update_mention_popup(native).await;
                }
            },
        }
    }
}
