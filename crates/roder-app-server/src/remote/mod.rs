mod auth;
mod network;
#[cfg(test)]
mod tests;

pub use auth::RemoteAuth;
pub use network::mobile_addresses;
pub use roder_app_client::remote::*;

use std::net::SocketAddr;
use std::sync::Arc;

use futures::{SinkExt, StreamExt};
use roder_api::events::{
    RemoteAuthFailed, RemoteClientConnected, RemoteClientDisconnected, RemoteServerStarted,
    RemoteServerStopped, RoderEvent,
};
use roder_protocol::JsonRpcRequest;
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode, header};

use crate::AppServer;
use auth::{RemoteAuthBackoff, request_supports_remote_protocol};
use network::connect_urls;

#[async_trait::async_trait]
impl RemoteHost for AppServer {
    async fn listen(
        self: Arc<Self>,
        options: RemoteServerOptions,
    ) -> anyhow::Result<RemoteServerController> {
        listen_remote_websocket_controller(self, options).await
    }
}

pub async fn listen_remote_websocket(
    app_server: Arc<AppServer>,
    options: RemoteServerOptions,
) -> anyhow::Result<RemoteServerHandle> {
    let (handle, task) =
        spawn_remote_websocket(app_server, options, None, Default::default()).await?;
    drop(task);
    Ok(handle)
}

pub async fn listen_remote_websocket_controller(
    app_server: Arc<AppServer>,
    options: RemoteServerOptions,
) -> anyhow::Result<RemoteServerController> {
    let (shutdown, shutdown_rx) = oneshot::channel();
    let clients = Arc::default();
    let (handle, task) =
        spawn_remote_websocket(app_server, options, Some(shutdown_rx), Arc::clone(&clients))
            .await?;
    Ok(RemoteServerController::new(handle, shutdown, task, clients))
}

async fn spawn_remote_websocket(
    app_server: Arc<AppServer>,
    options: RemoteServerOptions,
    mut shutdown: Option<oneshot::Receiver<()>>,
    clients: Arc<std::sync::atomic::AtomicUsize>,
) -> anyhow::Result<(RemoteServerHandle, JoinHandle<()>)> {
    let bind_addr = parse_ws_listen(&options.listen)?;
    let listener = TcpListener::bind(bind_addr).await?;
    let listen_addr = listener.local_addr()?;
    let connect_urls = connect_urls(&options.listen, listen_addr);
    let payload = pairing_payload(
        connect_urls
            .first()
            .cloned()
            .unwrap_or_else(|| format!("ws://{listen_addr}")),
        options.token.secret(),
        options.workspace.clone(),
    );
    let remote_initialize_metadata = serde_json::json!({
        "authenticated": true,
        "authSchemes": ["authorization_bearer", "websocket_subprotocol_bearer"],
        "serverName": "Roder Go",
        "workspace": options.workspace.clone(),
    });
    let pairing_url = pairing_deep_link(&payload)?;
    let pair_url = pairing_web_url(listen_addr, options.token.secret());
    let handle = RemoteServerHandle {
        listen_addr,
        connect_urls,
        token_preview: options.token.preview().to_string(),
        pairing_url,
        pair_url,
    };
    app_server
        .runtime
        .bus
        .emit(RoderEvent::RemoteServerStarted(RemoteServerStarted {
            listen_addr: listen_addr.to_string(),
            connect_urls: handle.connect_urls.clone(),
            token_preview: handle.token_preview.clone(),
            timestamp: OffsetDateTime::now_utc(),
        }));
    let auth = Arc::new(RemoteAuth::enabled_until(
        &options.token,
        options.token_ttl.map(|ttl| OffsetDateTime::now_utc() + ttl),
    ));
    let auth_backoff = Arc::new(RemoteAuthBackoff::default());
    let stop_events = app_server.clone();
    let task = tokio::spawn(async move {
        // Closing a listener must revoke existing sessions as well as new
        // handshakes. Dropping the sender wakes every connection.
        let (lifetime, _) = tokio::sync::watch::channel(());
        loop {
            let accepted = if let Some(shutdown) = shutdown.as_mut() {
                tokio::select! {
                    _ = shutdown => break,
                    accepted = listener.accept() => accepted,
                }
            } else {
                listener.accept().await
            };
            let Ok((stream, peer_addr)) = accepted else {
                break;
            };
            let clients = clients.clone();
            let auth = auth.clone();
            let app_server = app_server.clone();
            let remote_initialize_metadata = remote_initialize_metadata.clone();
            let auth_backoff = auth_backoff.clone();
            let mut stopped = lifetime.subscribe();
            tokio::spawn(async move {
                let mut stream = stream;
                tokio::select! {
                    _ = stopped.changed() => return,
                    probe = respond_to_health_probe(&mut stream) => if probe { return; },
                }
                let remote_addr = peer_addr.to_string();
                let auth_events = app_server.clone();
                let auth_remote_addr = remote_addr.clone();
                #[allow(clippy::result_large_err)]
                let callback = move |request: &Request,
                                     mut response: Response|
                      -> Result<Response, ErrorResponse> {
                    if auth.verify_request(request) {
                        auth_backoff.reset(&auth_remote_addr);
                        if request_supports_remote_protocol(request) {
                            response.headers_mut().insert(
                                "Sec-WebSocket-Protocol",
                                HeaderValue::from_static(REMOTE_PROTOCOL),
                            );
                        }
                        Ok(response)
                    } else {
                        auth_events.runtime.bus.emit(RoderEvent::RemoteAuthFailed(
                            RemoteAuthFailed {
                                remote_addr: Some(auth_remote_addr.clone()),
                                timestamp: OffsetDateTime::now_utc(),
                            },
                        ));
                        let mut response = ErrorResponse::new(Some("unauthorized".to_string()));
                        *response.status_mut() = StatusCode::UNAUTHORIZED;
                        if let Some(retry_after) = auth_backoff.record_failure(&auth_remote_addr)
                            && let Ok(value) = HeaderValue::from_str(&retry_after.to_string())
                        {
                            response.headers_mut().insert(header::RETRY_AFTER, value);
                        }
                        Err(response)
                    }
                };
                let websocket = tokio::select! {
                    _ = stopped.changed() => return,
                    result = tokio_tungstenite::accept_hdr_async(stream, callback) => {
                        let Ok(websocket) = result else { return };
                        websocket
                    }
                };
                clients.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                app_server
                    .runtime
                    .bus
                    .emit(RoderEvent::RemoteClientConnected(RemoteClientConnected {
                        remote_addr: Some(remote_addr.clone()),
                        timestamp: OffsetDateTime::now_utc(),
                    }));

                // Split the socket so the connection can both answer JSON-RPC
                // requests AND push browser-bridge commands to a connected Chrome
                // extension. A writer task owns the sink; everything else enqueues
                // onto `outbound_tx`.
                let (mut ws_write, mut ws_read) = websocket.split();
                let (outbound_tx, mut outbound_rx) =
                    tokio::sync::mpsc::unbounded_channel::<Message>();
                let writer = tokio::spawn(async move {
                    while let Some(message) = outbound_rx.recv().await {
                        if ws_write.send(message).await.is_err() {
                            break;
                        }
                    }
                });

                // Forward app-server notifications (turn/item events, approval
                // requests, ...) to the remote client, mirroring the stdio
                // app-server loop. Without this, remote SDK clients can only
                // poll thread/read for progress.
                let mut notifications = app_server.subscribe_notifications();
                let notification_tx = outbound_tx.clone();
                let notification_forwarder = tokio::spawn(async move {
                    loop {
                        match notifications.recv().await {
                            Ok(notification) => {
                                let Ok(text) = serde_json::to_string(&notification) else {
                                    continue;
                                };
                                if notification_tx.send(Message::Text(text.into())).is_err() {
                                    break;
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                        }
                    }
                });

                let chrome_bridge = roder_api::chrome::bridge();
                let mut chrome_client: Option<u64> = None;

                loop {
                    let message = tokio::select! {
                        biased;
                        _ = stopped.changed() => break,
                        message = ws_read.next() => match message {
                            Some(message) => message,
                            None => break,
                        },
                    };
                    let Ok(Message::Text(text)) = message else {
                        continue;
                    };

                    // Browser-bridge frames are tagged `{ "type": ... }` and are
                    // not JSON-RPC. Route them to the Chrome bridge; on the first
                    // `hello`, register the client and forward its command stream.
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
                        && value.get("type").is_some()
                        && value.get("method").is_none()
                        && value.get("jsonrpc").is_none()
                    {
                        let kind = value.get("type").and_then(|v| v.as_str()).unwrap_or("");
                        if kind == "hello" && chrome_client.is_none() {
                            let registration =
                                chrome_bridge.register_client(Some(remote_addr.clone()), &value);
                            chrome_client = Some(registration.client_id);
                            let command_tx = outbound_tx.clone();
                            let mut commands = registration.commands;
                            tokio::spawn(async move {
                                while let Some(frame) = commands.recv().await {
                                    let Ok(text) = serde_json::to_string(&frame) else {
                                        continue;
                                    };
                                    if command_tx.send(Message::Text(text.into())).is_err() {
                                        break;
                                    }
                                }
                            });
                        }
                        chrome_bridge.ingest_frame(chrome_client, value);
                        continue;
                    }

                    let response = match serde_json::from_str::<JsonRpcRequest>(&text) {
                        Ok(request) => {
                            let is_initialize = request.method == "initialize";
                            let mut response = app_server.handle_request(request).await;
                            if is_initialize
                                && let Some(result) = response.result.as_mut()
                                && let Some(object) = result.as_object_mut()
                            {
                                object.insert(
                                    "remote".to_string(),
                                    remote_initialize_metadata.clone(),
                                );
                            }
                            response
                        }
                        Err(err) => roder_protocol::JsonRpcResponse {
                            jsonrpc: "2.0".to_string(),
                            id: None,
                            result: None,
                            error: Some(roder_protocol::JsonRpcError {
                                code: -32700,
                                message: format!("Parse error: {err}"),
                                data: None,
                            }),
                        },
                    };
                    if let Ok(text) = serde_json::to_string(&response) {
                        let _ = outbound_tx.send(Message::Text(text.into()));
                    }
                }

                if let Some(client_id) = chrome_client {
                    chrome_bridge.unregister_client(client_id);
                }
                notification_forwarder.abort();
                drop(outbound_tx);
                if stopped.has_changed().is_err() {
                    writer.abort();
                }
                let _ = writer.await;
                clients.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                app_server
                    .runtime
                    .bus
                    .emit(RoderEvent::RemoteClientDisconnected(
                        RemoteClientDisconnected {
                            remote_addr: Some(remote_addr),
                            timestamp: OffsetDateTime::now_utc(),
                        },
                    ));
            });
        }
        stop_events
            .runtime
            .bus
            .emit(RoderEvent::RemoteServerStopped(RemoteServerStopped {
                listen_addr: listen_addr.to_string(),
                timestamp: OffsetDateTime::now_utc(),
            }));
    });
    Ok((handle, task))
}

const PAIR_PAGE_HTML: &str = "<!doctype html><meta charset=utf8><title>Roder pairing</title><body style=\"font-family:system-ui;padding:2rem\"><h2 id=\"roder-pair-status\">Pairing with Roder…</h2><p>You can close this tab once it connects.</p></body>";

async fn respond_to_health_probe(stream: &mut TcpStream) -> bool {
    let mut buffer = [0_u8; 512];
    let Ok(bytes_read) = stream.peek(&mut buffer).await else {
        return false;
    };
    if is_pair_request(&buffer[..bytes_read]) {
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
            PAIR_PAGE_HTML.len(),
            PAIR_PAGE_HTML
        );
        let _ = stream.write_all(response.as_bytes()).await;
        return true;
    }
    if !is_health_probe(&buffer[..bytes_read]) {
        return false;
    }
    let response = b"HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: 3\r\nconnection: close\r\n\r\nok\n";
    let _ = stream.write_all(response).await;
    true
}

fn is_health_probe(buffer: &[u8]) -> bool {
    buffer.starts_with(b"GET /readyz HTTP/1.1\r\n")
        || buffer.starts_with(b"GET /readyz HTTP/1.0\r\n")
        || buffer.starts_with(b"GET /healthz HTTP/1.1\r\n")
        || buffer.starts_with(b"GET /healthz HTTP/1.0\r\n")
}

fn is_pair_request(buffer: &[u8]) -> bool {
    buffer.starts_with(b"GET /pair")
}

pub fn parse_ws_listen(listen: &str) -> anyhow::Result<SocketAddr> {
    let rest = listen
        .strip_prefix("ws://")
        .ok_or_else(|| anyhow::anyhow!("remote listen must start with ws://"))?;
    let addr = rest
        .parse::<SocketAddr>()
        .map_err(|err| anyhow::anyhow!("invalid websocket listen address {listen:?}: {err}"))?;
    Ok(addr)
}
