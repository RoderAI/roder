use std::sync::Arc;

use roder_api::events::EventEnvelope;
use roder_app_server::AppServer;
use roder_app_server::remote::{
    RemoteServerController, RemoteServerHandle, RemoteServerOptions, RemoteToken,
    listen_remote_websocket_controller, pairing, render_pairing_qr,
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemotePanelSnapshot {
    pub running: bool,
    pub connect_urls: Vec<String>,
    pub token_preview: Option<String>,
    pub pairing_url: Option<String>,
    pub pair_url: Option<String>,
    pub pairing_qr: Option<String>,
    pub connected_clients: usize,
    pub tls_warning: Option<String>,
}

pub struct RemotePanelController {
    app_server: Option<Arc<AppServer>>,
    attached: Option<(roder_app_server::RemoteAppClient, RemotePanelSnapshot)>,
    listen: String,
    workspace: Option<String>,
    server: Option<RemoteServerController>,
    token: Option<RemoteToken>,
    connected_clients: usize,
    #[cfg(test)]
    pairing_path: Option<std::path::PathBuf>,
}

impl RemotePanelController {
    pub fn new(app_server: impl Into<Option<Arc<AppServer>>>, workspace: Option<String>) -> Self {
        Self::with_listen(app_server, "ws://0.0.0.0:0".to_string(), workspace)
    }

    pub fn with_listen(
        app_server: impl Into<Option<Arc<AppServer>>>,
        listen: String,
        workspace: Option<String>,
    ) -> Self {
        Self {
            app_server: app_server.into(),
            attached: None,
            listen,
            workspace,
            server: None,
            token: None,
            connected_clients: 0,
            #[cfg(test)]
            pairing_path: None,
        }
    }

    #[cfg(test)]
    pub(super) fn with_pairing_path(mut self, path: std::path::PathBuf) -> Self {
        self.pairing_path = Some(path);
        self
    }

    pub(super) async fn attach(
        &mut self,
        client: roder_app_server::RemoteAppClient,
    ) -> anyhow::Result<()> {
        self.attached = Some((client, RemotePanelSnapshot::stopped()));
        self.update_attached("status").await
    }
    async fn update_attached(&mut self, action: &str) -> anyhow::Result<()> {
        let (client, snapshot) = self
            .attached
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("Missing daemon connection"))?;
        let response = client
            .request(roder_protocol::JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(1.into()),
                method: "desktop/pairing".into(),
                params: Some(serde_json::json!({"action":action})),
            })
            .await;
        *snapshot = super::decode_response(response)?;
        Ok(())
    }
    pub(super) fn is_attached(&self) -> bool {
        self.attached.is_some()
    }
    pub fn is_running(&self) -> bool {
        self.attached
            .as_ref()
            .map_or_else(|| self.server.is_some(), |(_, s)| s.running)
    }

    pub fn listener_snapshot(&self) -> RemotePanelSnapshot {
        self.server
            .as_ref()
            .map(|server| {
                RemotePanelSnapshot::from_handle(server.handle(), server.connected_clients())
            })
            .unwrap_or_else(RemotePanelSnapshot::stopped)
    }
    pub(super) async fn refresh_attached(&mut self) {
        if self.is_attached() {
            let _ = self.update_attached("status").await;
        }
    }
    pub fn snapshot(&self) -> RemotePanelSnapshot {
        if let Some((_, snapshot)) = &self.attached {
            return snapshot.clone();
        }
        self.server
            .as_ref()
            .map(|server| RemotePanelSnapshot::from_handle(server.handle(), self.connected_clients))
            .unwrap_or_else(RemotePanelSnapshot::stopped)
    }

    /// Start the listener on the pairing a browser extension may already hold.
    ///
    /// A paired extension stores one endpoint + token and reconnects to it by
    /// itself, so minting a fresh token and taking a fresh OS-assigned port on
    /// every start would silently break that pairing and force the user through
    /// `/pair` again after each restart. Both are persisted and reused; if the
    /// remembered port is taken (another Roder already has it), a secondary
    /// listener uses an ephemeral port without replacing the stored pairing.
    pub async fn start(&mut self) -> anyhow::Result<()> {
        if self.attached.is_some() {
            return self.update_attached("start").await;
        }
        #[cfg(test)]
        if let Some(path) = self.pairing_path.clone() {
            return self
                .start_with_pairing(pairing::load_or_create_at(&path)?, |port| {
                    pairing::remember_port_at(&path, port)
                })
                .await;
        }
        let stored = pairing::load_or_create()?;
        self.start_with_pairing(stored, pairing::remember_port)
            .await
    }

    async fn start_with_pairing(
        &mut self,
        stored: pairing::PersistedPairing,
        remember_port: impl FnOnce(u16) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let token = pairing::token_of(&stored)?;
        if stored.port != 0 && self.listen_is_default() {
            let pinned = format!("ws://127.0.0.1:{}", stored.port);
            let previous = std::mem::replace(&mut self.listen, pinned);
            match self.start_with_token(token.clone()).await {
                Ok(()) => return self.remember_bound_port_with(remember_port),
                Err(error) => {
                    self.listen = previous;
                    if !pairing_port_is_occupied(&error) {
                        return Err(error);
                    }
                    // The extension still reconnects to the primary instance.
                    // Never promote a secondary instance's temporary endpoint.
                    return self.start_with_token(token).await;
                }
            }
        }
        self.start_with_token(token).await?;
        self.remember_bound_port_with(remember_port)
    }

    /// True when the listen address is the default "any port" form, i.e. the
    /// user has not pinned one themselves with `--listen`.
    fn listen_is_default(&self) -> bool {
        self.listen.ends_with(":0")
    }

    /// Persist the port the listener actually bound so the next run reuses it.
    fn remember_bound_port(&self) -> anyhow::Result<()> {
        #[cfg(test)]
        if let Some(path) = self.pairing_path.as_ref() {
            return self.remember_bound_port_with(|port| pairing::remember_port_at(path, port));
        }
        self.remember_bound_port_with(pairing::remember_port)
    }

    fn remember_bound_port_with(
        &self,
        remember_port: impl FnOnce(u16) -> anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        if !self.listen_is_default() && !self.listen.starts_with("ws://127.0.0.1:") {
            return Ok(());
        }
        if let Some(server) = self.server.as_ref() {
            remember_port(server.handle().listen_addr.port())?;
        }
        Ok(())
    }

    /// Mint a new token, invalidating every paired browser, and restart on it.
    pub async fn rotate_pairing(&mut self) -> anyhow::Result<()> {
        if self.attached.is_some() {
            return self.update_attached("rotate").await;
        }
        let rotated = self.rotate_stored_pairing()?;
        let token = pairing::token_of(&rotated)?;
        self.start_with_token(token).await?;
        self.remember_bound_port()
    }

    fn rotate_stored_pairing(&self) -> anyhow::Result<pairing::PersistedPairing> {
        #[cfg(test)]
        if let Some(path) = self.pairing_path.as_ref() {
            return pairing::rotate_at(path);
        }
        pairing::rotate()
    }

    pub async fn start_with_token(&mut self, token: RemoteToken) -> anyhow::Result<()> {
        if self.server.is_some() {
            self.stop().await?;
        }
        let server = listen_remote_websocket_controller(
            self.app_server
                .clone()
                .ok_or_else(|| anyhow::anyhow!("Remote pairing is owned by the attached daemon"))?,
            RemoteServerOptions {
                listen: self.listen.clone(),
                token: token.clone(),
                token_ttl: None,
                allowed_origins: Vec::new(),
                print_qr: true,
                workspace: self.workspace.clone(),
            },
        )
        .await?;
        self.server = Some(server);
        self.token = Some(token);
        self.connected_clients = 0;
        Ok(())
    }

    pub async fn regenerate_token(&mut self, token: RemoteToken) -> anyhow::Result<()> {
        self.start_with_token(token).await
    }

    pub async fn stop(&mut self) -> anyhow::Result<()> {
        if self.attached.is_some() {
            return self.update_attached("stop").await;
        }
        if let Some(server) = self.server.take() {
            server.stop().await?;
        }
        self.token = None;
        self.connected_clients = 0;
        Ok(())
    }

    pub fn copy_url(&self) -> Option<String> {
        self.snapshot().connect_urls.into_iter().next()
    }

    pub fn copy_auth_header(&self) -> Option<String> {
        self.token
            .as_ref()
            .map(|token| format!("Authorization: Bearer {}", token.secret()))
    }

    pub fn apply_event(&mut self, envelope: &EventEnvelope) {
        match envelope.kind.as_str() {
            "remote/clientConnected" if self.server.is_some() => {
                self.connected_clients = self.connected_clients.saturating_add(1);
            }
            "remote/clientDisconnected" if self.server.is_some() => {
                self.connected_clients = self.connected_clients.saturating_sub(1);
            }
            _ => {}
        }
    }
}

fn pairing_port_is_occupied(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|error| error.kind() == std::io::ErrorKind::AddrInUse)
}

impl RemotePanelSnapshot {
    pub fn stopped() -> Self {
        Self {
            running: false,
            connect_urls: Vec::new(),
            token_preview: None,
            pairing_url: None,
            pair_url: None,
            pairing_qr: None,
            connected_clients: 0,
            tls_warning: None,
        }
    }

    pub fn from_handle(handle: &RemoteServerHandle, connected_clients: usize) -> Self {
        let mut connect_urls = handle.connect_urls.clone();
        connect_urls.sort_by_key(|url| (remote_url_rank(url), url.clone()));
        Self {
            running: true,
            connect_urls,
            token_preview: Some(handle.token_preview.clone()),
            pairing_url: Some(handle.pairing_url.clone()),
            pair_url: Some(handle.pair_url.clone()),
            pairing_qr: render_pairing_qr(&handle.pairing_url).ok(),
            connected_clients,
            tls_warning: handle
                .connect_urls
                .iter()
                .any(|url| !url.starts_with("ws://127.") && !url.starts_with("ws://[::1]"))
                .then_some(
                    "LAN remote app-server uses bearer auth without TLS; prefer Tailscale or a trusted network."
                        .to_string(),
                ),
        }
    }
}

pub fn render_remote_panel_lines(snapshot: &RemotePanelSnapshot) -> Vec<String> {
    if !snapshot.running {
        return vec![
            "Remote app-server: stopped".to_string(),
            "Start remote mode to pair a phone or another local client.".to_string(),
        ];
    }

    let mut lines = vec![
        "Remote app-server: running".to_string(),
        format!("Connected clients: {}", snapshot.connected_clients),
    ];
    if let Some(preview) = snapshot.token_preview.as_ref() {
        lines.push(format!("Token: {preview}"));
    }
    lines.extend(
        snapshot
            .connect_urls
            .iter()
            .map(|url| format!("URL: {url}")),
    );
    if let Some(pairing_url) = snapshot.pairing_url.as_ref() {
        lines.push(format!("Pairing: {pairing_url}"));
    }
    if let Some(pair_url) = snapshot.pair_url.as_ref() {
        lines.push(format!("pair: {pair_url}"));
    }
    if let Some(pairing_qr) = snapshot.pairing_qr.as_ref() {
        lines.push("QR:".to_string());
        lines.extend(pairing_qr.lines().map(ToString::to_string));
    }
    if let Some(warning) = snapshot.tls_warning.as_ref() {
        lines.push(format!("Warning: {warning}"));
    }
    lines
}

fn remote_url_rank(url: &str) -> u8 {
    if url
        .strip_prefix("ws://100.")
        .and_then(|rest| rest.split('.').next())
        .and_then(|octet| octet.parse::<u8>().ok())
        .is_some_and(|octet| (64..=127).contains(&octet))
    {
        0
    } else if url.starts_with("ws://127.") || url.starts_with("ws://[::1]") {
        2
    } else {
        1
    }
}

#[cfg(test)]
#[path = "remote_pairing_tests.rs"]
mod pairing_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use roder_api::events::{
        EventSource, RemoteClientConnected, RemoteClientDisconnected, RoderEvent,
    };
    use roder_core::Runtime;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};
    use time::OffsetDateTime;

    fn app_server() -> Arc<AppServer> {
        Arc::new(AppServer::new(Arc::new(
            Runtime::fake().expect("fake runtime"),
        )))
    }

    #[test]
    fn remote_panel_redacts_full_token_and_warns_for_lan_url() {
        let handle = RemoteServerHandle {
            listen_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4545),
            connect_urls: vec!["ws://192.168.1.20:4545".to_string()],
            token_preview: "secr...oken".to_string(),
            pairing_url: "roder://connect?payload=redacted-fixture".to_string(),
            pair_url: "http://127.0.0.1:4545/pair#roder-pair=redacted".to_string(),
        };
        let snapshot = RemotePanelSnapshot::from_handle(&handle, 2);
        let rendered = render_remote_panel_lines(&snapshot).join("\n");

        assert!(rendered.contains("Remote app-server: running"));
        assert!(rendered.contains("Connected clients: 2"));
        assert!(rendered.contains("secr...oken"));
        assert!(rendered.contains("without TLS"));
        assert!(!rendered.contains("secret-token"));
    }

    #[test]
    fn stopped_remote_panel_has_clear_status() {
        let rendered = render_remote_panel_lines(&RemotePanelSnapshot::stopped()).join("\n");

        assert!(rendered.contains("Remote app-server: stopped"));
    }

    #[test]
    fn remote_panel_prefers_tailscale_urls_before_lan_and_loopback() {
        let handle = RemoteServerHandle {
            listen_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 4545),
            connect_urls: vec![
                "ws://127.0.0.1:4545".to_string(),
                "ws://192.168.1.20:4545".to_string(),
                "ws://100.90.80.70:4545".to_string(),
            ],
            token_preview: "secr...oken".to_string(),
            pairing_url: "roder://connect?payload=redacted-fixture".to_string(),
            pair_url: "http://127.0.0.1:4545/pair#roder-pair=redacted".to_string(),
        };
        let snapshot = RemotePanelSnapshot::from_handle(&handle, 0);

        assert_eq!(
            snapshot.connect_urls,
            vec![
                "ws://100.90.80.70:4545",
                "ws://192.168.1.20:4545",
                "ws://127.0.0.1:4545",
            ]
        );
    }

    #[tokio::test]
    async fn remote_panel_controller_starts_stops_regenerates_and_copies_pairing_values() {
        let mut controller = RemotePanelController::with_listen(
            app_server(),
            "ws://127.0.0.1:0".to_string(),
            Some("/tmp/roder".to_string()),
        );

        controller
            .start_with_token(RemoteToken::new("first-secret-token".to_string()).unwrap())
            .await
            .unwrap();
        assert!(controller.is_running());
        let first_url = controller.copy_url().expect("running controller has url");
        assert!(first_url.starts_with("ws://127.0.0.1:"));
        assert_eq!(
            controller.copy_auth_header().as_deref(),
            Some("Authorization: Bearer first-secret-token")
        );

        controller.apply_event(&remote_event(RoderEvent::RemoteClientConnected(
            RemoteClientConnected {
                remote_addr: Some("127.0.0.1:50000".to_string()),
                timestamp: OffsetDateTime::now_utc(),
            },
        )));
        let rendered = render_remote_panel_lines(&controller.snapshot()).join("\n");
        assert!(rendered.contains("Connected clients: 1"));
        assert!(rendered.contains("URL: ws://127.0.0.1:"));
        assert!(rendered.contains("Pairing: roder://connect?payload="));
        assert!(rendered.contains("Token: firs...oken"));
        controller.apply_event(&remote_event(RoderEvent::RemoteClientDisconnected(
            RemoteClientDisconnected {
                remote_addr: Some("127.0.0.1:50000".to_string()),
                timestamp: OffsetDateTime::now_utc(),
            },
        )));
        assert_eq!(controller.snapshot().connected_clients, 0);

        controller
            .regenerate_token(RemoteToken::new("second-secret-token".to_string()).unwrap())
            .await
            .unwrap();
        assert_eq!(
            controller.copy_auth_header().as_deref(),
            Some("Authorization: Bearer second-secret-token")
        );
        assert_eq!(controller.snapshot().connected_clients, 0);

        controller.stop().await.unwrap();

        assert!(!controller.is_running());
        assert!(controller.copy_url().is_none());
        assert!(controller.copy_auth_header().is_none());
        assert_eq!(controller.snapshot(), RemotePanelSnapshot::stopped());
    }

    fn remote_event(event: RoderEvent) -> EventEnvelope {
        EventEnvelope {
            event_id: "event-test".to_string(),
            seq: 1,
            timestamp: OffsetDateTime::now_utc(),
            source: EventSource::AppServer,
            kind: event.kind().to_string(),
            thread_id: None,
            turn_id: None,
            event,
        }
    }
}
