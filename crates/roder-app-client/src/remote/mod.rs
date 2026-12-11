pub mod pairing;
mod pairing_ui;
mod token;

pub use pairing_ui::{
    RemotePairingPayload, pairing_deep_link, pairing_payload, pairing_web_url, render_pairing_qr,
    render_terminal_pairing,
};
pub use token::{RemoteToken, generate_remote_token, generate_remote_token_from_os};

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

pub const REMOTE_PROTOCOL: &str = "roder.remote.v1";

/// Starts a remote listener on an embedded app server.
#[async_trait]
pub trait RemoteHost: Send + Sync {
    async fn listen(
        self: Arc<Self>,
        options: RemoteServerOptions,
    ) -> anyhow::Result<RemoteServerController>;
}

#[derive(Debug, Clone)]
pub struct RemoteServerOptions {
    pub listen: String,
    pub token: RemoteToken,
    pub token_ttl: Option<time::Duration>,
    pub allowed_origins: Vec<String>,
    pub print_qr: bool,
    pub workspace: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RemoteServerHandle {
    pub listen_addr: SocketAddr,
    pub connect_urls: Vec<String>,
    pub token_preview: String,
    pub pairing_url: String,
    pub pair_url: String,
}

#[derive(Debug)]
pub struct RemoteServerController {
    handle: RemoteServerHandle,
    shutdown: oneshot::Sender<()>,
    task: JoinHandle<()>,
    clients: Arc<AtomicUsize>,
}

impl RemoteServerController {
    pub fn new(
        handle: RemoteServerHandle,
        shutdown: oneshot::Sender<()>,
        task: JoinHandle<()>,
        clients: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            handle,
            shutdown,
            task,
            clients,
        }
    }

    pub fn connected_clients(&self) -> usize {
        self.clients.load(Ordering::Relaxed)
    }

    pub fn handle(&self) -> &RemoteServerHandle {
        &self.handle
    }

    pub async fn stop(self) -> anyhow::Result<()> {
        let _ = self.shutdown.send(());
        self.task.await?;
        Ok(())
    }
}
