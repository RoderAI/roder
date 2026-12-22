mod render;

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};
use roder_api::chrome::{ChromePermissionMode, ChromeStatus, ChromeTab};
use roder_protocol::JsonRpcRequest;
use serde_json::json;

use super::mouse_layer::{Dismiss, MouseAction, MouseLayer, wrapped_rows};
use super::remote::render_remote_panel_lines;
use super::{AppClient, Theme, TuiApp, decode_response, truncate};

/// Result of a fetched chrome tab listing, kept small so the panel only holds
/// display-ready, untrusted strings (never re-interpreted as commands).
#[derive(Debug, Clone, Default)]
pub(super) struct ChromeTabsView {
    pub(super) count: usize,
    pub(super) titles: Vec<String>,
    ids: Vec<i64>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ChromePanelState {
    status: Option<ChromeStatus>,
    tabs: Option<ChromeTabsView>,
    last_error: Option<String>,
    selected: usize,
}

impl ChromePanelState {
    pub(super) fn native(&self) -> super::NativePanel {
        let mut lines = self
            .status
            .as_ref()
            .map(render::chrome_status_summary)
            .into_iter()
            .collect::<Vec<_>>();
        let mut mentions = Vec::new();
        if let Some(tabs) = &self.tabs {
            lines.push(format!(
                "Mention a tab in your prompt ({} open)",
                tabs.count
            ));
            mentions.extend(
                tabs.titles
                    .iter()
                    .zip('1'..='9')
                    .map(|(label, key)| (label.as_str(), KeyCode::Char(key))),
            );
        }
        lines.extend(self.last_error.clone());
        super::NativePanel::new("Chrome", lines.join("\n"), [], usize::MAX)
            .keys(&mentions)
            .keys(&[
                ("Pair browser", KeyCode::Char('p')),
                ("Open pairing page", KeyCode::Char('o')),
                ("Enable", KeyCode::Char('e')),
                ("Disable", KeyCode::Char('d')),
                ("Change permissions", KeyCode::Char('m')),
                ("Reconnect", KeyCode::Char('r')),
                ("List tabs", KeyCode::Char('t')),
            ])
    }
    pub(super) fn new(status: Option<ChromeStatus>, last_error: Option<String>) -> Self {
        Self {
            status,
            tabs: None,
            last_error,
            selected: 0,
        }
    }
}

/// Advance the permission mode in a stable observe → assist → control → observe
/// cycle. Pulled out so it can be unit-tested without an app client.
pub(super) fn next_chrome_mode(mode: ChromePermissionMode) -> ChromePermissionMode {
    match mode {
        ChromePermissionMode::Observe => ChromePermissionMode::Assist,
        ChromePermissionMode::Assist => ChromePermissionMode::Control,
        ChromePermissionMode::Control => ChromePermissionMode::Observe,
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn open_chrome_panel(&mut self) {
        self.show_provider_popup = false;
        let state = match self.chrome_status().await {
            Ok(status) => ChromePanelState::new(Some(status), None),
            Err(err) => ChromePanelState::new(None, Some(format!("chrome/status failed: {err}"))),
        };
        self.chrome_panel = Some(state);
    }

    /// One-click pairing from the ctrl+p palette: open the panel, start the
    /// remote app-server, and open the auto-pair URL in the browser so the
    /// loaded extension configures and connects itself.
    pub(super) async fn chrome_pair_oneclick(&mut self) {
        self.open_chrome_panel().await;
        match self.remote_panel.start().await {
            Ok(()) => match self.remote_panel.snapshot().pair_url {
                Some(url) => {
                    open_url_in_browser(&url);
                    self.set_chrome_error(None);
                }
                None => self.set_chrome_error(Some(
                    "pairing started but no pair URL was available".to_string(),
                )),
            },
            Err(err) => self.set_chrome_error(Some(format!("pairing start failed: {err}"))),
        }
        self.refresh_chrome_panel().await;
    }

    pub(super) async fn handle_chrome_panel_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.chrome_panel = None;
            }
            KeyCode::Char(key @ '1'..='9') => {
                let index = key as usize - '1' as usize;
                if let Some(id) = self
                    .chrome_panel
                    .as_ref()
                    .and_then(|panel| panel.tabs.as_ref())
                    .and_then(|tabs| tabs.ids.get(index))
                {
                    // Page-provided titles and URLs stay out of the prompt.
                    self.composer.insert_str(format!("@Chrome (tabId {id}) "));
                    self.chrome_panel = None;
                }
            }
            KeyCode::Char('p') => {
                match self.remote_panel.start().await {
                    Ok(()) => self.set_chrome_error(None),
                    Err(err) => self.set_chrome_error(Some(format!("pairing start failed: {err}"))),
                }
                self.refresh_chrome_panel().await;
            }
            KeyCode::Char('e') => {
                let mode = self
                    .chrome_panel
                    .as_ref()
                    .and_then(|panel| panel.status.as_ref())
                    .map(|status| status.mode)
                    .unwrap_or_default();
                self.chrome_action("chrome/enable", Some(json!({ "mode": mode.as_str() })))
                    .await;
            }
            KeyCode::Char('d') => {
                self.chrome_action("chrome/disable", None).await;
            }
            KeyCode::Char('m') => {
                let next = self
                    .chrome_panel
                    .as_ref()
                    .and_then(|panel| panel.status.as_ref())
                    .map(|status| next_chrome_mode(status.mode))
                    .unwrap_or_default();
                self.chrome_action("chrome/setMode", Some(json!({ "mode": next.as_str() })))
                    .await;
            }
            KeyCode::Char('r') => {
                self.chrome_action("chrome/reconnect", None).await;
            }
            KeyCode::Char('t') => {
                self.chrome_list_tabs().await;
            }
            KeyCode::Char('o') => match self.remote_panel.snapshot().pair_url {
                Some(url) => {
                    open_url_in_browser(&url);
                    self.set_chrome_error(None);
                }
                None => self.set_chrome_error(Some(
                    "no pair URL yet — press p to start pairing first".to_string(),
                )),
            },
            _ => {}
        }
    }

    /// Call a `chrome/*` method that returns a [`ChromeStatus`], store it, and
    /// re-fetch status so the panel stays consistent.
    async fn chrome_action(&mut self, method: &str, params: Option<serde_json::Value>) {
        match self.chrome_request(method, params).await {
            Ok(status) => {
                if let Some(panel) = self.chrome_panel.as_mut() {
                    panel.status = Some(status);
                    panel.last_error = None;
                }
            }
            Err(err) => self.set_chrome_error(Some(format!("{method} failed: {err}"))),
        }
        self.refresh_chrome_panel().await;
    }

    async fn chrome_list_tabs(&mut self) {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!("chrome/tabs/list")),
                method: "chrome/tabs/list".to_string(),
                params: None,
            })
            .await;
        match decode_response::<ChromeTabsResult>(res) {
            Ok(result) => {
                let web_tabs = result
                    .tabs
                    .iter()
                    .filter(|tab| {
                        tab.url.as_deref().is_some_and(|url| {
                            url.starts_with("https://") || url.starts_with("http://")
                        })
                    })
                    .take(9)
                    .collect::<Vec<_>>();
                let titles = web_tabs.iter().map(|tab| chrome_tab_label(tab)).collect();
                let ids = web_tabs.iter().map(|tab| tab.id).collect();
                if let Some(panel) = self.chrome_panel.as_mut() {
                    panel.tabs = Some(ChromeTabsView {
                        count: result.tabs.len(),
                        titles,
                        ids,
                    });
                    panel.last_error = None;
                }
            }
            Err(err) => self.set_chrome_error(Some(format!("chrome/tabs/list failed: {err}"))),
        }
        self.refresh_chrome_panel().await;
    }

    async fn refresh_chrome_panel(&mut self) {
        if self.chrome_panel.is_none() {
            return;
        }
        match self.chrome_status().await {
            Ok(status) => {
                if let Some(panel) = self.chrome_panel.as_mut() {
                    panel.status = Some(status);
                }
            }
            Err(err) => self.set_chrome_error(Some(format!("chrome/status failed: {err}"))),
        }
    }

    fn set_chrome_error(&mut self, error: Option<String>) {
        if let Some(panel) = self.chrome_panel.as_mut() {
            panel.last_error = error;
        }
    }

    async fn chrome_status(&self) -> anyhow::Result<ChromeStatus> {
        self.chrome_request("chrome/status", None).await
    }

    async fn chrome_request(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> anyhow::Result<ChromeStatus> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(json!(method)),
                method: method.to_string(),
                params,
            })
            .await;
        decode_response(res)
    }

    pub(super) fn render_chrome_panel(
        &mut self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        let Some(panel) = self.chrome_panel.as_ref() else {
            return;
        };
        let snapshot = self.remote_panel.snapshot();
        render_chrome_panel(f, area, panel, &snapshot, self.theme, mouse);
    }
}

/// The `/chrome` slash-command surface. Mirrors `/remote`: a small set of verbs
/// that act and then print to the timeline, plus opening the modal.
impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn run_chrome_slash_command(&mut self, args: &str) {
        let action = args.split_whitespace().next().unwrap_or("");
        match action {
            "" | "panel" => {
                self.open_chrome_panel().await;
                self.push_event("slash command: /chrome panel".to_string());
            }
            "status" => {
                self.print_chrome_status().await;
            }
            "enable" => {
                let mode = ChromePermissionMode::Control;
                match self
                    .chrome_request("chrome/enable", Some(json!({ "mode": mode.as_str() })))
                    .await
                {
                    Ok(status) => {
                        self.timeline.push_system(chrome_status_summary(&status));
                        self.push_event("slash command: /chrome enable".to_string());
                    }
                    Err(err) => self.record_error(format!("chrome enable failed: {err}")),
                }
            }
            "disable" => match self.chrome_request("chrome/disable", None).await {
                Ok(status) => {
                    self.timeline.push_system(chrome_status_summary(&status));
                    self.push_event("slash command: /chrome disable".to_string());
                }
                Err(err) => self.record_error(format!("chrome disable failed: {err}")),
            },
            "reconnect" => match self.chrome_request("chrome/reconnect", None).await {
                Ok(status) => {
                    self.timeline.push_system(chrome_status_summary(&status));
                    self.push_event("slash command: /chrome reconnect".to_string());
                }
                Err(err) => self.record_error(format!("chrome reconnect failed: {err}")),
            },
            "pair" => match self.remote_panel.start().await {
                Ok(()) => {
                    let snapshot = self.remote_panel.snapshot();
                    if let Some(pair_url) = snapshot.pair_url.as_ref() {
                        self.timeline
                            .push_system(format!("1-click pair URL: {pair_url}"));
                    }
                    self.timeline
                        .push_system(render_remote_panel_lines(&snapshot).join("\n"));
                    self.push_event("slash command: /chrome pair".to_string());
                }
                Err(err) => self.record_error(format!("chrome pair failed: {err}")),
            },
            other => {
                self.timeline.push_error(format!(
                    "unknown /chrome action: {other}. Use status, enable, disable, reconnect, pair, or panel."
                ));
            }
        }
    }

    async fn print_chrome_status(&mut self) {
        match self.chrome_status().await {
            Ok(status) => {
                self.timeline.push_system(chrome_status_summary(&status));
                self.push_event("slash command: /chrome status".to_string());
            }
            Err(err) => self.record_error(format!("chrome status failed: {err}")),
        }
    }
}

use render::*;

#[cfg(test)]
mod mention_tests {
    use super::*;
    #[test]
    fn native_chrome_panel_offers_tab_mentions_before_controls() {
        let mut panel = ChromePanelState::new(None, None);
        panel.tabs = Some(ChromeTabsView {
            count: 1,
            titles: vec!["Example".into()],
            ids: vec![42],
        });
        let native = panel.native();
        assert_eq!(native.options[0].label, "Example");
        assert_eq!(native.options[1].label, "Pair browser");
    }
}
