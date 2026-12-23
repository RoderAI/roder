use super::super::*;

/// The API key to use with a chosen web search provider.
pub(in crate::app) enum WebSearchKey {
    Keep,
    Save(String),
    Environment,
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn set_web_search_mode(&mut self, mode: HostedWebSearchMode) {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("settings/set_web_search")),
                method: "settings/set_web_search".to_string(),
                params: Some(
                    serde_json::to_value(SettingsSetWebSearchParams {
                        mode,
                        external_provider: None,
                        external_api_key: None,
                        external_api_key_from_env: false,
                    })
                    .unwrap(),
                ),
            })
            .await;

        match decode_response::<SettingsSetWebSearchResult>(res) {
            Ok(result) => {
                self.apply_web_search_settings(&result.web_search);
                let label = web_search_mode_label(result.web_search.mode);
                self.timeline
                    .push_system(format!("web search provider set to {label}."));
                self.push_event(format!("web search provider selected: {label}"));
                self.show_provider_popup = false;
            }
            Err(err) => {
                self.record_error(format!("failed to set web search provider: {err}"));
                self.show_provider_popup = false;
            }
        }
    }

    /// Use an external provider and update its key. Returns false on error.
    pub(in crate::app) async fn set_web_search_external_provider(
        &mut self,
        provider: String,
        key: WebSearchKey,
    ) -> bool {
        let change = match &key {
            WebSearchKey::Keep => "",
            WebSearchKey::Save(_) => "Saved the API key. ",
            WebSearchKey::Environment => "Removed the saved API key. ",
        };
        let external_api_key_from_env = matches!(key, WebSearchKey::Environment);
        let external_api_key = match key {
            WebSearchKey::Save(key) => Some(key),
            WebSearchKey::Keep | WebSearchKey::Environment => None,
        };
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("settings/set_web_search")),
                method: "settings/set_web_search".to_string(),
                params: Some(
                    serde_json::to_value(SettingsSetWebSearchParams {
                        mode: self.web_search_mode,
                        external_provider: Some(provider.clone()),
                        external_api_key,
                        external_api_key_from_env,
                    })
                    .unwrap(),
                ),
            })
            .await;

        match decode_response::<SettingsSetWebSearchResult>(res) {
            Ok(result) => {
                self.apply_web_search_settings(&result.web_search);
                let name = web_search_provider_name(&provider);
                self.timeline
                    .push_system(format!("{change}Web search now uses {name}."));
                self.push_event(format!(
                    "web search provider selected: {provider} (external)"
                ));
                true
            }
            Err(err) => {
                self.record_error(format!("failed to set web search provider: {err}"));
                self.show_provider_popup = false;
                false
            }
        }
    }

    pub(in crate::app) fn apply_web_search_settings(&mut self, settings: &WebSearchSettings) {
        self.web_search_mode = settings.mode;
        self.web_search_external_provider = settings.external_provider.clone();
        self.web_search_providers = settings.providers.clone();
    }

    pub(in crate::app) async fn set_search_index_enabled(&mut self, enabled: bool) {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("settings/set_search_index")),
                method: "settings/set_search_index".to_string(),
                params: Some(
                    serde_json::to_value(SettingsSetSearchIndexParams { enabled }).unwrap(),
                ),
            })
            .await;

        match decode_response::<SettingsSetSearchIndexResult>(res) {
            Ok(result) => {
                self.search_index_enabled = result.search_index.enabled;
                self.provider_menu_items = self.settings_items();
                self.timeline.push_system(format!(
                    "instant regex search {}.",
                    if self.search_index_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                ));
                self.push_event(format!(
                    "instant regex search: {}",
                    if self.search_index_enabled {
                        "enabled"
                    } else {
                        "disabled"
                    }
                ));
            }
            Err(err) => {
                self.record_error(format!("failed to set instant regex search: {err}"));
            }
        }
    }

    pub(in crate::app) async fn set_command_shell(&mut self, shell: String) {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("settings/set_shell")),
                method: "settings/set_shell".to_string(),
                params: Some(serde_json::to_value(SettingsSetShellParams { shell }).unwrap()),
            })
            .await;

        match decode_response::<SettingsSetShellResult>(res) {
            Ok(result) => {
                self.command_shell = result.shell.shell;
                self.command_shell_options = result.shell.options;
                self.timeline.push_system(format!(
                    "shell command shell set to {}.",
                    self.command_shell
                ));
                self.push_event(format!(
                    "shell command shell selected: {}",
                    self.command_shell
                ));
                self.show_provider_popup = false;
            }
            Err(err) => {
                self.record_error(format!("failed to set shell command shell: {err}"));
                self.show_provider_popup = false;
            }
        }
    }

    pub(in crate::app) async fn set_default_mode(&mut self, mode: PolicyMode) {
        if self.flash {
            return;
        }
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("settings/set_default_mode")),
                method: "settings/set_default_mode".to_string(),
                params: Some(serde_json::to_value(SettingsSetDefaultModeParams { mode }).unwrap()),
            })
            .await;

        match decode_response::<SettingsSetDefaultModeResult>(res) {
            Ok(result) => {
                self.policy_mode = result.default_mode;
                self.timeline.push_system(format!(
                    "default mode set to {}.",
                    policy_mode_label(result.default_mode)
                ));
                self.push_event(format!(
                    "default mode selected: {}",
                    policy_mode_label(result.default_mode)
                ));
                self.show_provider_popup = false;
            }
            Err(err) => {
                self.record_error(format!("failed to set default mode: {err}"));
                self.show_provider_popup = false;
            }
        }
    }

    pub(in crate::app) async fn set_file_backed_dynamic_context(&mut self, enabled: bool) {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!(
                    "settings/set_file_backed_dynamic_context"
                )),
                method: "settings/set_file_backed_dynamic_context".to_string(),
                params: Some(
                    serde_json::to_value(SettingsSetFileBackedDynamicContextParams { enabled })
                        .unwrap(),
                ),
            })
            .await;

        match decode_response::<SettingsSetFileBackedDynamicContextResult>(res) {
            Ok(result) => {
                self.file_backed_dynamic_context = result.enabled;
                let state = if result.enabled {
                    "enabled"
                } else {
                    "disabled"
                };
                self.timeline
                    .push_system(format!("file-backed dynamic context {state}."));
                self.push_event(format!("file-backed dynamic context {state}"));
                self.show_provider_popup = false;
            }
            Err(err) => {
                self.record_error(format!("failed to set file-backed dynamic context: {err}"));
                self.show_provider_popup = false;
            }
        }
    }

    /// Apply the theme highlighted in the Themes submenu without persisting.
    /// Called after every navigation so the running TUI shows what the user
    /// is about to choose. No-op outside the Themes screen.
    pub(in crate::app) fn preview_highlighted_theme(&mut self) {
        if self.provider_popup_screen != ProviderPopupScreen::Themes {
            return;
        }
        let Some(idx) = self.provider_state.selected() else {
            return;
        };
        let Some(item) = self.filtered_provider_menu_items().get(idx).cloned() else {
            return;
        };
        let ProviderMenuItem::Theme(id) = item else {
            // Hovering over the Back row — restore the baseline so the user
            // sees what they'd revert to.
            self.revert_theme_preview_in_place();
            return;
        };
        let directories = self.project.theme_directories();
        if let Some(overrides) = crate::theme::load_theme_by_id(&directories, &id) {
            self.theme = Theme::for_terminal().with_overrides(&overrides);
            self.active_theme_id = Some(id);
        }
    }

    /// Restore the snapshot taken when the Themes submenu opened, but leave
    /// the snapshot in place — used while still navigating (e.g. hovering the
    /// Back row). For the final teardown use [`Self::cancel_theme_preview`].
    pub(in crate::app) fn revert_theme_preview_in_place(&mut self) {
        if let Some((theme, id)) = &self.theme_preview_baseline {
            self.theme = *theme;
            self.active_theme_id = id.clone();
        }
    }

    /// Cancel an in-progress theme preview: restore the baseline and clear it.
    /// Safe to call when no preview is active.
    pub(in crate::app) fn cancel_theme_preview(&mut self) {
        if let Some((theme, id)) = self.theme_preview_baseline.take() {
            self.theme = theme;
            self.active_theme_id = id;
        }
    }

    pub(in crate::app) fn select_theme(&mut self, id: String) {
        let directories = self.project.theme_directories();
        let Some(state_path) = crate::theme::state::state_file_path() else {
            self.record_error("could not resolve ~/.roder/state.toml".to_string());
            self.theme_preview_baseline = None;
            self.show_provider_popup = false;
            return;
        };
        match crate::theme::apply_theme(&directories, &state_path, &id) {
            Ok(overrides) => {
                self.theme = Theme::for_terminal().with_overrides(&overrides);
                self.active_theme_id = Some(id.clone());
                self.timeline.push_system(format!("theme set to {id}."));
                self.push_event(format!("theme applied: {id}"));
                // Commit: drop the baseline so any subsequent Esc out of a
                // different screen doesn't snap back to the previous theme.
                self.theme_preview_baseline = None;
            }
            Err(err) => {
                self.record_error(format!("failed to apply theme {id}: {err}"));
                // Failed to commit — revert to the baseline so the user
                // doesn't get stranded on a half-applied preview.
                self.cancel_theme_preview();
            }
        }
        self.show_provider_popup = false;
    }

    pub(in crate::app) fn select_working_spinner(&mut self, spinner: WorkingSpinner) {
        self.working_spinner = spinner;
        match save_tui_spinner(spinner.id()) {
            Ok(()) => {
                self.push_event(format!("working spinner saved: {}", spinner.id()));
                self.timeline
                    .push_system(format!("working spinner set to {}.", spinner.label()));
            }
            Err(err) => {
                self.record_error(format!("failed to save working spinner: {err}"));
            }
        }
        self.show_provider_popup = false;
    }

    pub(in crate::app) fn select_stream_animation(&mut self, animation: StreamAnimation) {
        self.timeline_settings.stream_animation = animation;
        self.apply_timeline_settings();
        match save_tui_stream_animation(animation.id()) {
            Ok(()) => {
                self.push_event(format!("text animation saved: {}", animation.id()));
                self.timeline
                    .push_system(format!("text animation set to {}.", animation.label()));
            }
            Err(err) => self.record_error(format!("failed to save text animation: {err}")),
        }
        self.show_provider_popup = false;
    }

    fn apply_timeline_settings(&mut self) {
        self.timeline.set_settings(self.timeline_settings);
        for timeline in self.team_timelines.values_mut() {
            timeline.set_settings(self.timeline_settings);
        }
    }

    pub(in crate::app) fn set_timeline_message_folding(&mut self, enabled: bool) {
        self.timeline_settings.message_folding = enabled;
        self.apply_timeline_settings();
        self.provider_menu_items = self.settings_items();
        if let Some(selected) = self.provider_state.selected() {
            self.provider_state.select(Some(
                selected.min(self.provider_menu_items.len().saturating_sub(1)),
            ));
        }
        match save_tui_message_folding(enabled) {
            Ok(()) => {
                self.push_event(format!("message folding saved: {enabled}"));
                self.timeline.push_system(format!(
                    "long message folding {}.",
                    if enabled { "enabled" } else { "disabled" }
                ));
            }
            Err(err) => {
                self.record_error(format!(
                    "failed to save long message folding setting: {err}"
                ));
            }
        }
    }
}
