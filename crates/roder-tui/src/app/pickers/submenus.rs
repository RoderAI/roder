use super::super::*;

/// Identifies a row across list reloads.
fn menu_item_key(item: &ProviderMenuItem) -> String {
    match item {
        ProviderMenuItem::Model(option) => format!(
            "{}/{}/{:?}/{:?}",
            option.provider_id, option.model_id, option.routing_option_id, option.default_reasoning
        ),
        ProviderMenuItem::Provider(choice) => choice.provider_id.clone(),
        _ => item.label(),
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    fn current_models_menu_items(&self) -> Vec<ProviderMenuItem> {
        models_menu_items(
            &self.model_options,
            &self.provider_choices,
            Some(self.provider.as_str()),
            self.agent_backend,
            &self.available_agent_backends,
        )
    }

    /// Apply a list that arrived while the menu is open, keeping the user's
    /// filter and highlighted row.
    pub(in crate::app) fn refresh_provider_popup(&mut self, list: &ProvidersListResult) {
        let first_load = self.provider_choices.is_empty() && self.provider_menu_filter.is_empty();
        self.apply_provider_list(list);
        let items = match self.provider_popup_screen {
            ProviderPopupScreen::Models if first_load => return self.open_models_submenu(),
            ProviderPopupScreen::Providers if first_load => return self.open_providers_submenu(),
            ProviderPopupScreen::Models => self.current_models_menu_items(),
            ProviderPopupScreen::Providers => providers_menu_items(&self.provider_choices),
            _ => return,
        };
        let highlighted = self.provider_state.selected().and_then(|index| {
            self.filtered_provider_menu_items()
                .get(index)
                .map(menu_item_key)
        });
        self.provider_menu_items = items;
        let position = highlighted.and_then(|key| {
            self.filtered_provider_menu_items()
                .iter()
                .position(|item| menu_item_key(item) == key)
        });
        match position {
            Some(index) => self.select_provider_menu_index(Some(index)),
            None => self.clamp_provider_menu_selection(),
        }
    }

    pub(in crate::app) fn open_models_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Models;
        self.provider_menu_filter.clear();
        self.provider_menu_items = self.current_models_menu_items();
        let selected = self
            .provider_menu_items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderMenuItem::Model(option)
                        if option.provider_id == self.provider && option.model_id == self.model
                            && (!crate::palette::sources::astra_preset(&self.provider, &self.model, Some(&self.reasoning_effort))
                                || option.default_reasoning.as_deref() == Some(roder_api::REASONING_PERSISTENT))
                )
            })
            .or_else(|| first_selectable_provider_menu_index(&self.provider_menu_items));
        self.select_provider_menu_index(selected);
    }

    pub(in crate::app) fn open_providers_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Providers;
        self.provider_menu_filter.clear();
        self.provider_menu_items = providers_menu_items(&self.provider_choices);
        let selected = self
            .provider_choices
            .iter()
            .position(|provider| provider.provider_id == self.provider)
            .unwrap_or(0);
        if self.provider_menu_items.is_empty() {
            self.select_provider_menu_index(None);
        } else {
            self.select_provider_menu_index(Some(selected));
        }
    }

    pub(in crate::app) fn open_settings_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Settings;
        self.provider_menu_filter.clear();
        self.provider_menu_items = self.settings_items();
        let selected = self
            .provider_menu_items
            .iter()
            .position(|item| matches!(item, ProviderMenuItem::DefaultMode(mode) if *mode == self.policy_mode))
            .unwrap_or(0);
        self.select_provider_menu_index(Some(selected));
    }

    pub(in crate::app) fn settings_items(&self) -> Vec<ProviderMenuItem> {
        let mut items = settings_menu_items(
            self.timeline_settings,
            self.search_index_enabled,
            &self.command_shell,
            self.file_backed_dynamic_context,
        );
        if self.flash {
            items.retain(|item| {
                !matches!(
                    item,
                    ProviderMenuItem::DefaultMode(_) | ProviderMenuItem::StreamAnimationSettings(_)
                )
            });
        }
        items.insert(
            items.len().saturating_sub(1),
            ProviderMenuItem::ContextWindowSettings(self.context_settings.saved),
        );
        items
    }

    pub(in crate::app) fn open_stream_animation_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::StreamAnimation;
        self.provider_menu_filter.clear();
        self.provider_menu_items = StreamAnimation::ALL
            .into_iter()
            .map(ProviderMenuItem::StreamAnimation)
            .chain(std::iter::once(ProviderMenuItem::Back))
            .collect();
        let current = self.timeline_settings.stream_animation;
        self.select_provider_menu_index(
            StreamAnimation::ALL
                .iter()
                .position(|animation| *animation == current),
        );
    }

    pub(in crate::app) async fn open_runners_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Runners;
        self.provider_menu_filter.clear();
        match self.runners_list().await {
            Ok(runners) => {
                self.provider_menu_items = runner_menu_items(&runners);
                self.select_provider_menu_index(Some(0));
            }
            Err(err) => {
                self.provider_menu_items = vec![ProviderMenuItem::Back];
                self.provider_state.select(Some(0));
                self.record_error(format!("runners/list failed: {err}"));
            }
        }
        self.show_provider_popup = true;
    }

    pub(in crate::app) fn open_spinner_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Spinner;
        self.provider_menu_filter.clear();
        self.provider_menu_items = WorkingSpinner::all()
            .iter()
            .copied()
            .map(ProviderMenuItem::Spinner)
            .chain(std::iter::once(ProviderMenuItem::Back))
            .collect();
        let selected = WorkingSpinner::all()
            .iter()
            .position(|spinner| *spinner == self.working_spinner)
            .unwrap_or(0);
        self.select_provider_menu_index(Some(selected));
    }

    pub(in crate::app) fn open_web_search_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::WebSearch;
        self.provider_menu_filter.clear();
        let mut items: Vec<ProviderMenuItem> = vec![ProviderMenuItem::Section(
            "Hosted (OpenAI/Codex)".to_string(),
        )];
        items.extend(
            [
                HostedWebSearchMode::Cached,
                HostedWebSearchMode::Live,
                HostedWebSearchMode::Disabled,
            ]
            .into_iter()
            .map(ProviderMenuItem::WebSearchMode),
        );
        // The app-server lists only the providers its build includes.
        let providers = self.web_search_providers.clone();
        if !providers.is_empty() {
            items.push(ProviderMenuItem::Section("External providers".to_string()));
            items.extend(
                providers
                    .into_iter()
                    .map(ProviderMenuItem::WebSearchProvider),
            );
        }
        items.push(ProviderMenuItem::Back);
        self.provider_menu_items = items;
        let selected = self
            .provider_menu_items
            .iter()
            .position(|item| match item {
                ProviderMenuItem::WebSearchProvider(status) => status.active,
                ProviderMenuItem::WebSearchMode(mode) => {
                    self.web_search_external_provider.is_none() && *mode == self.web_search_mode
                }
                _ => false,
            })
            .or_else(|| first_selectable_provider_menu_index(&self.provider_menu_items))
            .unwrap_or(0);
        self.select_provider_menu_index(Some(selected));
    }

    pub(in crate::app) async fn open_voice_models_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::VoiceModels;
        self.provider_menu_filter.clear();
        match self.speech_providers_list().await {
            Ok(providers) => {
                self.provider_menu_items = voice_model_menu_items(&providers);
                let selected = self
                    .provider_menu_items
                    .iter()
                    .position(|item| {
                        matches!(
                            item,
                            ProviderMenuItem::VoiceModel(choice)
                                if self.voice.provider() == Some(choice.provider_id.as_str())
                                    && self.voice.model() == Some(choice.model_id.as_str())
                        )
                    })
                    .or_else(|| first_selectable_provider_menu_index(&self.provider_menu_items));
                self.provider_state.select(selected);
            }
            Err(err) => {
                self.provider_menu_items = vec![ProviderMenuItem::Back];
                self.provider_state.select(Some(0));
                self.record_error(format!("speech/providers/list failed: {err}"));
            }
        }
        self.show_provider_popup = true;
    }

    pub(in crate::app) fn open_shell_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Shell;
        self.provider_menu_filter.clear();
        self.provider_menu_items = self
            .command_shell_options
            .iter()
            .cloned()
            .map(ProviderMenuItem::ShellChoice)
            .chain(std::iter::once(ProviderMenuItem::Back))
            .collect();
        let selected = self
            .provider_menu_items
            .iter()
            .position(|item| matches!(item, ProviderMenuItem::ShellChoice(shell) if shell == &self.command_shell))
            .unwrap_or(0);
        self.provider_state.select(Some(selected));
    }

    pub(in crate::app) async fn open_resume_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Resume;
        self.provider_menu_filter.clear();
        match thread_resume::threads_list(&self.client, self.project_cwd()).await {
            Ok(threads) => {
                self.provider_menu_items = threads
                    .into_iter()
                    .map(Box::new)
                    .map(ProviderMenuItem::Thread)
                    .chain(std::iter::once(ProviderMenuItem::Back))
                    .collect();
                let selected = self
                    .provider_menu_items
                    .iter()
                    .position(|item| {
                        matches!(item, ProviderMenuItem::Thread(thread) if thread.id == self.thread_id)
                    })
                    .unwrap_or(0);
                self.provider_state.select(Some(selected));
            }
            Err(err) => {
                self.provider_menu_items = vec![ProviderMenuItem::Back];
                self.provider_state.select(Some(0));
                self.record_error(format!("thread/list failed: {err}"));
            }
        }
        self.show_provider_popup = true;
    }

    pub(in crate::app) fn open_themes_submenu(&mut self) {
        // Snapshot the current theme so we can revert on Esc / Back. Only
        // snapshot when arriving from a non-Themes screen — re-entering
        // shouldn't clobber the original baseline.
        if self.provider_popup_screen != ProviderPopupScreen::Themes {
            self.theme_preview_baseline = Some((self.theme, self.active_theme_id.clone()));
        }
        self.provider_popup_screen = ProviderPopupScreen::Themes;
        self.provider_menu_filter.clear();
        let directories = self.project.theme_directories();
        let entries = crate::theme::discover_themes(&directories);
        self.provider_menu_items = entries
            .iter()
            .map(|e| ProviderMenuItem::Theme(e.id.clone()))
            .chain(std::iter::once(ProviderMenuItem::Back))
            .collect();
        let selected = self
            .active_theme_id
            .as_deref()
            .and_then(|active| entries.iter().position(|e| e.id == active))
            .unwrap_or(0);
        if self.provider_menu_items.is_empty() {
            self.provider_state.select(None);
        } else {
            self.provider_state.select(Some(selected));
        }
        // Apply the initial highlight immediately so the user lands on a
        // surface that matches what their Enter would commit.
        self.preview_highlighted_theme();
    }

    pub(in crate::app) fn open_marketplaces_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::Marketplaces;
        self.provider_menu_filter.clear();
        self.provider_menu_items = vec![
            ProviderMenuItem::PluginBrowser,
            ProviderMenuItem::MarketplaceInstallDefault {
                selection: "all",
                label: "Install all default marketplaces",
            },
            ProviderMenuItem::MarketplaceInstallDefault {
                selection: "anthropic",
                label: "Install Claude default marketplace",
            },
            ProviderMenuItem::MarketplaceInstallDefault {
                selection: "cursor",
                label: "Install Cursor default marketplace",
            },
            ProviderMenuItem::MarketplaceInstallDefault {
                selection: "codex",
                label: "Install Codex default marketplace",
            },
            ProviderMenuItem::Section("Default marketplace metadata".to_string()),
            ProviderMenuItem::MarketplaceDefault {
                id: "claude-plugins-official",
                kind: "Claude",
                label: "Anthropic Claude Plugins Official",
            },
            ProviderMenuItem::MarketplaceDefault {
                id: "cursor-plugins",
                kind: "Cursor",
                label: "Cursor Marketplace",
            },
            ProviderMenuItem::MarketplaceDefault {
                id: "codex-plugins",
                kind: "Codex",
                label: "Codex Plugins",
            },
            ProviderMenuItem::Back,
        ];
        self.provider_state
            .select(first_selectable_provider_menu_index(
                &self.provider_menu_items,
            ));
    }

    pub(in crate::app) fn open_models_menu(&mut self) {
        self.open_provider_popup();
        self.open_models_submenu();
    }

    /// Change the effort of the model in use, without choosing the model again.
    pub(in crate::app) async fn open_current_reasoning_menu(&mut self) {
        // Auto picks the model for each request, so there is no fixed list of
        // efforts. Choosing one means choosing a model first.
        if self.native_models.has_route() {
            self.open_models_menu();
            return;
        }
        let mut current = self.current_model_with_efforts();
        if current.is_none() {
            // The list is only loaded once a menu needs it.
            match self.providers_list().await {
                Ok(list) => self.apply_provider_list(&list),
                Err(err) => {
                    self.record_error(format!("providers/list failed: {err}"));
                    return;
                }
            }
            current = self.current_model_with_efforts();
        }
        if let Some(option) = current {
            self.pending_api_key = None;
            self.open_reasoning_submenu(option);
        } else {
            self.timeline
                .push_terminal_notice(format!("{} has no reasoning effort to choose.", self.model));
        }
    }

    fn current_model_with_efforts(&self) -> Option<ProviderOption> {
        self.model_options
            .iter()
            .find(|option| {
                option.routing_option_id.is_none()
                    && option.provider_id == self.provider
                    && option.model_id == self.model
                    && !option.reasoning_options.is_empty()
            })
            .cloned()
    }

    pub(in crate::app) fn open_reasoning_submenu(&mut self, option: ProviderOption) {
        self.provider_popup_screen = ProviderPopupScreen::Reasoning;
        self.provider_menu_filter.clear();
        self.pending_reasoning_model = Some(option.clone());
        self.provider_menu_items = option
            .reasoning_options
            .iter()
            .map(|reasoning| {
                ProviderMenuItem::Reasoning(ReasoningOptionChoice {
                    provider_id: option.provider_id.clone(),
                    model_id: option.model_id.clone(),
                    effort: reasoning.effort.clone(),
                    description: reasoning.description.clone(),
                })
            })
            .chain(std::iter::once(ProviderMenuItem::Back))
            .collect();
        let selected = option
            .reasoning_options
            .iter()
            .position(|reasoning| reasoning.effort == self.reasoning_effort)
            .or_else(|| {
                option.default_reasoning.as_ref().and_then(|default| {
                    option
                        .reasoning_options
                        .iter()
                        .position(|reasoning| &reasoning.effort == default)
                })
            })
            .unwrap_or(0);
        self.select_provider_menu_index(Some(selected));
        self.show_provider_popup = true;
    }
}
