use std::net::SocketAddr;

use qrcode::QrCode;
use qrcode::render::unicode;
use serde::{Deserialize, Serialize};

use super::token::base64_url_no_pad;
use super::{REMOTE_PROTOCOL, RemoteServerHandle};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemotePairingPayload {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub url: String,
    pub headers: std::collections::BTreeMap<String, String>,
    pub subprotocols: Vec<String>,
    pub workspace: Option<String>,
}

pub fn pairing_payload(
    url: String,
    token: &str,
    workspace: Option<String>,
) -> RemotePairingPayload {
    let mut headers = std::collections::BTreeMap::new();
    headers.insert("Authorization".to_string(), format!("Bearer {token}"));
    RemotePairingPayload {
        kind: REMOTE_PROTOCOL.to_string(),
        name: "Roder Go".to_string(),
        url,
        headers,
        subprotocols: vec![REMOTE_PROTOCOL.to_string(), format!("bearer.{token}")],
        workspace,
    }
}

pub fn pairing_deep_link(payload: &RemotePairingPayload) -> anyhow::Result<String> {
    let json = serde_json::to_vec(payload)?;
    Ok(format!(
        "roder://connect?payload={}",
        base64_url_no_pad(&json)
    ))
}

/// Build the 1-click pairing web URL served by this app-server. The token lives
/// only in the URL fragment (after `#`), so the server itself never receives it;
/// the loaded Chrome extension reads `location.hash` and auto-configures.
pub fn pairing_web_url(listen_addr: SocketAddr, token: &str) -> String {
    let port = listen_addr.port();
    let endpoint = format!("ws://127.0.0.1:{port}");
    let payload = serde_json::json!({
        "endpoint": endpoint,
        "token": token,
    });
    let encoded = base64_url_no_pad(
        serde_json::to_string(&payload)
            .unwrap_or_default()
            .as_bytes(),
    );
    format!("http://127.0.0.1:{port}/pair#roder-pair={encoded}")
}

pub fn render_terminal_pairing(handle: &RemoteServerHandle) -> String {
    let qr = render_pairing_qr(&handle.pairing_url)
        .unwrap_or_else(|err| format!("QR unavailable: {err}"));
    format!(
        "Remote app-server listening\n\n{}\nurls:\n{}\ntoken: {}\nconnect: {}\n",
        qr,
        handle
            .connect_urls
            .iter()
            .map(|url| format!("  {url}"))
            .collect::<Vec<_>>()
            .join("\n"),
        handle.token_preview,
        handle.pairing_url
    )
}

pub fn render_pairing_qr(pairing_url: &str) -> anyhow::Result<String> {
    let code = QrCode::new(pairing_url.as_bytes())?;
    Ok(code
        .render::<unicode::Dense1x2>()
        .quiet_zone(true)
        .module_dimensions(2, 1)
        .build())
}
