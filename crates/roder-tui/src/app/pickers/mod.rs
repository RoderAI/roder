mod actions;
mod auth;
mod menu_items;
mod settings;
mod submenus;
mod types;

pub(in crate::app) use menu_items::*;
pub(in crate::app) use types::*;

use super::mouse_layer::{Dismiss, MenuList, MouseAction, MouseLayer};
use super::*;

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) fn provider_popup_title(&self) -> String {
        match self.provider_popup_screen {
            ProviderPopupScreen::Main => " Menu (Enter select, Esc close) ".to_string(),
            ProviderPopupScreen::Providers => {
                let selected_provider = self
                    .provider_state
                    .selected()
                    .and_then(|idx| self.filtered_provider_menu_items().get(idx).cloned())
                    .and_then(|item| match item {
                        ProviderMenuItem::Provider(p) => Some(p),
                        _ => None,
                    });

                let reset_action = if let Some(provider) = selected_provider {
                    if provider.authenticated {
                        if provider.auth_type == ProviderAuthType::OAuth {
                            "sign out"
                        } else {
                            "clear"
                        }
                    } else {
                        "reset"
                    }
                } else {
                    "reset"
                };

                if self.provider_menu_filter.is_empty() {
                    format!(
                        " Providers (Enter select, Delete {}, Esc back) ",
                        reset_action
                    )
                } else {
                    format!(
                        " Providers (Enter select, Ctrl-R {}, Esc back) ",
                        reset_action
                    )
                }
            }
            ProviderPopupScreen::ApiKey => " Paste API key (Enter save, Esc back) ".to_string(),
            ProviderPopupScreen::Models => {
                if model_picker_hides_unconfigured(
                    &self.model_options,
                    Some(self.provider.as_str()),
                ) {
                    " Configured models (Enter select, Esc back) ".to_string()
                } else {
                    " Models by provider (Enter select, Esc back) ".to_string()
                }
            }
            ProviderPopupScreen::Reasoning => {
                " Reasoning effort (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::Settings => " Settings (Enter select, Esc back) ".to_string(),
            ProviderPopupScreen::ContextWindow => " GPT/Codex context window ".to_string(),
            ProviderPopupScreen::Runners => " Runners (Enter select, Esc back) ".to_string(),
            ProviderPopupScreen::Spinner => {
                " Working spinner (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::AgentBackends => {
                " Agent backend (Enter restarts Roder, Esc back) ".to_string()
            }
            ProviderPopupScreen::WebSearch => {
                " Web search provider (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::VoiceModels => {
                " Voice model (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::Shell => {
                " Shell command shell (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::Resume => " Resume thread (Enter select, Esc back) ".to_string(),
            ProviderPopupScreen::Themes => " Themes (Enter select, Esc back) ".to_string(),
            ProviderPopupScreen::Marketplaces => {
                " Plugin marketplaces (Enter select, Esc back) ".to_string()
            }
        }
    }

    pub(in crate::app) fn render_provider_popup(
        &mut self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        if self.provider_popup_screen == ProviderPopupScreen::ContextWindow {
            self.render_context_settings(f, area, mouse);
            return;
        }
        let menu_area = centered_rect(area, area.width.min(72), area.height.min(16));
        let visible_items = self.filtered_provider_menu_items();
        let items: Vec<ListItem> = if self.provider_popup_screen == ProviderPopupScreen::ApiKey {
            provider_api_key_items(
                self.pending_api_key_provider.as_ref(),
                &self.provider_menu_filter,
                self.theme,
            )
        } else if visible_items.is_empty() {
            vec![ListItem::new(Line::from(Span::styled(
                "No matches",
                self.theme.muted(),
            )))]
        } else {
            visible_items
                .iter()
                .map(|item| {
                    let marker = match item {
                        ProviderMenuItem::Section(_) => "  ",
                        ProviderMenuItem::Provider(provider) if provider.authenticated => "✓ ",
                        ProviderMenuItem::DefaultMode(mode) if *mode == self.policy_mode => "✓ ",
                        ProviderMenuItem::Spinner(spinner) if *spinner == self.working_spinner => {
                            "✓ "
                        }
                        ProviderMenuItem::WebSearchMode(mode)
                            if *mode == self.web_search_mode
                                && self.web_search_external_provider.is_none() =>
                        {
                            "✓ "
                        }
                        ProviderMenuItem::WebSearchProvider(status) if status.active => "✓ ",
                        ProviderMenuItem::VoiceModel(choice)
                            if self.voice.provider() == Some(choice.provider_id.as_str())
                                && self.voice.model() == Some(choice.model_id.as_str()) =>
                        {
                            "✓ "
                        }
                        ProviderMenuItem::ShellChoice(shell) if shell == &self.command_shell => {
                            "✓ "
                        }
                        ProviderMenuItem::FileBackedDynamicContextToggle(true) => "✓ ",
                        ProviderMenuItem::MessageFoldingToggle(true) => "✓ ",
                        ProviderMenuItem::Thread(thread) if thread.id == self.thread_id => "✓ ",
                        ProviderMenuItem::Theme(id)
                            if self.active_theme_id.as_deref() == Some(id.as_str()) =>
                        {
                            "✓ "
                        }
                        ProviderMenuItem::Model(option) if !option.reasoning_options.is_empty() => {
                            "› "
                        }
                        ProviderMenuItem::Models
                        | ProviderMenuItem::Providers
                        | ProviderMenuItem::AgentBackends
                        | ProviderMenuItem::SwitchBackend(_)
                        | ProviderMenuItem::Settings
                        | ProviderMenuItem::RunnerSettings
                        | ProviderMenuItem::SpinnerSettings
                        | ProviderMenuItem::WebSearchSettings
                        | ProviderMenuItem::VoiceModelSettings
                        | ProviderMenuItem::ShellSettings(_)
                        | ProviderMenuItem::ContextWindowSettings(_)
                        | ProviderMenuItem::ThemesSettings
                        | ProviderMenuItem::MarketplacesSettings
                        | ProviderMenuItem::PluginBrowser
                        | ProviderMenuItem::ResumeThreads
                        | ProviderMenuItem::Reasoning(_) => "› ",
                        ProviderMenuItem::Back => "‹ ",
                        _ => "• ",
                    };
                    let label_style = provider_menu_item_label_style(item, self.theme);
                    ListItem::new(Line::from(vec![
                        Span::styled(marker, provider_menu_item_marker_style(item, self.theme)),
                        Span::styled(provider_menu_item_render_label(item), label_style),
                    ]))
                })
                .collect()
        };
        let title = self.provider_popup_title();
        let borders = if self.theme.borders_visible {
            Borders::ALL
        } else {
            Borders::NONE
        };
        let block = Block::default()
            .borders(borders)
            .border_type(self.theme.border_type)
            .style(self.theme.dialog_surface())
            .border_style(self.theme.dialog())
            .title(Span::styled(&title, self.theme.accent()));
        let inner = block.inner(menu_area);
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Length(1), Constraint::Min(1)])
            .split(inner);
        let menu = List::new(items)
            .style(self.theme.dialog_surface())
            .highlight_style(self.theme.selected())
            .highlight_symbol("› ");
        f.render_widget(Clear, menu_area);
        f.render_widget(block, menu_area);
        f.render_widget(
            Paragraph::new(
                if self.provider_popup_screen == ProviderPopupScreen::ApiKey {
                    provider_api_key_input_line(&self.provider_menu_filter, self.theme)
                } else {
                    provider_search_line(&self.provider_menu_filter, self.theme)
                },
            )
            .style(self.theme.dialog_surface()),
            chunks[0],
        );
        let count = visible_items.len();
        f.render_stateful_widget(menu, chunks[1], &mut self.provider_state);

        let api_key = self.provider_popup_screen == ProviderPopupScreen::ApiKey;
        let dismiss = if api_key {
            Dismiss::Button(MouseAction::CloseMenu)
        } else {
            Dismiss::Outside(MouseAction::CloseMenu)
        };
        let id = format!("menu {:?}", self.provider_popup_screen);
        mouse.modal(f, menu_area, self.theme, id, dismiss);
        let title = Rect {
            height: 1,
            ..menu_area
        };
        mouse.keys(
            f.buffer_mut(),
            title,
            &[
                ("Enter select", KeyCode::Enter),
                ("Enter restarts Roder", KeyCode::Enter),
                ("Enter save", KeyCode::Enter),
                ("Delete", KeyCode::Delete),
                ("Esc back", KeyCode::Esc),
                ("Esc close", KeyCode::Esc),
            ],
        );
        mouse.label(f.buffer_mut(), title, "Ctrl-R", MouseAction::ctrl('r'));
        if api_key {
            mouse.label(
                f.buffer_mut(),
                chunks[1],
                "Ctrl+O open page",
                MouseAction::ctrl('o'),
            );
        } else {
            mouse.list(
                chunks[1],
                MenuList::Provider,
                self.provider_state.offset(),
                count,
                |_| 1,
            );
        }
    }

    pub(in crate::app) async fn open_provider_popup(&mut self) {
        match self.providers_list().await {
            Ok(list) => {
                self.apply_provider_list_defaults(&list);
                self.provider_choices = provider_choices_from_list(&list);
                self.model_options = provider_options_from_list(&list);
                self.model_context_window =
                    context_window_from_options(&self.model_options, &self.provider, &self.model)
                        .or_else(|| context_window_for_provider_model(&self.provider, &self.model));
                self.pending_reasoning_model = None;
                self.pending_api_key_provider = None;
                self.provider_menu_items = main_provider_menu_items();
                self.provider_popup_screen = ProviderPopupScreen::Main;
                self.provider_menu_filter.clear();
                if self.provider_menu_items.is_empty() {
                    self.provider_state.select(None);
                } else {
                    self.select_provider_menu_index(Some(0));
                }
                self.show_provider_popup = true;
            }
            Err(err) => {
                self.show_provider_popup = false;
                self.record_error(format!("providers/list failed: {err}"));
            }
        }
    }

    pub(in crate::app) fn close_or_back_provider_popup(&mut self) {
        if self.provider_popup_screen == ProviderPopupScreen::ContextWindow {
            self.open_settings_submenu();
            return;
        }
        if !self.provider_menu_filter.is_empty() {
            self.provider_menu_filter.clear();
            self.clamp_provider_menu_selection();
            self.preview_highlighted_theme();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::Reasoning {
            self.open_models_submenu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::ApiKey {
            self.pending_api_key_provider = None;
            self.open_providers_submenu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::Settings {
            self.open_main_provider_menu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::Runners {
            self.open_main_provider_menu();
            return;
        }
        if matches!(
            self.provider_popup_screen,
            ProviderPopupScreen::Spinner | ProviderPopupScreen::AgentBackends
        ) {
            self.open_main_provider_menu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::WebSearch {
            self.open_main_provider_menu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::VoiceModels {
            self.open_settings_submenu();
            self.provider_state.select(
                self.provider_menu_items
                    .iter()
                    .position(|item| matches!(item, ProviderMenuItem::VoiceModelSettings))
                    .or(Some(0)),
            );
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::Shell {
            self.open_settings_submenu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::Resume {
            self.open_main_provider_menu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::Themes {
            // Leaving the themes screen without committing — revert any live
            // preview before returning to the main menu.
            self.cancel_theme_preview();
            self.open_main_provider_menu();
            return;
        }
        if self.provider_popup_screen == ProviderPopupScreen::Marketplaces {
            self.open_main_provider_menu();
            return;
        }
        if self.provider_popup_screen != ProviderPopupScreen::Main {
            self.open_main_provider_menu();
        } else {
            self.show_provider_popup = false;
        }
    }

    pub(in crate::app) fn open_main_provider_menu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Main;
        self.provider_menu_items = main_provider_menu_items();
        self.select_provider_menu_index(Some(0));
    }

    pub(in crate::app) fn select_previous_provider_menu_item(&mut self) {
        self.select_provider_menu_item_delta(-1);
    }

    pub(in crate::app) fn select_next_provider_menu_item(&mut self) {
        self.select_provider_menu_item_delta(1);
    }

    pub(in crate::app) fn select_provider_menu_item_delta(&mut self, delta: isize) {
        let visible_items = self.filtered_provider_menu_items();
        if visible_items.is_empty() {
            self.provider_state.select(None);
            return;
        }
        let Some(mut i) = self.provider_state.selected() else {
            self.provider_state
                .select(first_selectable_provider_menu_index(&visible_items));
            self.preview_highlighted_theme();
            return;
        };
        i = i.min(visible_items.len() - 1);
        for _ in 0..visible_items.len() {
            i = if delta < 0 {
                if i == 0 {
                    visible_items.len() - 1
                } else {
                    i - 1
                }
            } else if i + 1 >= visible_items.len() {
                0
            } else {
                i + 1
            };
            if visible_items[i].is_selectable() {
                self.provider_state.select(Some(i));
                self.preview_highlighted_theme();
                return;
            }
        }
        self.provider_state.select(None);
    }

    pub(in crate::app) fn filtered_provider_menu_items(&self) -> Vec<ProviderMenuItem> {
        filter_provider_menu_items(&self.provider_menu_items, &self.provider_menu_filter)
    }

    pub(in crate::app) fn clamp_provider_menu_selection(&mut self) {
        let visible_items = self.filtered_provider_menu_items();
        if visible_items.is_empty() {
            self.provider_state.select(None);
            return;
        }
        let selected = self
            .provider_state
            .selected()
            .unwrap_or(0)
            .min(visible_items.len() - 1);
        if visible_items[selected].is_selectable() {
            self.provider_state.select(Some(selected));
        } else {
            self.provider_state
                .select(first_selectable_provider_menu_index(&visible_items));
        }
    }

    pub(in crate::app) fn select_provider_menu_index(&mut self, selected: Option<usize>) {
        self.provider_state = ListState::default();
        self.provider_state.select(selected);
    }
}
