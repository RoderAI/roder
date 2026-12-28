mod actions;
mod api_key;
mod auth;
mod mcp;
mod menu_items;
mod settings;
mod submenus;
mod types;

pub(in crate::app) use api_key::*;
pub(in crate::app) use mcp::*;
pub(in crate::app) use menu_items::*;
pub(in crate::app) use types::*;

use roder_api::mcp_servers::McpServerStatus;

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
            ProviderPopupScreen::ApiKey => format!(
                " {} API key (Enter save, Esc back) ",
                self.pending_api_key
                    .as_ref()
                    .map_or_else(|| "Provider".to_string(), ApiKeyTarget::name)
            ),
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
            ProviderPopupScreen::ContextWindow => " Context window ".to_string(),
            ProviderPopupScreen::Runners => " Runners (Enter select, Esc back) ".to_string(),
            ProviderPopupScreen::Spinner => {
                " Working spinner (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::StreamAnimation => {
                " Text animation (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::AgentBackends => {
                " Agent backend (Enter restarts Roder, Esc back) ".to_string()
            }
            ProviderPopupScreen::WebSearch => {
                " Web search provider (Enter select, Ctrl+O get key, Esc back) ".to_string()
            }
            ProviderPopupScreen::VoiceModels => {
                " Voice model (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::Shell => {
                " Shell command shell (Enter select, Esc back) ".to_string()
            }
            ProviderPopupScreen::Resume => " Resume thread (Enter select, Esc back) ".to_string(),
            ProviderPopupScreen::Themes => " Themes (Enter select, Esc back) ".to_string(),
            ProviderPopupScreen::McpServers | ProviderPopupScreen::McpServer => {
                self.mcp_screen_title()
            }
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
        let items: Vec<ListItem> = if visible_items.is_empty() {
            vec![ListItem::new(Line::from(Span::styled(
                "No matches",
                self.theme.muted(),
            )))]
        } else {
            visible_items
                .iter()
                .map(|item| {
                    let marker = match item {
                        ProviderMenuItem::Section(_) | ProviderMenuItem::McpNote(_) => "  ",
                        ProviderMenuItem::McpServer(server)
                            if server.status == McpServerStatus::Connected =>
                        {
                            "✓ "
                        }
                        ProviderMenuItem::Provider(provider) if provider.authenticated => "✓ ",
                        ProviderMenuItem::DefaultMode(mode) if *mode == self.policy_mode => "✓ ",
                        ProviderMenuItem::Spinner(spinner) if *spinner == self.working_spinner => {
                            "✓ "
                        }
                        ProviderMenuItem::StreamAnimation(animation)
                            if *animation == self.timeline_settings.stream_animation =>
                        {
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
                        | ProviderMenuItem::StreamAnimationSettings(_)
                        | ProviderMenuItem::ContextWindowSettings(_)
                        | ProviderMenuItem::ThemesSettings
                        | ProviderMenuItem::MarketplacesSettings
                        | ProviderMenuItem::McpServers
                        | ProviderMenuItem::McpServer(_)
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
                    self.api_key_input_line()
                } else {
                    provider_search_line(&self.provider_menu_filter, self.theme)
                },
            )
            .style(self.theme.dialog_surface()),
            chunks[0],
        );
        let count = visible_items.len();
        f.render_stateful_widget(menu, chunks[1], &mut self.provider_state);
        self.render_stream_preview(f, chunks[1], count);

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
        mouse.list(
            chunks[1],
            MenuList::Provider,
            self.provider_state.offset(),
            count,
            |_| 1,
        );
    }

    /// Stream a sample in the highlighted animation beneath the list.
    fn render_stream_preview(&mut self, f: &mut Frame<'_>, menu: Rect, rows: usize) {
        let highlighted = self
            .provider_state
            .selected()
            .and_then(|index| self.filtered_provider_menu_items().get(index).cloned());
        let (ProviderPopupScreen::StreamAnimation, Some(ProviderMenuItem::StreamAnimation(shown))) =
            (self.provider_popup_screen, highlighted)
        else {
            self.stream_preview = None;
            return;
        };
        let started = match self.stream_preview {
            Some((animation, started)) if animation == shown => started,
            _ => Instant::now(),
        };
        self.stream_preview = Some((shown, started));
        let used = rows as u16 + 1;
        if menu.height <= used || menu.width <= 6 {
            return;
        }
        let area = Rect::new(
            menu.x + 4,
            menu.y + used,
            menu.width - 6,
            menu.height - used,
        );
        let seconds = started.elapsed().as_secs_f32();
        stream_animation::paint_preview(f.buffer_mut(), area, shown, self.theme, seconds);
    }

    /// Show the menu at once. Its first screen needs no model list, so that
    /// loads in the background for the screens that do.
    pub(in crate::app) fn open_provider_popup(&mut self) {
        self.pending_reasoning_model = None;
        self.pending_api_key = None;
        self.provider_menu_items = main_provider_menu_items();
        self.provider_popup_screen = ProviderPopupScreen::Main;
        self.provider_menu_filter.clear();
        let selected = (!self.provider_menu_items.is_empty()).then_some(0);
        self.select_provider_menu_index(selected);
        self.show_provider_popup = true;
        self.request_model_catalog();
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
            self.close_api_key_prompt();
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
        if self.provider_popup_screen == ProviderPopupScreen::StreamAnimation {
            self.open_settings_submenu();
            self.provider_state.select(
                self.provider_menu_items
                    .iter()
                    .position(|item| matches!(item, ProviderMenuItem::StreamAnimationSettings(_)))
                    .or(Some(0)),
            );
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
        if matches!(
            self.provider_popup_screen,
            ProviderPopupScreen::McpServers | ProviderPopupScreen::McpServer
        ) {
            self.leave_mcp_screen();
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
        // The key screen's input is the key itself, not a filter.
        if self.provider_popup_screen == ProviderPopupScreen::ApiKey {
            return self.provider_menu_items.clone();
        }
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
