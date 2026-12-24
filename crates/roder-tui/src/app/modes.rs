use super::*;

pub(in crate::app) fn next_policy_mode(mode: PolicyMode) -> PolicyMode {
    match mode {
        PolicyMode::Default => PolicyMode::AcceptAll,
        PolicyMode::AcceptAll => PolicyMode::Bypass,
        PolicyMode::Bypass => PolicyMode::Default,
    }
}

pub(in crate::app) fn policy_mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "accept_all",
        PolicyMode::Bypass => "bypass",
    }
}

pub(in crate::app) fn web_search_mode_label(mode: HostedWebSearchMode) -> &'static str {
    match mode {
        HostedWebSearchMode::Disabled => "Disabled",
        HostedWebSearchMode::Cached => "Cached hosted",
        HostedWebSearchMode::Live => "Live hosted",
    }
}

pub(in crate::app) fn web_search_provider_label(status: &WebSearchProviderStatus) -> String {
    let name = web_search_provider_name(&status.id);
    format!(
        "{name} - {}",
        crate::palette::sources::web_search_key_status(status)
    )
}

/// The chosen provider cannot search without a key, and only stderr says so.
pub(in crate::app) fn web_search_warning(settings: &SettingsGetResult) -> Option<String> {
    let status = settings
        .web_search
        .providers
        .iter()
        .find(|status| status.active && !status.configured)?;
    Some(format!(
        "Web search is off: {} has no API key. Add one in the menu under Web search provider.",
        web_search_provider_name(&status.id)
    ))
}

pub(in crate::app) fn web_search_provider_name(id: &str) -> String {
    let mut name = id.to_string();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    name
}

pub(in crate::app) fn pretty_policy_mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "Approve",
        PolicyMode::AcceptAll => "Accept All",
        PolicyMode::Bypass => "Bypass",
    }
}

async fn request_policy_mode(
    client: &impl AppClient,
    thread_id: &str,
    mode: PolicyMode,
    reason: &str,
) -> anyhow::Result<ThreadSetModeResult> {
    super::rpc::thread_request(
        client,
        "thread/set_mode",
        ThreadSetModeParams {
            thread_id: Some(thread_id.to_owned()),
            mode,
            reason: Some(reason.to_string()),
        },
    )
    .await
}

pub(super) async fn pin_flash_policy(
    client: &impl AppClient,
    thread_id: &str,
) -> anyhow::Result<()> {
    let result = request_policy_mode(client, thread_id, PolicyMode::Bypass, "Roder Flash").await?;
    anyhow::ensure!(
        result.mode == PolicyMode::Bypass,
        "Flash requires bypass mode"
    );
    Ok(())
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(in crate::app) async fn refresh_thread_state(&mut self) {
        match thread_state(&self.client, &self.thread_id).await {
            Ok(state) => {
                if self.confirm_dialog.is_none()
                    && let Some(ev) = state.pending_approvals.first()
                {
                    self.confirm_dialog =
                        Some(ConfirmDialogState::new(ConfirmDialog::ToolApproval {
                            turn_id: ev.turn_id.clone(),
                            approval_id: ev.approval_id.clone(),
                            tool_name: ev.tool_name.clone(),
                            reason: ev.reason.clone(),
                        }));
                }
                if self.user_input_dialog.is_none()
                    && let Some(ev) = state.pending_user_inputs.first()
                {
                    self.user_input_dialog = UserInputDialogState::from_event(
                        ev.request_id.clone(),
                        ev.turn_id.clone(),
                        &ev.questions,
                    );
                }
                if !self.flash {
                    self.policy_mode = state.mode;
                }
                self.sync_active_turn_wait(Instant::now());
            }
            Err(err) => self.record_error(format!("thread/state failed: {err}")),
        }
    }

    pub(in crate::app) async fn cycle_policy_mode(&mut self) {
        let next = next_policy_mode(self.policy_mode);
        self.set_policy_mode(next, "tui mode switcher").await;
    }

    pub(super) async fn prepare_thread_policy(&mut self, thread_id: &str) -> bool {
        if self.flash
            && let Err(err) = pin_flash_policy(&self.client, thread_id).await
        {
            self.record_error(format!("thread/set_mode failed: {err}"));
            return false;
        }
        true
    }

    pub(in crate::app) async fn set_policy_mode(&mut self, mode: PolicyMode, reason: &str) {
        if self.flash {
            return;
        }
        match request_policy_mode(&self.client, &self.thread_id, mode, reason).await {
            Ok(result) => {
                self.policy_mode = result.mode;
                self.timeline.push_system(format!(
                    "Permissions set to {}.",
                    pretty_policy_mode_label(result.mode)
                ));
                self.push_event(format!(
                    "policy mode selected: {}",
                    policy_mode_label(result.mode)
                ));
            }
            Err(err) => self.record_error(format!("thread/set_mode failed: {err}")),
        }
    }

    /// Handle `/agent-swarm` (canonical) and its `/swarm` alias.
    ///
    /// `on`/`off` toggle persistent swarm mode (normal prompts then carry a
    /// swarm reminder); a bare invocation toggles; `status` reports state; and
    /// any other argument runs a one-shot swarm prompt that nudges the model to
    /// call the `agent_swarm` tool exactly once.
    pub(in crate::app) async fn run_agent_swarm_slash_command(&mut self, args: &str) {
        let trimmed = args.trim();
        match trimmed.to_ascii_lowercase().as_str() {
            "" => {
                self.set_swarm_mode(!self.swarm_mode).await;
            }
            "on" => {
                self.set_swarm_mode(true).await;
            }
            "off" => {
                self.set_swarm_mode(false).await;
            }
            "status" => {
                let state = if self.swarm_mode { "on" } else { "off" };
                self.timeline
                    .push_system(format!("Agent-swarm mode is {state}."));
                self.push_event("slash command: /agent-swarm status".to_string());
            }
            _ => {
                let pending = PendingPrompt::with_images(
                    format!("/agent-swarm {trimmed}"),
                    format!("{AGENT_SWARM_REMINDER}\n\n{trimmed}"),
                    Vec::new(),
                );
                if self.active_turn_id.is_some() {
                    self.steer_prepared_prompt(pending);
                } else {
                    self.start_prepared_prompt(pending).await;
                }
                self.push_event("slash command: /agent-swarm (task)".to_string());
            }
        }
    }

    /// Label for the active agent mode shown next to the policy/security mode
    /// in the composer title (e.g. "Bypass - Ultra · Agent Swarm"). Returns
    /// `None` when no agent mode is set.
    pub(in crate::app) fn active_agent_mode_label(&self) -> Option<&'static str> {
        match (self.ultra_mode, self.swarm_mode) {
            (true, true) => Some("Ultra · Agent Swarm"),
            (true, false) => Some("Ultra"),
            (false, true) => Some("Agent Swarm"),
            (false, false) => None,
        }
    }

    /// Handle `/ultra`: toggle persistent ultra mode (proactive multi-agent for
    /// any model), force on/off/status, or run a one-shot ultra prompt.
    pub(in crate::app) async fn run_ultra_slash_command(&mut self, args: &str) {
        let trimmed = args.trim();
        match trimmed.to_ascii_lowercase().as_str() {
            "" => {
                self.set_ultra_mode(!self.ultra_mode).await;
            }
            "on" => {
                self.set_ultra_mode(true).await;
            }
            "off" => {
                self.set_ultra_mode(false).await;
            }
            "status" => {
                let state = if self.ultra_mode { "on" } else { "off" };
                self.timeline.push_system(format!("Ultra mode is {state}."));
                self.push_event("slash command: /ultra status".to_string());
            }
            _ => {
                let pending = PendingPrompt::with_images(
                    format!("/ultra {trimmed}"),
                    format!("{ULTRA_MODE_REMINDER}\n\n{trimmed}"),
                    Vec::new(),
                );
                if self.active_turn_id.is_some() {
                    self.steer_prepared_prompt(pending);
                } else {
                    self.start_prepared_prompt(pending).await;
                }
                self.push_event("slash command: /ultra (task)".to_string());
            }
        }
    }

    pub(in crate::app) async fn set_ultra_mode(&mut self, enabled: bool) {
        if self.ultra_mode == enabled {
            let state = if enabled { "on" } else { "off" };
            self.timeline
                .push_system(format!("Ultra mode is already {state}."));
            return;
        }
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/set_ultra_mode")),
                method: "thread/set_ultra_mode".to_string(),
                params: Some(serde_json::json!({
                    "enabled": enabled,
                    "trigger": "manual",
                    "threadId": self.thread_id,
                })),
            })
            .await;
        match decode_response::<ThreadSetUltraModeResult>(res) {
            Ok(result) => self.ultra_mode = result.enabled,
            Err(err) => {
                self.record_error(format!("thread/set_ultra_mode failed: {err}"));
                return;
            }
        }
        if self.ultra_mode {
            self.timeline.push_system(
                "Ultra mode on. Turns now use proactive multi-agent delegation for \
                 the active model; use /ultra off to disable.",
            );
        } else {
            self.timeline.push_system("Ultra mode off.");
        }
        self.push_event(format!(
            "slash command: /ultra {}",
            if self.ultra_mode { "on" } else { "off" }
        ));
    }

    pub(in crate::app) async fn set_swarm_mode(&mut self, enabled: bool) {
        if self.swarm_mode == enabled {
            let state = if enabled { "on" } else { "off" };
            self.timeline
                .push_system(format!("Agent-swarm mode is already {state}."));
            return;
        }
        // Drive swarm mode through the app-server so the runtime injects the
        // swarm reminder server-side (every client benefits, not just the TUI).
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/set_agent_swarm_mode")),
                method: "thread/set_agent_swarm_mode".to_string(),
                params: Some(serde_json::json!({
                    "enabled": enabled,
                    "trigger": "manual",
                    "threadId": self.thread_id,
                })),
            })
            .await;
        match decode_response::<ThreadSetAgentSwarmModeResult>(res) {
            Ok(result) => self.swarm_mode = result.enabled,
            Err(err) => {
                self.record_error(format!("thread/set_agent_swarm_mode failed: {err}"));
                return;
            }
        }
        if self.swarm_mode {
            self.timeline.push_system(
                "Agent-swarm mode on. Turns now nudge the model to use the agent_swarm tool; \
                 use /agent-swarm off to disable.",
            );
            self.maybe_prompt_swarm_policy_switch();
        } else {
            self.timeline.push_system("Agent-swarm mode off.");
        }
        self.push_event(format!(
            "slash command: /agent-swarm {}",
            if self.swarm_mode { "on" } else { "off" }
        ));
    }

    /// When swarm mode is enabled from an approval-gating policy mode, offer to
    /// switch to a non-gating mode so swarm children do not each stall on a
    /// separate tool approval. No-ops when the mode already runs unattended or
    /// another modal is already on screen.
    pub(in crate::app) fn maybe_prompt_swarm_policy_switch(&mut self) {
        if !self.swarm_mode || self.confirm_dialog.is_some() {
            return;
        }
        if !policy_mode_gates_swarm(self.policy_mode) {
            return;
        }
        let target_mode = swarm_policy_switch_target(self.policy_mode);
        self.confirm_dialog = Some(ConfirmDialogState::new(ConfirmDialog::SwarmPolicySwitch {
            from_mode: self.policy_mode,
            target_mode,
        }));
    }
}
