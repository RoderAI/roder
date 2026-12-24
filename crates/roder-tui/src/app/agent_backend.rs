use super::*;

/// Pending relaunch into another agent backend, optionally targeting a
/// specific canonical `<backend>/<provider>/<model_id>` reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestedBackendSwitch {
    pub backend: AgentBackendChoice,
    pub model_ref: Option<ModelRef>,
}

/// The agent runtime executing turns. A backend is bound when the app-server
/// starts, so switching relaunches Roder with `--backend <id>` (or `--model
/// <backend>/<provider>/<model_id>`) instead of swapping runtimes in place
/// (threads and model catalogs are backend-owned).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AgentBackendChoice {
    #[default]
    Roder,
    Codex,
    Antigravity,
    ClaudeCode,
    Pi,
}

impl AgentBackendChoice {
    pub const ALL: [Self; 5] = [
        Self::Roder,
        Self::Codex,
        Self::Antigravity,
        Self::ClaudeCode,
        Self::Pi,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Roder => roder_api::BACKEND_RODER,
            Self::Codex => roder_api::BACKEND_CODEX,
            Self::Antigravity => roder_api::BACKEND_ANTIGRAVITY,
            Self::ClaudeCode => roder_api::BACKEND_CLAUDE_CODE,
            Self::Pi => roder_api::BACKEND_PI,
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let normalized = roder_api::normalize_backend_id(id);
        Self::ALL
            .into_iter()
            .find(|choice| choice.id() == normalized)
    }

    fn description(self) -> &'static str {
        match self {
            Self::Roder => "Roder - native runtime with your configured providers",
            Self::Codex => "Codex - ChatGPT subscription via the Codex CLI",
            Self::Antigravity => "Antigravity - Google subscription via the agy CLI",
            Self::ClaudeCode => "Claude Code - interactive Claude Code CLI",
            Self::Pi => "Pi - coding agent using the Pi CLI (Bypass mode)",
        }
    }

    pub(super) fn menu_label(self, active: bool) -> String {
        if active {
            format!("{} (active)", self.description())
        } else {
            self.description().to_string()
        }
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    /// Record which backend this process was started with.
    pub fn with_agent_backend(mut self, backend: AgentBackendChoice) -> Self {
        self.agent_backend = backend;
        if backend == AgentBackendChoice::ClaudeCode {
            super::claude_menu::add_commands(&mut self.command_catalog);
        } else if backend == AgentBackendChoice::Pi {
            super::commands::add_pi_commands(&mut self.command_catalog);
        }
        self
    }

    /// The session was started on a model of its own (`--model`), so changing
    /// the model or effort in it leaves the saved default alone.
    pub fn with_default_model_kept(mut self, keep: bool) -> Self {
        self.keep_default_model = keep;
        self
    }

    /// Limit the backend menu to backends built into this binary. The active
    /// backend always stays listed.
    pub fn with_available_agent_backends(
        mut self,
        backends: impl IntoIterator<Item = AgentBackendChoice>,
    ) -> Self {
        let mut available: Vec<_> = backends.into_iter().collect();
        if !available.contains(&self.agent_backend) {
            available.push(self.agent_backend);
        }
        available.sort_by_key(|choice| {
            AgentBackendChoice::ALL
                .iter()
                .position(|candidate| candidate == choice)
        });
        available.dedup();
        self.available_agent_backends = available;
        self
    }

    /// The backend the user chose to relaunch into, if they switched.
    pub fn requested_agent_backend(&self) -> Option<AgentBackendChoice> {
        self.requested_agent_backend
            .as_ref()
            .map(|switch| switch.backend)
    }

    /// Full backend switch request, including any target `<backend>/<provider>/<model_id>`.
    pub fn requested_backend_switch(&self) -> Option<&RequestedBackendSwitch> {
        self.requested_agent_backend.as_ref()
    }

    pub(super) fn open_agent_backend_submenu(&mut self) {
        self.provider_popup_screen = ProviderPopupScreen::AgentBackends;
        self.provider_menu_filter.clear();
        self.provider_menu_items = self
            .available_agent_backends
            .iter()
            .copied()
            .map(|choice| ProviderMenuItem::AgentBackend {
                choice,
                active: choice == self.agent_backend,
            })
            .chain(std::iter::once(ProviderMenuItem::Back))
            .collect();
        let selected = self
            .available_agent_backends
            .iter()
            .position(|choice| *choice == self.agent_backend)
            .unwrap_or(0);
        self.select_provider_menu_index(Some(selected));
    }

    pub(super) fn request_agent_backend_switch(&mut self, choice: AgentBackendChoice) {
        self.request_agent_backend_switch_with_model(choice, None);
    }

    pub(super) fn request_agent_backend_switch_with_model(
        &mut self,
        choice: AgentBackendChoice,
        model_ref: Option<ModelRef>,
    ) {
        if choice == self.agent_backend && model_ref.is_none() {
            self.show_provider_popup = false;
            self.push_event(format!("already using the {} backend", choice.id()));
            return;
        }
        if !self.available_agent_backends.contains(&choice) {
            self.record_error(format!(
                "the {} backend is not built into this Roder distribution",
                choice.id()
            ));
            return;
        }
        if self.active_turn_id.is_some() {
            self.record_error(
                "finish or interrupt the running turn before switching agent backends".into(),
            );
            return;
        }
        self.show_provider_popup = false;
        let event = match &model_ref {
            Some(model_ref) => format!("restarting with the {} backend ({model_ref})", choice.id()),
            None => format!("restarting with the {} backend", choice.id()),
        };
        self.requested_agent_backend = Some(RequestedBackendSwitch {
            backend: choice,
            model_ref,
        });
        self.push_event(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::test_app;

    #[test]
    fn backend_ids_round_trip() {
        for choice in AgentBackendChoice::ALL {
            assert_eq!(AgentBackendChoice::from_id(choice.id()), Some(choice));
        }
        assert_eq!(AgentBackendChoice::from_id("gemini"), None);
    }

    #[tokio::test]
    async fn backend_menu_requests_a_relaunch_into_the_chosen_backend() {
        let mut app = test_app();
        app.show_provider_popup = true;
        app.open_agent_backend_submenu();
        assert!(matches!(
            app.provider_menu_items.first(),
            Some(ProviderMenuItem::AgentBackend {
                choice: AgentBackendChoice::Roder,
                active: true
            })
        ));
        let codex = app
            .provider_menu_items
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ProviderMenuItem::AgentBackend {
                        choice: AgentBackendChoice::Codex,
                        ..
                    }
                )
            })
            .unwrap();
        app.provider_state.select(Some(codex));
        app.select_current_provider_menu_item().await;

        assert!(!app.show_provider_popup);
        assert_eq!(
            app.requested_agent_backend(),
            Some(AgentBackendChoice::Codex)
        );
    }

    #[test]
    fn backend_menu_lists_only_built_in_backends() {
        let mut app = test_app().with_available_agent_backends([
            AgentBackendChoice::Roder,
            AgentBackendChoice::Codex,
            AgentBackendChoice::ClaudeCode,
        ]);
        app.show_provider_popup = true;
        app.open_agent_backend_submenu();
        let listed: Vec<_> = app
            .provider_menu_items
            .iter()
            .filter_map(|item| match item {
                ProviderMenuItem::AgentBackend { choice, .. } => Some(*choice),
                _ => None,
            })
            .collect();
        assert_eq!(
            listed,
            [
                AgentBackendChoice::Roder,
                AgentBackendChoice::Codex,
                AgentBackendChoice::ClaudeCode
            ]
        );

        app.request_agent_backend_switch(AgentBackendChoice::Antigravity);
        assert_eq!(app.requested_agent_backend(), None);
    }

    #[test]
    fn active_backend_stays_listed_even_when_not_offered() {
        let app = test_app()
            .with_agent_backend(AgentBackendChoice::Antigravity)
            .with_available_agent_backends([AgentBackendChoice::Roder]);
        assert_eq!(
            app.available_agent_backends,
            [AgentBackendChoice::Roder, AgentBackendChoice::Antigravity]
        );
    }

    #[tokio::test]
    async fn backend_switch_waits_for_the_running_turn_and_ignores_the_active_one() {
        let mut app = test_app().with_agent_backend(AgentBackendChoice::Antigravity);
        app.request_agent_backend_switch(AgentBackendChoice::Antigravity);
        assert_eq!(app.requested_agent_backend(), None);

        app.active_turn_id = Some("turn-1".into());
        app.request_agent_backend_switch(AgentBackendChoice::Roder);
        assert_eq!(app.requested_agent_backend(), None);
    }

    #[tokio::test]
    async fn slash_model_switches_cross_backend_and_rejects_non_canonical_refs() {
        let mut app = test_app();
        app.run_model_slash_command("openai/gpt-6.2-astra").await;
        assert_eq!(app.requested_backend_switch(), None);

        app.run_model_slash_command("codex/openai/gpt-6.2-astra")
            .await;
        assert_eq!(
            app.requested_backend_switch(),
            Some(&RequestedBackendSwitch {
                backend: AgentBackendChoice::Codex,
                model_ref: Some(ModelRef::parse("codex/openai/gpt-6.2-astra").unwrap()),
            })
        );
    }

    #[tokio::test]
    async fn slash_backend_opens_menu_or_switches_backend_and_model_ref() {
        let mut app = test_app();
        app.run_backend_slash_command("").await;
        assert!(app.show_provider_popup);
        assert_eq!(
            app.provider_popup_screen,
            ProviderPopupScreen::AgentBackends
        );

        app.run_backend_slash_command("pi").await;
        assert_eq!(
            app.requested_backend_switch(),
            Some(&RequestedBackendSwitch {
                backend: AgentBackendChoice::Pi,
                model_ref: None,
            })
        );

        let mut app = test_app();
        app.run_backend_slash_command("pi/anthropic/claude-sonnet-4-5")
            .await;
        assert_eq!(
            app.requested_backend_switch(),
            Some(&RequestedBackendSwitch {
                backend: AgentBackendChoice::Pi,
                model_ref: Some(ModelRef::parse("pi/anthropic/claude-sonnet-4-5").unwrap()),
            })
        );
    }

    #[test]
    fn models_submenu_includes_alternate_backend_switch_entries() {
        let mut app = test_app().with_available_agent_backends([
            AgentBackendChoice::Roder,
            AgentBackendChoice::Codex,
            AgentBackendChoice::Pi,
        ]);
        app.open_models_submenu();
        let switch_labels: Vec<_> = app
            .provider_menu_items
            .iter()
            .filter_map(|item| match item {
                ProviderMenuItem::SwitchBackend(_) => Some(item.label()),
                _ => None,
            })
            .collect();
        assert_eq!(
            switch_labels,
            vec!["Switch backend -> codex", "Switch backend -> pi"]
        );
        assert_eq!(app.exit_summary().model, "roder/mock/mock");
    }
}
