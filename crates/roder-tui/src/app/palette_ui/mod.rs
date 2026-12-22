mod accounts;
mod actions;
mod native_commands;
mod native_models;
mod switcher;
pub(super) use switcher::ThreadSwitcher;
mod terminal_models;
mod workers;
pub(super) use native_models::NativeModelPicker;

use super::mouse_layer::{Dismiss, MenuList, MouseAction, MouseLayer};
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
use crate::theme::discover_themes;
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
    pub(super) fn close_palette(&mut self) {
        self.switcher.cancel();
        self.show_palette = false;
        self.native_models.query_selected = false;
        self.native_models.picker = None;
        self.native_models.preview = None;
    }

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
        self.native_models.picker = None;
        self.native_models.preview = None;
        self.refresh_command_catalog().await;

        let mut threads = match threads_list(&self.client, self.project_cwd()).await {
            Ok(threads) => threads,
            Err(err) => {
                self.push_event(format!("thread/list unavailable: {err}"));
                Vec::new()
            }
        };
        if let Some(active) = threads.iter_mut().find(|t| t.id == self.thread_id) {
            if active.message_count.unwrap_or_default() == 0 {
                active.message_count = self.thread_message_count.try_into().ok();
            }
            if let Some(prompt) = &self.last_user_prompt
                && active.name.as_deref() == Some(&active.preview)
            {
                active.preview = truncate(&prompt.message, 120);
            }
        }
        let agents = match self.agents_list().await {
            Ok(agents) => agents,
            Err(err) => {
                self.push_event(format!("agents/list unavailable: {err}"));
                AgentsListResult { agents: Vec::new() }
            }
        };
        let providers = match self.providers_list().await {
            Ok(providers) => {
                self.model_options = provider_options_from_list(&providers);
                self.provider_choices = provider_choices_from_list(&providers);
                Some(providers)
            }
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
        if self.palette_source_enabled("files")
            && let Some(root) = self.project.local_dir()
        {
            sources.push(file_source(&root));
        }
        if !self.flash && self.palette_source_enabled("modes") {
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
            let entries = discover_themes(&self.project.theme_directories());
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

    pub(super) async fn handle_palette_key(
        &mut self,
        key: crossterm::event::KeyEvent,
        host: Option<&mut NativeSurface>,
    ) {
        match key.code {
            _ if is_palette_close_key(key) => {
                self.close_palette();
            }
            KeyCode::Char('p')
                if self.palette_source_filter.as_deref() == Some("projects")
                    && key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.toggle_thread_pin();
            }
            KeyCode::Tab if self.palette_source_filter.as_deref() == Some("projects") => {}
            KeyCode::Enter if self.switcher.loading() => {}
            KeyCode::Char('r')
                if self.palette_source_filter.as_deref() == Some("workers")
                    && key.modifiers.contains(KeyModifiers::CONTROL) =>
            {
                self.open_project_dashboard().await;
            }
            KeyCode::Char(_) | KeyCode::Backspace
                if self.native_models.picker == Some("effort") => {}
            KeyCode::Up => {
                self.move_palette_selection(-1);
            }
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_palette_selection(-1);
            }
            KeyCode::Down => {
                self.move_palette_selection(1);
            }
            KeyCode::Left | KeyCode::Right
                if self.native_models.picker == Some("models") && host.is_none() =>
            {
                self.cycle_model_effort(key.code == KeyCode::Right);
            }
            KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.move_palette_selection(1);
            }
            KeyCode::Tab if self.native_models.picker.is_none() => {
                self.palette_source_filter = cycle_source_filter(
                    self.palette_source_filter.as_deref(),
                    &self.palette_entries,
                );
                self.clamp_palette_selection();
            }
            KeyCode::Enter => {
                self.execute_selected_palette_action(host).await;
            }
            KeyCode::Delete if self.native_models.query_selected => {
                self.replace_selected_query();
                self.focus_palette_query();
            }
            KeyCode::Backspace => {
                if !self.replace_selected_query() {
                    self.palette_query.pop();
                }
                self.focus_palette_query();
            }
            KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.replace_selected_query();
                self.palette_query.push(c);
                self.focus_palette_query();
            }
            _ => {}
        }
    }

    pub(super) fn render_palette_popup(
        &mut self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        let matches = self.palette_matches();
        // Threads put their subtitle on a second line.
        let threads = self.palette_source_filter.as_deref() == Some("projects");
        let heights = matches
            .iter()
            .map(|matched| 1 + u16::from(threads && matched.entry.item.subtitle.is_some()))
            .collect::<Vec<_>>();
        let filter = if self.switcher.loading() {
            Some("loading threads")
        } else {
            self.palette_source_filter.as_deref()
        };
        let mut list = palette_list(&matches, &self.palette_query, filter, self.theme.palette());
        let selected = self
            .palette_state
            .selected()
            .unwrap_or(0)
            .min(matches.len().saturating_sub(1));
        if self.native_models.picker == Some("models") {
            list = list.block(self.model_search_block(matches.get(selected)));
        }
        if matches.is_empty() {
            self.palette_state.select(None);
        } else {
            self.palette_state.select(Some(selected));
        }
        let palette_area = centered_rect(area, area.width.min(86), area.height.min(18));
        f.render_widget(Clear, palette_area);
        f.render_stateful_widget(list, palette_area, &mut self.palette_state);

        mouse.modal(
            f,
            palette_area,
            self.theme,
            "palette",
            Dismiss::Outside(MouseAction::key(KeyCode::Esc)),
        );
        let title = Rect {
            height: 1,
            ..palette_area
        };
        mouse.keys(
            f.buffer_mut(),
            title,
            &[
                ("Enter switch", KeyCode::Enter),
                ("Enter open", KeyCode::Enter),
            ],
        );
        mouse.label(f.buffer_mut(), title, "Ctrl+P pin", MouseAction::ctrl('p'));
        mouse.label(
            f.buffer_mut(),
            title,
            "Ctrl+R refresh",
            MouseAction::ctrl('r'),
        );
        mouse.list(
            Block::bordered().inner(palette_area),
            MenuList::Palette,
            self.palette_state.offset(),
            heights.len(),
            |index| heights[index],
        );
    }

    pub(super) fn palette_matches(&self) -> Vec<PaletteMatch<'_>> {
        if self.native_models.picker == Some("models") && self.palette_query.trim().is_empty() {
            return self.recent_model_matches();
        }
        if self.palette_source_filter.as_deref() == Some("models")
            && !self.palette_query.trim().is_empty()
        {
            return crate::palette::index::search_models(
                &self.palette_entries,
                &self.palette_query,
            );
        }
        // Preserve provider effort order and workspace groups in the thread list.
        if self.native_models.picker == Some("effort")
            || (matches!(
                self.palette_source_filter.as_deref(),
                Some("threads" | "accounts" | "workers" | "projects")
            ) && self.palette_query.trim().is_empty())
        {
            return self
                .palette_entries
                .iter()
                .filter(|entry| Some(&entry.source_id) == self.palette_source_filter.as_ref())
                .map(|entry| PaletteMatch { entry, score: 0 })
                .collect();
        }
        search_palette(
            &self.palette_entries,
            &self.palette_query,
            self.palette_source_filter.as_deref(),
        )
    }

    pub(super) fn select_palette_row(&mut self, index: usize) {
        if self.palette_state.selected() != Some(index) {
            self.native_models.effort_override = None;
            self.palette_state.select(Some(index));
        }
    }

    fn move_palette_selection(&mut self, delta: isize) {
        self.native_models.effort_override = None;
        let count = self.palette_matches().len();
        if count == 0 {
            self.palette_state.select(None);
            return;
        }
        let current = self.palette_state.selected().unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(count as isize) as usize;
        self.palette_state.select(Some(next));
    }

    pub(super) fn paste_palette_query(&mut self, text: &str) {
        if self.native_models.picker != Some("effort") {
            self.replace_selected_query();
            self.palette_query
                .push_str(&text.replace(['\r', '\n', '\t'], " "));
            self.focus_palette_query();
        }
    }

    fn replace_selected_query(&mut self) -> bool {
        let selected = std::mem::take(&mut self.native_models.query_selected);
        if selected {
            self.palette_query.clear();
        }
        selected
    }

    fn focus_palette_query(&mut self) {
        self.native_models.effort_override = None;
        if self.native_models.picker.is_some() && self.palette_query.is_empty() {
            self.focus_current_option();
        } else {
            self.palette_state.select(Some(0));
            self.clamp_palette_selection();
        }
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
