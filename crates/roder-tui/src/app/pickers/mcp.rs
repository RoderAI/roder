//! The MCP server screens of the menu, also opened by `/mcp`.
//!
//! Requests run in the background, and the list refreshes while it is open, so
//! connecting and signing in show up as they happen.

use roder_api::mcp_servers::{McpServerInfo, McpServerLogin, McpServerSource, McpServerStatus};
use roder_protocol::{McpServerLoginResult, McpServersListResult};
use tokio::task::JoinHandle;

use super::super::*;

const REFRESH: Duration = Duration::from_secs(1);
/// Text that fits a menu row at its full width.
const NOTE_WIDTH: usize = 64;

#[derive(Default)]
pub(in crate::app) struct McpMenu {
    list: Option<McpServersListResult>,
    /// The server whose screen is open.
    open: Option<String>,
    /// Opened by `/mcp`, so leaving the list closes the menu.
    direct: bool,
    /// Removing a server takes a second Enter.
    confirm_remove: bool,
    /// The server being signed in to, watched even after the menu closes.
    signing_in: Option<String>,
    request: Option<Request>,
    next_refresh: Option<Instant>,
}

struct Request {
    /// The user asked for this one, so its error is shown.
    action: bool,
    task: JoinHandle<anyhow::Result<Reply>>,
}

enum Reply {
    Servers(McpServersListResult),
    SignIn { name: String, url: String },
}

impl Drop for Request {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum McpAction {
    SignIn,
    OpenSignInPage,
    SignOut,
    Approve,
    TurnOn,
    TurnOff,
    Reconnect,
    Remove { confirmed: bool },
}

impl McpAction {
    pub(in crate::app) fn label(self) -> &'static str {
        match self {
            Self::SignIn => "Sign in",
            Self::OpenSignInPage => "Open the sign-in page again",
            Self::SignOut => "Sign out",
            Self::Approve => "Allow this project server and turn it on",
            Self::TurnOn => "Turn on",
            Self::TurnOff => "Turn off",
            Self::Reconnect => "Reconnect",
            Self::Remove { confirmed: false } => "Remove",
            Self::Remove { confirmed: true } => "Remove: press Enter again to confirm",
        }
    }
}

pub(in crate::app) fn mcp_server_label(server: &McpServerInfo) -> String {
    let status = match server.status {
        McpServerStatus::Disabled => "off".to_string(),
        McpServerStatus::NeedsApproval => "off, needs your approval".to_string(),
        McpServerStatus::Connecting => "connecting…".to_string(),
        McpServerStatus::NeedsLogin => "needs sign-in".to_string(),
        McpServerStatus::SigningIn => "signing in…".to_string(),
        McpServerStatus::Connected => match server.tools.len() {
            1 => "1 tool".to_string(),
            count => format!("{count} tools"),
        },
        McpServerStatus::Failed => "failed".to_string(),
    };
    let source = match server.source {
        McpServerSource::User => "",
        McpServerSource::Project => " (project)",
        McpServerSource::BuiltIn => " (built in)",
    };
    format!("{}{source} - {status}", server.name)
}

fn server_actions(server: &McpServerInfo, confirm_remove: bool) -> Vec<McpAction> {
    let mut actions = Vec::new();
    match server.status {
        McpServerStatus::NeedsLogin => actions.push(McpAction::SignIn),
        McpServerStatus::SigningIn => actions.push(McpAction::OpenSignInPage),
        _ => {}
    }
    let editable = server.source != McpServerSource::BuiltIn;
    if editable && !server.enabled {
        actions.push(match server.status {
            McpServerStatus::NeedsApproval => McpAction::Approve,
            _ => McpAction::TurnOn,
        });
    }
    if server.enabled {
        actions.push(McpAction::Reconnect);
    }
    if server.login == McpServerLogin::SignedIn {
        actions.push(McpAction::SignOut);
    }
    if editable && server.enabled {
        actions.push(McpAction::TurnOff);
    }
    if editable {
        actions.push(McpAction::Remove {
            confirmed: confirm_remove,
        });
    }
    actions
}

fn notes(text: &str) -> impl Iterator<Item = ProviderMenuItem> {
    let mut lines = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let mut row = String::new();
        for word in line.split_whitespace() {
            if !row.is_empty() && row.chars().count() + word.chars().count() >= NOTE_WIDTH {
                lines.push(std::mem::take(&mut row));
            }
            if !row.is_empty() {
                row.push(' ');
            }
            row.push_str(word);
        }
        lines.push(row);
    }
    lines.into_iter().map(ProviderMenuItem::McpNote)
}

impl McpMenu {
    fn list_items(&self, roder_backend: bool) -> Vec<ProviderMenuItem> {
        let mut items = Vec::new();
        if !roder_backend {
            items.extend(notes(
                "These servers are for the Roder backend. The current backend has its own.",
            ));
        }
        match &self.list {
            None => items.extend(notes("Loading…")),
            Some(list) => {
                for problem in &list.problems {
                    items.extend(notes(&format!("Cannot read {problem}")));
                }
                if list.servers.is_empty() && list.problems.is_empty() {
                    items.extend(notes("No MCP servers yet."));
                }
                items.extend(
                    list.servers
                        .iter()
                        .cloned()
                        .map(ProviderMenuItem::McpServer),
                );
            }
        }
        items.push(ProviderMenuItem::McpAdd);
        items.push(ProviderMenuItem::Back);
        items
    }

    fn server(&self, name: &str) -> Option<&McpServerInfo> {
        let servers = &self.list.as_ref()?.servers;
        servers.iter().find(|server| server.name == name)
    }

    fn server_items(&self, server: &McpServerInfo) -> Vec<ProviderMenuItem> {
        let mut items: Vec<_> = notes(&server.target).collect();
        if !server.variables.is_empty() {
            let variables = server.variables.join(", ");
            items.extend(notes(&format!("Environment variables: {variables}")));
        }
        if let Some(error) = &server.error {
            items.extend(notes(error));
        }
        items.extend(
            server_actions(server, self.confirm_remove)
                .into_iter()
                .map(ProviderMenuItem::McpAction),
        );
        items.push(ProviderMenuItem::Back);
        if !server.tools.is_empty() {
            items.push(ProviderMenuItem::Section("Tools".to_string()));
            items.extend(server.tools.iter().cloned().map(ProviderMenuItem::McpTool));
        }
        items
    }
}

impl<C: AppClient> TuiApp<C> {
    pub(in crate::app) fn run_mcp_slash_command(&mut self, args: &str) {
        self.open_provider_popup();
        self.open_mcp_servers();
        self.mcp.direct = true;
        let name = args.trim();
        if !name.is_empty() {
            self.open_mcp_server(name.to_string());
        }
    }

    pub(in crate::app) fn open_mcp_servers(&mut self) {
        let from = self.mcp.open.take();
        self.provider_popup_screen = ProviderPopupScreen::McpServers;
        self.provider_menu_filter.clear();
        self.mcp.direct = false;
        self.mcp.next_refresh = None;
        self.provider_menu_items = self.mcp_items();
        let index = self
            .provider_menu_items
            .iter()
            .position(|item| {
                matches!(item, ProviderMenuItem::McpServer(server) if Some(&server.name) == from.as_ref())
            })
            .or_else(|| first_selectable_provider_menu_index(&self.provider_menu_items));
        self.select_provider_menu_index(index);
    }

    pub(in crate::app) fn open_mcp_server(&mut self, name: String) {
        self.provider_popup_screen = ProviderPopupScreen::McpServer;
        self.provider_menu_filter.clear();
        self.mcp.confirm_remove = false;
        self.mcp.open = Some(name);
        self.provider_menu_items = self.mcp_items();
        let first = first_selectable_provider_menu_index(&self.provider_menu_items);
        self.select_provider_menu_index(first);
    }

    /// Back from either MCP screen.
    pub(in crate::app) fn leave_mcp_screen(&mut self) {
        let direct = self.mcp.direct;
        if self.provider_popup_screen == ProviderPopupScreen::McpServer {
            self.open_mcp_servers();
            self.mcp.direct = direct;
        } else if direct {
            self.show_provider_popup = false;
        } else {
            self.open_main_provider_menu();
        }
    }

    pub(in crate::app) fn mcp_screen_title(&self) -> String {
        match &self.mcp.open {
            Some(name) => format!(" MCP server {name} (Enter select, Esc back) "),
            None if self.mcp.direct => " MCP servers (Enter select, Esc close) ".to_string(),
            None => " MCP servers (Enter select, Esc back) ".to_string(),
        }
    }

    fn mcp_items(&self) -> Vec<ProviderMenuItem> {
        let Some(name) = &self.mcp.open else {
            let roder_backend = self.agent_backend == AgentBackendChoice::Roder;
            return self.mcp.list_items(roder_backend);
        };
        match self.mcp.server(name) {
            Some(server) => self.mcp.server_items(server),
            None => {
                let text = match self.mcp.list {
                    Some(_) => format!("There is no MCP server named {name}."),
                    None => "Loading…".to_string(),
                };
                notes(&text).chain([ProviderMenuItem::Back]).collect()
            }
        }
    }

    /// Lets the agent do it: the roder-config skill knows how.
    pub(in crate::app) fn start_adding_mcp_server(&mut self) {
        self.show_provider_popup = false;
        self.composer = composer_textarea(self.theme);
        self.composer
            .insert_str("Add this MCP server to Roder with the roder-config skill: ");
    }

    pub(in crate::app) fn run_mcp_action(&mut self, action: McpAction) {
        let Some(server) = self
            .mcp
            .open
            .as_ref()
            .and_then(|name| self.mcp.server(name))
        else {
            return;
        };
        let name = server.name.clone();
        let auth_url = server.auth_url.clone();
        let params = serde_json::json!({ "name": name });
        let (method, params) = match action {
            McpAction::OpenSignInPage => {
                if let Some(url) = auth_url {
                    self.show_sign_in_page(&name, &url);
                }
                return;
            }
            McpAction::Remove { confirmed: false } => {
                self.mcp.confirm_remove = true;
                self.refresh_mcp_screen();
                return;
            }
            McpAction::SignIn => ("mcp/servers/login", params),
            McpAction::SignOut => ("mcp/servers/logout", params),
            McpAction::Reconnect => ("mcp/servers/reconnect", params),
            McpAction::Remove { confirmed: true } => ("mcp/servers/remove", params),
            McpAction::Approve | McpAction::TurnOn | McpAction::TurnOff => (
                "mcp/servers/setEnabled",
                serde_json::json!({ "name": name, "enabled": action != McpAction::TurnOff }),
            ),
        };
        if self
            .mcp
            .request
            .as_ref()
            .is_some_and(|request| request.action)
        {
            return;
        }
        self.mcp.confirm_remove = false;
        self.request_mcp(method, Some(params), true);
        if matches!(action, McpAction::Remove { .. }) {
            self.leave_mcp_screen();
        }
    }

    fn request_mcp(
        &mut self,
        method: &'static str,
        params: Option<serde_json::Value>,
        action: bool,
    ) {
        let client = self.client.clone();
        let task = tokio::spawn(async move {
            let name = params.as_ref().and_then(|params| params["name"].as_str());
            let name = name.unwrap_or_default().to_string();
            let response = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".into(),
                    id: Some(serde_json::json!(method)),
                    method: method.into(),
                    params,
                })
                .await;
            if method == "mcp/servers/login" {
                let url = decode_response::<McpServerLoginResult>(response)?.auth_url;
                return Ok(Reply::SignIn { name, url });
            }
            decode_response(response).map(Reply::Servers)
        });
        self.mcp.request = Some(Request { action, task });
    }

    /// Applies answers and keeps the open screen current.
    pub(in crate::app) async fn poll_mcp(&mut self, now: Instant) -> bool {
        let open = self.show_provider_popup
            && matches!(
                self.provider_popup_screen,
                ProviderPopupScreen::McpServers | ProviderPopupScreen::McpServer
            );
        let Some(request) = &mut self.mcp.request else {
            let due = self.mcp.next_refresh.is_none_or(|at| now >= at);
            if due && (open || self.mcp.signing_in.is_some()) {
                self.request_mcp("mcp/servers/list", None, false);
            }
            return false;
        };
        if !request.task.is_finished() {
            return false;
        }
        let action = request.action;
        let reply = (&mut request.task).await;
        self.mcp.request = None;
        self.mcp.next_refresh = Some(now + REFRESH);
        match reply.map_err(anyhow::Error::from).and_then(|reply| reply) {
            Ok(Reply::Servers(list)) => {
                let first = self.mcp.list.replace(list).is_none();
                if first && open && self.provider_menu_filter.is_empty() {
                    // Until now only the rows below the servers were there.
                    self.provider_state.select(None);
                }
                self.report_finished_sign_in();
            }
            Ok(Reply::SignIn { name, url }) => {
                self.show_sign_in_page(&name, &url);
                self.mcp.signing_in = Some(name);
                self.mcp.next_refresh = None;
            }
            Err(error) if action => self.record_error(format!("MCP: {error}")),
            Err(error) => {
                self.mcp.signing_in = None;
                self.mcp.list = Some(McpServersListResult {
                    servers: Vec::new(),
                    problems: vec![format!("MCP servers: {error}")],
                });
            }
        }
        if open {
            self.refresh_mcp_screen();
        }
        true
    }

    fn show_sign_in_page(&mut self, name: &str, url: &str) {
        // The address is shown too, for when no browser opens.
        let _ = crate::browser::open_url_on_this_machine(url);
        self.timeline.push_system(format!(
            "Sign in to {name} in your browser. If it did not open, go to: {url}"
        ));
    }

    fn report_finished_sign_in(&mut self) {
        let Some(name) = self.mcp.signing_in.clone() else {
            return;
        };
        let message = match self.mcp.server(&name) {
            Some(server) => match server.status {
                McpServerStatus::SigningIn | McpServerStatus::Connecting => return,
                McpServerStatus::Connected => {
                    format!("Signed in to {name}: {} tools ready.", server.tools.len())
                }
                _ => {
                    let reason = server.error.as_deref().unwrap_or("try again from /mcp");
                    format!("Sign-in to {name} did not work: {reason}")
                }
            },
            None => format!("{name} was removed before the sign-in finished."),
        };
        self.mcp.signing_in = None;
        self.timeline.push_terminal_notice(message);
    }

    /// Redraws the open MCP screen from the latest list, keeping the row the
    /// user is on.
    fn refresh_mcp_screen(&mut self) {
        let before = self.provider_state.selected();
        let current = before.and_then(|index| {
            let items = self.filtered_provider_menu_items();
            items.get(index).map(row_key)
        });
        self.provider_menu_items = self.mcp_items();
        let items = self.filtered_provider_menu_items();
        let row = current.and_then(|key| items.iter().position(|item| row_key(item) == key));
        // An action that is done gives way to another; start from the top.
        let row = row.or_else(|| first_selectable_provider_menu_index(&items));
        self.select_provider_menu_index(row);
    }
}

/// Identifies a row while its status text changes.
fn row_key(item: &ProviderMenuItem) -> String {
    match item {
        ProviderMenuItem::McpServer(server) => format!("server {}", server.name),
        ProviderMenuItem::McpAction(McpAction::Remove { .. }) => "remove".to_string(),
        _ => item.label(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::test_app;

    fn server(name: &str, status: McpServerStatus) -> McpServerInfo {
        McpServerInfo {
            name: name.into(),
            source: McpServerSource::User,
            path: None,
            target: "https://a.example/mcp".into(),
            variables: Vec::new(),
            enabled: !matches!(
                status,
                McpServerStatus::Disabled | McpServerStatus::NeedsApproval
            ),
            status,
            error: None,
            login: McpServerLogin::None,
            auth_url: None,
            tools: vec!["search".into()],
        }
    }

    fn labels(items: &[ProviderMenuItem]) -> Vec<String> {
        items.iter().map(ProviderMenuItem::label).collect()
    }

    #[test]
    fn each_state_offers_what_helps() {
        use McpServerStatus as Status;
        for (status, first) in [
            (Status::NeedsLogin, McpAction::SignIn),
            (Status::SigningIn, McpAction::OpenSignInPage),
            (Status::Disabled, McpAction::TurnOn),
            (Status::NeedsApproval, McpAction::Approve),
            (Status::Failed, McpAction::Reconnect),
        ] {
            assert_eq!(server_actions(&server("a", status), false)[0], first);
        }
        let mut built_in = server("a", Status::Connected);
        built_in.source = McpServerSource::BuiltIn;
        assert_eq!(server_actions(&built_in, false), [McpAction::Reconnect]);
    }

    #[tokio::test]
    async fn a_refresh_keeps_the_highlighted_server_and_shows_its_new_state() {
        let mut app = test_app();
        app.run_mcp_slash_command("");
        app.mcp.list = Some(McpServersListResult {
            servers: vec![
                server("alpha", McpServerStatus::Connected),
                server("beta", McpServerStatus::Connecting),
            ],
            problems: Vec::new(),
        });
        app.refresh_mcp_screen();
        app.select_provider_menu_index(Some(1));

        app.mcp.list.as_mut().unwrap().servers = vec![
            server("aaa", McpServerStatus::Failed),
            server("alpha", McpServerStatus::Connected),
            server("beta", McpServerStatus::NeedsLogin),
        ];
        app.refresh_mcp_screen();
        assert_eq!(app.provider_state.selected(), Some(2));
        assert_eq!(labels(&app.provider_menu_items)[2], "beta - needs sign-in");

        app.select_current_provider_menu_item().await;
        assert_eq!(app.provider_popup_screen, ProviderPopupScreen::McpServer);
        assert_eq!(
            app.provider_menu_items[app.provider_state.selected().unwrap()].label(),
            "Sign in"
        );
        app.close_or_back_provider_popup().await;
        assert_eq!(app.provider_popup_screen, ProviderPopupScreen::McpServers);
        assert_eq!(app.provider_state.selected(), Some(2));
        app.close_or_back_provider_popup().await;
        assert!(!app.show_provider_popup);
    }

    #[tokio::test]
    async fn removing_asks_once_more() {
        let mut app = test_app();
        app.run_mcp_slash_command("alpha");
        app.mcp.list = Some(McpServersListResult {
            servers: vec![server("alpha", McpServerStatus::Disabled)],
            problems: Vec::new(),
        });
        app.refresh_mcp_screen();
        app.run_mcp_action(McpAction::Remove { confirmed: false });
        assert!(app.mcp.request.is_none());
        assert!(
            labels(&app.provider_menu_items)
                .iter()
                .any(|l| l.contains("again to confirm"))
        );
    }

    #[test]
    fn long_errors_wrap_into_rows() {
        let rows = labels(&notes(&"word ".repeat(40)).collect::<Vec<_>>());
        assert!(rows.len() > 1);
        assert!(rows.iter().all(|row| row.chars().count() <= NOTE_WIDTH));
    }
}
