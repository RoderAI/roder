mod render;
#[cfg(test)]
mod tests;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};
use roder_api::marketplace::{
    DedupedMarketplacePlugin, MarketplacePluginRisk, MarketplacePluginVariant, variant_key,
};
use roder_protocol::{
    JsonRpcRequest, MarketplacesSearchParams, MarketplacesSearchResult,
    PluginInstallAllVariantsParams, PluginInstallAllVariantsResult, PluginInstallParams,
    PluginInstallResult,
};

use super::mouse_layer::{Dismiss, MenuList, MouseAction, MouseLayer};
use super::{AppClient, Theme, TuiApp, decode_response, truncate};

#[derive(Debug, Clone, Eq, PartialEq)]
pub(super) enum PluginBrowserStatus {
    Ready,
    Empty,
    Error(String),
    Installed(String),
    ConfirmInstallAll(String),
}

#[derive(Debug, Clone)]
pub(super) struct PluginBrowserState {
    plugins: Vec<DedupedMarketplacePlugin>,
    list_state: ListState,
    status: PluginBrowserStatus,
    pending_install_all_key: Option<String>,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum PluginBrowserAction {
    Close,
    Handled,
    InstallSelected,
    InstallAllVariants,
}

impl PluginBrowserState {
    pub(super) fn native(&self) -> super::NativePanel {
        let detail = self
            .selected_plugin()
            .and_then(|plugin| plugin.description.as_deref())
            .unwrap_or_default();
        super::NativePanel::new(
            "Plugins",
            format!("{}\n{detail}", render::status_text(&self.status)),
            self.plugins.iter().map(|p| p.display_name.clone()),
            self.list_state.selected().unwrap_or(usize::MAX),
        )
        .keys(&[
            ("Install selected variant", KeyCode::Enter),
            ("Install all variants", KeyCode::Char('a')),
        ])
    }
    pub(super) fn position(&self) -> (usize, usize) {
        (self.list_state.selected().unwrap_or(0), self.plugins.len())
    }

    pub(super) fn select_native(&mut self, index: usize) {
        self.list_state.select(Some(index));
        self.pending_install_all_key = None;
    }

    pub(super) fn new(plugins: Vec<DedupedMarketplacePlugin>) -> Self {
        let mut list_state = ListState::default();
        list_state.select((!plugins.is_empty()).then_some(0));
        let status = if plugins.is_empty() {
            PluginBrowserStatus::Empty
        } else {
            PluginBrowserStatus::Ready
        };
        Self {
            plugins,
            list_state,
            status,
            pending_install_all_key: None,
        }
    }

    pub(super) fn with_error(message: impl Into<String>) -> Self {
        Self {
            plugins: Vec::new(),
            list_state: ListState::default(),
            status: PluginBrowserStatus::Error(message.into()),
            pending_install_all_key: None,
        }
    }

    fn selected_plugin(&self) -> Option<&DedupedMarketplacePlugin> {
        self.list_state
            .selected()
            .and_then(|index| self.plugins.get(index))
    }

    fn selected_install_variant(&self) -> Option<&MarketplacePluginVariant> {
        let plugin = self.selected_plugin()?;
        plugin
            .variants
            .iter()
            .find(|variant| {
                !plugin
                    .installed_variants
                    .contains(&variant_key_for(variant))
            })
            .or_else(|| plugin.variants.first())
    }

    pub(super) fn selected_install_target(&self) -> Option<(String, String)> {
        let variant = self.selected_install_variant()?;
        Some((variant.marketplace_id.clone(), variant.plugin_id.clone()))
    }

    pub(super) fn selected_plugin_target(&self) -> Option<(String, String)> {
        let plugin = self.selected_plugin()?;
        let variant = plugin.variants.first()?;
        Some((variant.marketplace_id.clone(), variant.plugin_id.clone()))
    }

    pub(super) fn set_installed(&mut self, label: impl Into<String>) {
        self.status = PluginBrowserStatus::Installed(label.into());
    }

    pub(super) fn set_error(&mut self, message: impl Into<String>) {
        self.status = PluginBrowserStatus::Error(message.into());
    }

    pub(super) fn handle_key(&mut self, key: KeyEvent) -> PluginBrowserAction {
        match key.code {
            KeyCode::Esc => PluginBrowserAction::Close,
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_selection(-1);
                self.pending_install_all_key = None;
                PluginBrowserAction::Handled
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_selection(1);
                self.pending_install_all_key = None;
                PluginBrowserAction::Handled
            }
            KeyCode::PageUp => {
                self.move_selection(-10);
                self.pending_install_all_key = None;
                PluginBrowserAction::Handled
            }
            KeyCode::PageDown => {
                self.move_selection(10);
                self.pending_install_all_key = None;
                PluginBrowserAction::Handled
            }
            KeyCode::Home => {
                if !self.plugins.is_empty() {
                    self.list_state.select(Some(0));
                }
                self.pending_install_all_key = None;
                PluginBrowserAction::Handled
            }
            KeyCode::End => {
                if !self.plugins.is_empty() {
                    self.list_state.select(Some(self.plugins.len() - 1));
                }
                self.pending_install_all_key = None;
                PluginBrowserAction::Handled
            }
            KeyCode::Enter => PluginBrowserAction::InstallSelected,
            KeyCode::Char('a') | KeyCode::Char('A') if key.modifiers == KeyModifiers::NONE => {
                self.confirm_or_request_install_all()
            }
            _ => PluginBrowserAction::Handled,
        }
    }

    fn confirm_or_request_install_all(&mut self) -> PluginBrowserAction {
        let Some((marketplace_id, plugin_id)) = self.selected_plugin_target() else {
            return PluginBrowserAction::Handled;
        };
        let key = variant_key(&marketplace_id, &plugin_id);
        if self.pending_install_all_key.as_deref() == Some(&key) {
            self.pending_install_all_key = None;
            return PluginBrowserAction::InstallAllVariants;
        }
        self.pending_install_all_key = Some(key);
        self.status = PluginBrowserStatus::ConfirmInstallAll(
            "Press A again to install all variants; duplicate skills, commands, hooks, and MCP servers may appear with provider namespaces."
                .to_string(),
        );
        PluginBrowserAction::Handled
    }

    fn move_selection(&mut self, delta: isize) {
        if self.plugins.is_empty() {
            self.list_state.select(None);
            return;
        }
        let current = self.list_state.selected().unwrap_or(0);
        let next = (current as isize + delta)
            .clamp(0, self.plugins.len().saturating_sub(1) as isize) as usize;
        self.list_state.select(Some(next));
    }
}

impl<C> TuiApp<C>
where
    C: AppClient,
{
    pub(super) async fn open_plugin_browser(&mut self) {
        self.show_provider_popup = false;
        self.plugin_browser = Some(match self.marketplaces_search(None).await {
            Ok(result) => PluginBrowserState::new(result.plugins),
            Err(err) => {
                PluginBrowserState::with_error(format!("marketplaces/search failed: {err}"))
            }
        });
    }

    pub(super) async fn handle_plugin_browser_key(&mut self, key: KeyEvent) {
        let Some(action) = self
            .plugin_browser
            .as_mut()
            .map(|browser| browser.handle_key(key))
        else {
            return;
        };
        match action {
            PluginBrowserAction::Close => self.plugin_browser = None,
            PluginBrowserAction::Handled => {}
            PluginBrowserAction::InstallSelected => self.install_selected_browser_plugin().await,
            PluginBrowserAction::InstallAllVariants => {
                self.install_all_browser_plugin_variants().await;
            }
        }
    }

    async fn install_selected_browser_plugin(&mut self) {
        let Some((marketplace_id, plugin_id)) = self
            .plugin_browser
            .as_ref()
            .and_then(PluginBrowserState::selected_install_target)
        else {
            return;
        };
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("plugins/install")),
                method: "plugins/install".to_string(),
                params: Some(
                    serde_json::to_value(PluginInstallParams {
                        marketplace_id: marketplace_id.clone(),
                        plugin_id: plugin_id.clone(),
                    })
                    .unwrap(),
                ),
            })
            .await;
        match decode_response::<PluginInstallResult>(res) {
            Ok(result) => {
                if let Some(browser) = self.plugin_browser.as_mut() {
                    browser.set_installed(format!("installed {}", result.plugin.variant_key));
                }
                self.push_event(format!("plugin installed: {}", result.plugin.variant_key));
                self.refresh_plugin_browser().await;
            }
            Err(err) => {
                if let Some(browser) = self.plugin_browser.as_mut() {
                    browser.set_error(format!("install failed: {err}"));
                }
            }
        }
    }

    async fn install_all_browser_plugin_variants(&mut self) {
        let Some((marketplace_id, plugin_id)) = self
            .plugin_browser
            .as_ref()
            .and_then(PluginBrowserState::selected_plugin_target)
        else {
            return;
        };
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("plugins/install_all_variants")),
                method: "plugins/install_all_variants".to_string(),
                params: Some(
                    serde_json::to_value(PluginInstallAllVariantsParams {
                        marketplace_id,
                        plugin_id,
                    })
                    .unwrap(),
                ),
            })
            .await;
        match decode_response::<PluginInstallAllVariantsResult>(res) {
            Ok(result) => {
                let count = result.plugins.len();
                if let Some(browser) = self.plugin_browser.as_mut() {
                    browser.set_installed(format!("installed {count} variants"));
                }
                self.push_event(format!("plugin variants installed: {count}"));
                self.refresh_plugin_browser().await;
            }
            Err(err) => {
                if let Some(browser) = self.plugin_browser.as_mut() {
                    browser.set_error(format!("install all failed: {err}"));
                }
            }
        }
    }

    async fn refresh_plugin_browser(&mut self) {
        let selected = self
            .plugin_browser
            .as_ref()
            .and_then(|browser| browser.list_state.selected())
            .unwrap_or(0);
        let status = self
            .plugin_browser
            .as_ref()
            .map(|browser| browser.status.clone())
            .unwrap_or(PluginBrowserStatus::Ready);
        if let Ok(result) = self.marketplaces_search(None).await {
            let mut browser = PluginBrowserState::new(result.plugins);
            if !browser.plugins.is_empty() {
                browser
                    .list_state
                    .select(Some(selected.min(browser.plugins.len() - 1)));
            }
            browser.status = status;
            browser.pending_install_all_key = None;
            self.plugin_browser = Some(browser);
        }
    }

    async fn marketplaces_search(
        &self,
        query: Option<String>,
    ) -> anyhow::Result<MarketplacesSearchResult> {
        let res = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".to_string(),
                id: Some(serde_json::json!("marketplaces/search")),
                method: "marketplaces/search".to_string(),
                params: Some(serde_json::to_value(MarketplacesSearchParams { query })?),
            })
            .await;
        decode_response(res)
    }

    pub(super) fn render_plugin_browser(
        &mut self,
        f: &mut Frame<'_>,
        area: Rect,
        mouse: &mut MouseLayer,
    ) {
        let Some(browser) = self.plugin_browser.as_mut() else {
            return;
        };
        render_plugin_browser(f, area, browser, self.theme, mouse);
    }
}

pub(super) use render::render_plugin_browser;
use render::variant_key_for;
