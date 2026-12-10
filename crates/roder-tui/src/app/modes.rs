use super::*;

pub(in crate::app) fn next_policy_mode(mode: PolicyMode) -> PolicyMode {
    match mode {
        PolicyMode::Default => PolicyMode::AcceptAll,
        PolicyMode::AcceptAll => PolicyMode::Plan,
        PolicyMode::Plan => PolicyMode::Bypass,
        PolicyMode::Bypass => PolicyMode::Default,
    }
}

pub(in crate::app) fn policy_mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "default",
        PolicyMode::AcceptAll => "accept_all",
        PolicyMode::Plan => "plan",
        PolicyMode::Bypass => "bypass",
    }
}

pub(in crate::app) fn plan_exit_request_text(
    summary: Option<&str>,
    next_steps: &[String],
    target_mode: PolicyMode,
) -> String {
    let mut text = format!(
        "Plan ready for approval. Approve with y to enter {} mode; reject with n.",
        policy_mode_label(target_mode)
    );
    if let Some(summary) = summary.map(str::trim).filter(|summary| !summary.is_empty()) {
        text.push_str("\n\n");
        text.push_str(summary);
    }
    if !next_steps.is_empty() {
        text.push_str("\n\nNext steps:");
        for step in next_steps {
            let step = step.trim();
            if !step.is_empty() {
                text.push_str("\n- ");
                text.push_str(step);
            }
        }
    }
    text
}

pub(in crate::app) fn web_search_mode_label(mode: HostedWebSearchMode) -> &'static str {
    match mode {
        HostedWebSearchMode::Disabled => "Disabled",
        HostedWebSearchMode::Cached => "Cached hosted",
        HostedWebSearchMode::Live => "Live hosted",
    }
}

pub(in crate::app) fn web_search_provider_label(status: &WebSearchProviderStatus) -> String {
    let mut name = status.id.clone();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    let badge = if status.configured {
        "key configured"
    } else {
        "no API key"
    };
    let enabled = if status.enabled {
        "enabled"
    } else {
        "disabled"
    };
    format!("{name} - {enabled}, {badge}")
}

pub(in crate::app) fn pretty_policy_mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "Approve",
        PolicyMode::AcceptAll => "Accept All",
        PolicyMode::Plan => "Plan",
        PolicyMode::Bypass => "Bypass",
    }
}

pub(in crate::app) fn settings_policy_mode_label(mode: PolicyMode) -> &'static str {
    match mode {
        PolicyMode::Default => "Approve",
        PolicyMode::AcceptAll => "Accept edits",
        PolicyMode::Plan => "Plan",
        PolicyMode::Bypass => "Bypass",
    }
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
                self.policy_mode = state.mode;
                self.pending_plan_exit = state.pending_plan_exit;
            }
            Err(err) => self.record_error(format!("thread/state failed: {err}")),
        }
    }

    pub(in crate::app) async fn cycle_policy_mode(&mut self) {
        let next = next_policy_mode(self.policy_mode);
        self.set_policy_mode(next, "tui mode switcher").await;
        self.refresh_main_provider_menu_plan_toggle();
    }

    pub(in crate::app) async fn toggle_plan_mode(&mut self, enabled: bool, reason: &str) {
        let mode = if enabled {
            PolicyMode::Plan
        } else {
            PolicyMode::Default
        };
        if self.policy_mode == mode {
            return;
        }
        self.set_policy_mode(mode, reason).await;
        self.refresh_main_provider_menu_plan_toggle();
    }

    pub(in crate::app) fn refresh_main_provider_menu_plan_toggle(&mut self) {
        if self.provider_popup_screen != ProviderPopupScreen::Main {
            return;
        }
        for item in &mut self.provider_menu_items {
            if matches!(item, ProviderMenuItem::PlanModeToggle(_)) {
                *item = ProviderMenuItem::PlanModeToggle(self.policy_mode == PolicyMode::Plan);
                break;
            }
        }
    }

    pub(in crate::app) async fn set_policy_mode(&mut self, mode: PolicyMode, reason: &str) {
        let params = ThreadSetModeParams {
            thread_id: Some(self.thread_id.clone()),
            mode,
            reason: Some(reason.to_string()),
        };
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/set_mode")),
                method: "thread/set_mode".to_string(),
                params: Some(serde_json::to_value(params).unwrap()),
            })
            .await;
        match decode_response::<ThreadSetModeResult>(res) {
            Ok(result) => {
                self.policy_mode = result.mode;
                self.timeline.push_system(format!(
                    "policy mode set to {}.",
                    policy_mode_label(result.mode)
                ));
                self.push_event(format!(
                    "policy mode selected: {}",
                    policy_mode_label(result.mode)
                ));
            }
            Err(err) => self.record_error(format!("thread/set_mode failed: {err}")),
        }
    }

    pub(in crate::app) async fn resolve_pending_plan_exit(&mut self, approved: bool) {
        let Some(pending) = self.pending_plan_exit.clone() else {
            return;
        };
        let params = ThreadExitPlanParams {
            request_id: pending.request_id.clone(),
            approved,
        };
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("thread/exit_plan")),
                method: "thread/exit_plan".to_string(),
                params: Some(serde_json::to_value(params).unwrap()),
            })
            .await;
        match decode_response::<ThreadExitPlanResult>(res) {
            Ok(result) => {
                self.policy_mode = result.mode;
                self.pending_plan_exit = None;
                self.timeline.push_system(format!(
                    "{} plan exit request {}.",
                    if approved { "approved" } else { "rejected" },
                    short_id(&pending.request_id)
                ));
            }
            Err(err) => self.record_error(format!("thread/exit_plan failed: {err}")),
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
