mod actions;

use super::thread_resume::threads_list;
use super::*;
use crate::palette::{
    PaletteAction, collect_entries, cycle_source_filter,
    index::{PaletteMatch, search as search_palette},
    packages::packages_source,
    processes::process_source,
    render::palette_list,
    skills::skill_source,
    sources::{
        agent_source, chrome_source, command_source, file_source, knowledge_source,
        marketplace_source, media_source, memories_source, mode_source, model_source,
        remote_source, roadmap_source, runner_source, settings_source, theme_source, thread_source,
        workflow_import_source,
    },
};
use crate::theme::{discover_themes, discovery::default_directories};
use roder_protocol::{MarketplacesListResult, PackagesListResult};

pub(super) fn is_palette_open_key(key: crossterm::event::KeyEvent) -> bool {
    is_palette_open_key_in(&crate::keymap::Keymap::default(), key)
}

pub(super) fn is_palette_open_key_in(
    keymap: &crate::keymap::Keymap,
    key: crossterm::event::KeyEvent,
) -> bool {
    keymap.matches(crate::keymap::Action::OpenPalette, key)
}

fn is_palette_close_key(key: crossterm::event::KeyEvent) -> bool {
    key.code == KeyCode::Esc
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn open_palette(&mut self) {
        self.show_provider_popup = false;
        self.palette_query.clear();
        self.palette_source_filter = None;
        self.populate_palette().await;
    }

    pub(super) async fn open_resume_palette(&mut self) {
        self.show_provider_popup = false;
        self.palette_query.clear();
        self.palette_source_filter = Some("threads".to_string());
        self.populate_palette().await;
    }

    pub(super) async fn populate_palette(&mut self) {
        self.refresh_command_catalog().await;

        let threads = match threads_list(&self.client).await {
            Ok(threads) => threads,
            Err(err) => {
                self.push_event(format!("thread/list unavailable: {err}"));
                Vec::new()
            }
        };
        let agents = match self.agents_list().await {
            Ok(agents) => agents,
            Err(err) => {
                self.push_event(format!("agents/list unavailable: {err}"));
                AgentsListResult { agents: Vec::new() }
            }
        };
        let providers = match self.providers_list().await {
            Ok(providers) => Some(providers),
            Err(err) => {
                self.push_event(format!("providers/list unavailable: {err}"));
                None
            }
        };
        let speech_providers = if self.palette_source_enabled("settings") {
            match self.speech_providers_list().await {
                Ok(providers) => Some(providers),
                Err(err) => {
                    self.push_event(format!("speech/providers/list unavailable: {err}"));
                    None
                }
            }
        } else {
            None
        };
        let settings = match settings_get(&self.client).await {
            Ok(settings) => Some(settings),
            Err(err) => {
                self.push_event(format!("settings/get unavailable: {err}"));
                None
            }
        };
        let runners = match self.runners_list().await {
            Ok(runners) => Some(runners),
            Err(err) => {
                self.push_event(format!("runners/list unavailable: {err}"));
                None
            }
        };
        let marketplaces = match self.marketplaces_list().await {
            Ok(marketplaces) => Some(marketplaces),
            Err(err) => {
                self.push_event(format!("marketplaces/list unavailable: {err}"));
                None
            }
        };
        let packages = if self.palette_source_enabled("packages") {
            match self.packages_list().await {
                Ok(packages) => Some(packages),
                Err(err) => {
                    self.push_event(format!("packages/list unavailable: {err}"));
                    None
                }
            }
        } else {
            None
        };
        let skills = match self.skills_list().await {
            Ok(skills) => Some(skills),
            Err(err) => {
                self.push_event(format!("skills/list unavailable: {err}"));
                None
            }
        };
        let processes = match self.processes_list(true).await {
            Ok(processes) => Some(processes),
            Err(err) => {
                self.push_event(format!("processes/list unavailable: {err}"));
                None
            }
        };

        let mut sources = Vec::new();
        if self.palette_source_enabled("commands") {
            sources.push(command_source(&self.command_catalog));
        }
        if self.palette_source_enabled("threads") {
            sources.push(thread_source(&threads));
        }
        if self.palette_source_enabled("agents") {
            sources.push(agent_source(&agents.agents));
        }
        if self.ssh_workspace.is_none()
            && self.palette_source_enabled("files")
            && let Ok(root) = std::env::current_dir()
        {
            sources.push(file_source(&root));
        }
        if self.palette_source_enabled("modes") {
            sources.push(mode_source(self.policy_mode));
        }
        if self.palette_source_enabled("settings")
            && let Some(settings) = settings.as_ref()
        {
            sources.push(settings_source(
                &settings.web_search,
                &settings.search_index,
                &settings.shell,
                speech_providers.as_ref(),
                self.voice.provider(),
                self.voice.model(),
            ));
        }
        if self.palette_source_enabled("runners")
            && let Some(runners) = runners.as_ref()
        {
            sources.push(runner_source(runners));
        }
        if self.palette_source_enabled("models")
            && let Some(providers) = providers.as_ref()
        {
            sources.push(model_source(providers));
        }
        if self.palette_source_enabled("themes") {
            let entries = discover_themes(&default_directories());
            sources.push(theme_source(&entries, self.active_theme_id.as_deref()));
        }
        if self.palette_source_enabled("workflow-imports") {
            sources.push(workflow_import_source());
        }
        if self.palette_source_enabled("marketplaces")
            && let Some(marketplaces) = marketplaces.as_ref()
        {
            sources.push(marketplace_source(&marketplaces.marketplaces));
        }
        if self.palette_source_enabled("packages")
            && let Some(packages) = packages.as_ref()
        {
            sources.push(packages_source(&packages.packages, &packages.diagnostics));
        }
        if self.palette_source_enabled("skills")
            && let Some(skills) = skills.as_ref()
        {
            sources.push(skill_source(&skills.skills));
        }
        if self.palette_source_enabled("media") {
            sources.push(media_source());
        }
        if self.palette_source_enabled("memories") {
            sources.push(memories_source());
        }
        if self.palette_source_enabled("knowledge") {
            sources.push(knowledge_source());
        }
        if self.palette_source_enabled("processes")
            && let Some(processes) = processes.as_ref()
        {
            sources.push(process_source(&processes.processes));
        }
        if self.palette_source_enabled("remote") {
            sources.push(remote_source());
        }
        if self.palette_source_enabled("chrome") {
            sources.push(chrome_source());
        }
        if self.palette_source_enabled("roadmaps") {
            sources.push(roadmap_source());
        }
        self.palette_entries = collect_entries(&sources);
        self.palette_state
            .select((!self.palette_entries.is_empty()).then_some(0));
        self.show_palette = true;
    }

    pub(super) async fn handle_palette_key(&mut self, key: crossterm::event::KeyEvent) {
        match key.code {
            _ if is_palette_close_key(key) => {
                self.show_palette = false;
            }
            KeyCode::Up => {
                self.move_palette_selection(-1);
            }
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_palette_selection(-1);
            }
            KeyCode::Down => {
                self.move_palette_selection(1);
            }
            KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_palette_selection(1);
            }
            KeyCode::Tab => {
                self.palette_source_filter = cycle_source_filter(
                    self.palette_source_filter.as_deref(),
                    &self.palette_entries,
                );
                self.clamp_palette_selection();
            }
            KeyCode::Enter => {
                self.execute_selected_palette_action().await;
            }
            KeyCode::Backspace => {
                self.palette_query.pop();
                self.clamp_palette_selection();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.palette_query.push(c);
                self.clamp_palette_selection();
            }
            _ => {}
        }
    }

    pub(super) fn render_palette_popup(&mut self, f: &mut Frame<'_>, area: Rect) {
        let matches = self.palette_matches();
        let list = palette_list(
            &matches,
            &self.palette_query,
            self.palette_source_filter.as_deref(),
            self.theme.palette(),
        );
        let selected = self
            .palette_state
            .selected()
            .unwrap_or(0)
            .min(matches.len().saturating_sub(1));
        if matches.is_empty() {
            self.palette_state.select(None);
        } else {
            self.palette_state.select(Some(selected));
        }
        let palette_area = centered_rect(area, area.width.min(86), area.height.min(18));
        f.render_widget(Clear, palette_area);
        f.render_stateful_widget(list, palette_area, &mut self.palette_state);
    }

    pub(super) fn palette_matches(&self) -> Vec<PaletteMatch<'_>> {
        search_palette(
            &self.palette_entries,
            &self.palette_query,
            self.palette_source_filter.as_deref(),
        )
    }

    pub(super) async fn handle_native_command(&mut self, command: NativeInput) {
        if self.confirm_dialog.is_some()
            || self.user_input_dialog.is_some()
            || self.tool_detail_modal.is_some()
        {
            return;
        }
        match command {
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
                    self.tool_detail_modal =
                        Some(super::ToolDetailModal::new(detail, self.scroll_settings));
                }
            }
            NativeInput::TeamMember(id) => {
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
                        super::NativeQueueAction::Edit => self.edit_queued_prompt_by_index(i),
                        super::NativeQueueAction::Remove => self.delete_queued_prompt(i),
                        super::NativeQueueAction::Steer => self.steer_queued_prompt(i),
                    };
                }
            }
            NativeInput::AttachFiles(paths) => {
                for path in paths {
                    let path = match super::tool_timeline::cache_attachment(&path) {
                        Ok(path) => path,
                        Err(error) => {
                            self.record_error(format!("Attach {}: {error}", path.display()));
                            continue;
                        }
                    };
                    let image = super::PromptAttachment::new(path);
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
                        .extend(paths.into_iter().map(super::PromptAttachment::new));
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
            NativeInput::Threads => self.open_resume_palette().await,
            NativeInput::CloseModels
                if self.show_palette && self.palette_source_filter.as_deref() == Some("models") =>
            {
                self.show_palette = false
            }
            NativeInput::Models => match self.providers_list().await {
                Ok(providers) => {
                    self.palette_query.clear();
                    self.palette_source_filter = Some("models".into());
                    self.palette_entries = collect_entries(&[model_source(&providers)]);
                    self.palette_state
                        .select((!self.palette_entries.is_empty()).then_some(0));
                    self.show_palette = true;
                }
                Err(error) => self.record_error(format!("Could not load models: {error}")),
            },
            NativeInput::Commands => self.open_palette().await,
            NativeInput::Filter(source) if self.show_palette => {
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
                    self.show_palette = false;
                    self.execute_palette_action(action).await;
                }
            }
            _ => {}
        }
    }

    fn move_palette_selection(&mut self, delta: isize) {
        let count = self.palette_matches().len();
        if count == 0 {
            self.palette_state.select(None);
            return;
        }
        let current = self.palette_state.selected().unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(count as isize) as usize;
        self.palette_state.select(Some(next));
    }

    fn clamp_palette_selection(&mut self) {
        let count = self.palette_matches().len();
        if count == 0 {
            self.palette_state.select(None);
        } else {
            let selected = self.palette_state.selected().unwrap_or(0).min(count - 1);
            self.palette_state.select(Some(selected));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_open_and_close_keys_are_modal_safe() {
        assert!(is_palette_open_key(crossterm::event::KeyEvent::new(
            KeyCode::Char('k'),
            KeyModifiers::CONTROL,
        )));
        assert!(!is_palette_open_key(crossterm::event::KeyEvent::new(
            KeyCode::Char('k'),
            KeyModifiers::NONE,
        )));
        assert!(is_palette_close_key(crossterm::event::KeyEvent::new(
            KeyCode::Esc,
            KeyModifiers::NONE,
        )));
    }
}
