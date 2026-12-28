use super::*;
use crate::palette::{PaletteEntry, PaletteItem};

impl<C: AppClient> TuiApp<C> {
    pub(super) fn add_accounts(&mut self, host: &NativeSurface) {
        let mut entries = Vec::new();
        let mut add = |id: &str, title: String, detail: &str, action| {
            entries.push(PaletteEntry {
                source_id: "accounts".into(),
                source_label: "Accounts".into(),
                item: PaletteItem {
                    id: id.into(),
                    title,
                    subtitle: Some(detail.into()),
                    keywords: vec![
                        "account".into(),
                        "provider".into(),
                        "setup".into(),
                        "login".into(),
                    ],
                    icon: None,
                },
                action,
            });
        };
        if host.local_project().is_some() && self.agent_backend != AgentBackendChoice::Roder {
            add(
                "backend:roder",
                "Use Roder".into(),
                "Open a Roder thread to manage separate provider sign-ins",
                PaletteAction::UseBackend("roder".into()),
            );
        }
        if host.local_project().is_some() {
            if host.local_codex
                && self
                    .available_agent_backends
                    .contains(&AgentBackendChoice::Codex)
            {
                add(
                    "backend:codex",
                    "Use local Codex".into(),
                    if self.agent_backend == AgentBackendChoice::Codex {
                        "Connected · Using your existing Codex sign-in"
                    } else {
                        "Signed in · Open a thread with your existing Codex account"
                    },
                    PaletteAction::UseBackend("codex".into()),
                );
            }
            if self.agent_backend == AgentBackendChoice::Roder {
                for id in ["roder-cloud", "codex", "supergrok", "kimi-code"] {
                    let Some(flow) = ProviderAuthFlow::for_provider(id) else {
                        continue;
                    };
                    let provider = self.provider_choices.iter().find(|p| p.provider_id == id);
                    if provider.is_none() && id != "codex" {
                        continue;
                    }
                    let ready = provider.is_some_and(|p| p.authenticated);
                    let detail = match (ready, id) {
                        (true, _) => "Connected to Roder · Sign in with another account",
                        (false, "codex") if host.local_codex => {
                            "Separate browser sign-in for Roder tools"
                        }
                        (false, "codex") => {
                            "Continue in browser or run codex login and reopen Flash"
                        }
                        _ => "Continue in browser to connect with Roder",
                    };
                    add(
                        &format!("login:{id}"),
                        format!("Sign in to {}", flow.display_name),
                        detail,
                        PaletteAction::SignIn(id.into()),
                    );
                }
            }
        }
        self.palette_entries.extend(entries);
    }

    pub(in crate::app) fn start_sign_in(&mut self, id: &str) {
        let Some(flow) = ProviderAuthFlow::for_provider(id) else {
            return;
        };
        if self.native_models.login.is_some() {
            return;
        }
        let client = self.client.clone();
        self.native_models.login = Some(tokio::spawn(async move {
            decode_response(
                client
                    .send_request(JsonRpcRequest {
                        jsonrpc: "2.0".into(),
                        id: Some(serde_json::json!(flow.login_method)),
                        method: flow.login_method.into(),
                        params: None,
                    })
                    .await,
            )
        }));
    }

    pub(in crate::app) async fn poll_sign_in(&mut self) -> bool {
        if !self
            .native_models
            .login
            .as_ref()
            .is_some_and(|task| task.is_finished())
        {
            return false;
        }
        let Some(task) = self.native_models.login.take() else {
            return false;
        };
        match task.await.map_err(anyhow::Error::from).and_then(|r| r) {
            Ok(reply) if reply.signed_in => {
                self.invalidate_model_catalog();
                if !self.flash {
                    self.timeline
                        .push_system("Signed in. Use /retry to resubmit the last prompt.");
                } else if !self.show_palette && self.native_panel().is_none() {
                    self.open_native_model_picker("models");
                }
            }
            Ok(_) if !self.flash => {
                self.record_error("Sign-in cancelled. Use /auth to try again.".into())
            }
            Ok(_) => self.record_error("Sign-in was cancelled. Try again from Accounts.".into()),
            Err(error) => self.record_error(format!("Sign-in failed: {error}")),
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::test_app;

    #[tokio::test]
    async fn local_codex_precedes_separate_login_and_switches_backend() {
        let mut app = test_app()
            .with_available_agent_backends([AgentBackendChoice::Roder, AgentBackendChoice::Codex]);
        let (mut host, _port) = NativeSurface::new();
        host.local_codex = true;
        app.add_accounts(&host);
        assert!(app.palette_entries.is_empty());
        host.set_local_project("/tmp".into());
        app.add_accounts(&host);
        app.palette_source_filter = Some("accounts".into());
        let choices = app.palette_matches();
        assert_eq!(choices[0].entry.item.id, "backend:codex");
        assert!(choices.iter().any(|c| c.entry.item.id == "login:codex"));
        let action = choices[0].entry.action.clone();
        app.execute_palette_action(action).await;
        assert_eq!(
            app.requested_agent_backend(),
            Some(AgentBackendChoice::Codex)
        );
    }
}
