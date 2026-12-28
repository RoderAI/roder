//! What each [`MouseAction`] does. Hit testing lives in `mouse_layer.rs`.

use super::media::ImageAction;
use super::mouse_layer::{MenuList, MouseAction, MouseOutcome};
use super::*;

const ENTER: KeyEvent = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);

impl<C: AppClient> TuiApp<C> {
    /// Returns true when Roder should exit.
    pub(super) async fn handle_mouse_event(
        &mut self,
        mouse: MouseEvent,
        host: Option<&mut NativeSurface>,
    ) -> bool {
        if self.mouse.modal_open() {
            self.context_counter_hovered = false;
            self.mouse_selection = None;
        } else {
            self.update_context_counter_hover(&mouse);
        }
        let down = matches!(mouse.kind, MouseEventKind::ScrollDown);
        let outcome = self.mouse.handle(mouse);
        self.drag_queued_prompt(mouse.kind);
        match outcome {
            MouseOutcome::Activate(action) => return self.run_mouse_action(action, host).await,
            MouseOutcome::Hover(list, index) => {
                if list.selects_on_hover() {
                    self.select_menu_row(list, index);
                }
            }
            MouseOutcome::Scroll(list) => self.scroll_menu(list, down),
            MouseOutcome::ScrollModal => self.scroll_modal(mouse, down).await,
            MouseOutcome::Consumed => {}
            MouseOutcome::Pass => self.handle_mouse(mouse),
        }
        false
    }

    async fn run_mouse_action(
        &mut self,
        action: MouseAction,
        host: Option<&mut NativeSurface>,
    ) -> bool {
        match action {
            MouseAction::Key(key) if self.goal_editor.is_some() => {
                self.handle_goal_editor(Event::Key(key)).await;
            }
            MouseAction::Key(key) => return self.handle_key_event(key, host).await,
            MouseAction::Row(list, index) => self.choose_menu_row(list, index, host).await,
            MouseAction::Confirm { dialog, yes } => {
                if let Some(state) = self.confirm_dialog.as_mut()
                    && state.dialog == dialog
                {
                    state.selected = Some(if yes {
                        ConfirmChoice::Yes
                    } else {
                        ConfirmChoice::No
                    });
                    return self.handle_confirm_key(ENTER, false).await;
                }
            }
            MouseAction::UserInput(code) => {
                self.handle_user_input_key(KeyEvent::new(code, KeyModifiers::NONE))
                    .await;
            }
            MouseAction::ToggleFinding(index) => {
                self.select_menu_row(MenuList::Review, index);
                self.handle_review_panel_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE))
                    .await;
            }
            MouseAction::OpenMenu => self.open_provider_popup(),
            MouseAction::OpenModels => self.open_models_menu(),
            MouseAction::OpenReasoning => self.open_current_reasoning_menu().await,
            MouseAction::CloseMenu => {
                self.cancel_theme_preview();
                self.pending_api_key = None;
                self.provider_menu_filter.clear();
                self.show_provider_popup = false;
            }
            MouseAction::ShowShortcuts => self.show_shortcuts_dialog = true,
            MouseAction::CloseShortcuts => self.show_shortcuts_dialog = false,
            MouseAction::OpenAgents => self.agent_activity.open(),
            MouseAction::TogglePlan => self.toggle_plan_panel(),
            MouseAction::Interrupt => {
                if self.active_turn_id.is_some() {
                    self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::Interrupt));
                }
            }
            MouseAction::Image(ImageAction::Open(path)) => {
                // An absolute path cannot be mistaken for a command-line option.
                match std::path::absolute(&path) {
                    Ok(path) => self.open_externally(path.to_string_lossy()),
                    Err(error) => self.record_error(format!("Could not open file: {error}")),
                }
            }
            MouseAction::Image(ImageAction::Copy(path)) => self.start_image_copy(path),
            MouseAction::Image(ImageAction::ToggleVideo(id)) => self.timeline.toggle_video(id),
            MouseAction::DetachImage(index) => {
                if index < self.image_attachments.len() {
                    let attachment = self.image_attachments.remove(index);
                    self.push_event(format!("detached image {}", attachment.label()));
                }
            }
            // Picked when pressed: see `drag_queued_prompt`.
            MouseAction::QueuedPrompt(_, QueuedPromptAction::Pick) => {}
            MouseAction::QueuedPrompt(index, QueuedPromptAction::MoveUp) => {
                self.move_queued_prompt(index, true);
            }
            MouseAction::QueuedPrompt(index, QueuedPromptAction::MoveDown) => {
                self.move_queued_prompt(index, false);
            }
            MouseAction::QueuedPrompt(index, QueuedPromptAction::Edit) => {
                self.edit_queued_prompt_by_index(index);
            }
            MouseAction::QueuedPrompt(index, QueuedPromptAction::Delete) => {
                self.delete_queued_prompt(index);
            }
            MouseAction::QueuedPrompt(index, QueuedPromptAction::Steer) => {
                self.steer_queued_prompt(index);
            }
            MouseAction::RoadmapPane(pane) => {
                if let Some(roadmap) = self.roadmap_mode.as_mut() {
                    roadmap.focused_pane = pane;
                }
            }
        }
        false
    }

    async fn choose_menu_row(
        &mut self,
        list: MenuList,
        index: usize,
        host: Option<&mut NativeSurface>,
    ) {
        let already_selected = self.menu_position(list).0 == index;
        if !self.select_menu_row(list, index) {
            return;
        }
        match list {
            MenuList::Palette => self.handle_palette_key(ENTER, host).await,
            // Not Enter: on the key screen that saves a pasted key instead of running the row.
            MenuList::Provider => self.select_current_provider_menu_item().await,
            MenuList::UserInput => self.handle_user_input_key(ENTER).await,
            MenuList::Slash => self.run_selected_slash_command().await,
            MenuList::Mention => self.accept_mention(),
            MenuList::Inline => {
                self.handle_inline_completion_key(ENTER).await;
            }
            MenuList::Agents => self.agent_activity.handle_key(ENTER),
            MenuList::Workflows => {
                self.handle_workflow_key(ENTER).await;
            }
            MenuList::Patches => self.timeline.patch_key(KeyCode::Enter),
            MenuList::Review if already_selected => self.handle_review_panel_key(ENTER).await,
            // Installing needs the button; a click here only shows the details.
            MenuList::Review | MenuList::Plugins | MenuList::WorkflowDetail => {}
        }
    }

    /// Selected row and row count.
    fn menu_position(&self, list: MenuList) -> (usize, usize) {
        let selected = |state: &ListState| state.selected().unwrap_or(0);
        match list {
            MenuList::Palette => (selected(&self.palette_state), self.palette_matches().len()),
            MenuList::Provider => (
                selected(&self.provider_state),
                self.filtered_provider_menu_items().len(),
            ),
            MenuList::UserInput => self.user_input_dialog.as_ref().map_or((0, 0), |state| {
                (state.selected, state.current_question().options.len())
            }),
            MenuList::Slash => (
                self.slash_command_selection,
                self.slash_command_matches()
                    .map_or(0, |matches| matches.len().min(MAX_VISIBLE_SLASH_COMMANDS)),
            ),
            MenuList::Mention => self
                .mention_matches()
                .map_or((0, 0), |(_, matches, selected)| (selected, matches.len())),
            MenuList::Inline => (
                self.inline_completion_selection,
                self.inline_completion_matches().map_or(0, |matches| {
                    matches.len().min(MAX_VISIBLE_INLINE_COMPLETIONS)
                }),
            ),
            MenuList::Agents => self.agent_activity.position(),
            MenuList::Workflows | MenuList::WorkflowDetail => self.workflows.position(),
            MenuList::Plugins => self
                .plugin_browser
                .as_ref()
                .map_or((0, 0), |browser| browser.position()),
            MenuList::Review => self
                .review_panel
                .as_ref()
                .map_or((0, 0), |panel| panel.position()),
            MenuList::Patches => self.timeline.patch_position(),
        }
    }

    /// Returns false when the row is gone or is a heading.
    fn select_menu_row(&mut self, list: MenuList, index: usize) -> bool {
        let (selected, len) = self.menu_position(list);
        if index >= len {
            return false;
        }
        match list {
            MenuList::Palette => self.select_palette_row(index),
            MenuList::Provider => {
                if !self.filtered_provider_menu_items()[index].is_selectable() {
                    return false;
                }
                if self.provider_state.selected() != Some(index) {
                    self.provider_state.select(Some(index));
                    self.preview_highlighted_theme();
                }
            }
            MenuList::UserInput => {
                if let Some(state) = self.user_input_dialog.as_mut() {
                    state.selected = index;
                }
            }
            MenuList::Slash => self.slash_command_selection = index,
            MenuList::Mention => self.select_mention(index),
            MenuList::Inline => self.inline_completion_selection = index,
            MenuList::Agents => self.agent_activity.select(index),
            MenuList::Workflows | MenuList::WorkflowDetail => self.workflows.select(index),
            MenuList::Plugins => {
                if index != selected
                    && let Some(browser) = self.plugin_browser.as_mut()
                {
                    browser.select_native(index);
                }
            }
            MenuList::Review => {
                if let Some(panel) = self.review_panel.as_mut() {
                    panel.select_native(index);
                }
            }
            MenuList::Patches => self.timeline.select_patch(index),
        }
        true
    }

    /// Unlike the arrow keys, the wheel stops at the ends and steps over headings.
    fn scroll_menu(&mut self, list: MenuList, down: bool) {
        let (mut index, len) = self.menu_position(list);
        loop {
            let next = if down {
                index.checked_add(1).filter(|next| *next < len)
            } else {
                index.checked_sub(1)
            };
            let Some(next) = next else {
                return;
            };
            index = next;
            if self.select_menu_row(list, index) {
                return;
            }
        }
    }

    async fn scroll_modal(&mut self, mouse: MouseEvent, down: bool) {
        let (line, page) = if down {
            (KeyCode::Down, KeyCode::PageDown)
        } else {
            (KeyCode::Up, KeyCode::PageUp)
        };
        if let Some(modal) = self.tool_detail_modal.as_mut() {
            modal.handle_mouse(mouse);
        } else if self.timeline.patches_open() {
            self.timeline.patch_key(line);
        } else if self.side_chat.is_open() {
            self.side_chat.scroll(mouse);
        } else if self.agent_activity.is_open() {
            self.agent_activity.scroll(mouse);
        } else if self.source_copy_active() {
            self.handle_source_copy_key(KeyEvent::new(page, KeyModifiers::NONE));
        } else if self.claude_menu.is_some() {
            self.handle_claude_menu_key(KeyEvent::new(line, KeyModifiers::NONE))
                .await;
        }
    }

    /// Run the highlighted command even when the typed text also names a different one.
    async fn run_selected_slash_command(&mut self) {
        let input = composer_text(&self.composer);
        if self.image_attachments.is_empty()
            && let Some((name, args)) = commands::selected_invocation(
                &input,
                &self.command_catalog,
                self.slash_command_selection,
            )
        {
            self.run_slash_command_invocation(name, args).await;
        } else {
            self.handle_slash_command_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
                .await;
        }
    }
}
