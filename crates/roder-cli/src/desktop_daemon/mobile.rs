//! Mobile sharing is explicitly enabled per daemon. Never reuse the browser
//! extension's persistent secret or bind its loopback listener to the LAN.
use super::{AppServer, connect, project_state_dir};
use anyhow::{Result, ensure};
use roder_app_server::remote::{
    RemoteServerController, RemoteServerOptions, generate_remote_token_from_os,
    listen_remote_websocket_controller, mobile_addresses,
};
use serde::{Deserialize, Serialize};
use std::{net::Ipv4Addr, path::Path, sync::Arc};

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Action {
    Status,
    Start(Ipv4Addr),
    Stop,
}

#[derive(Serialize, Deserialize)]
pub struct Pairing {
    pub addresses: Vec<Ipv4Addr>,
    pub active: Option<Active>,
}

// Contains a bearer credential: don't derive Debug or record in UI frames.
#[derive(Serialize, Deserialize)]
pub struct Active {
    pub endpoint: String,
    pub link: String,
    pub clients: usize,
}

/// Request credentials only over the pinned local control connection.
pub async fn request(project: &Path, backend: &str, action: Action) -> Result<Pairing> {
    ensure!(
        Path::new(backend)
            .file_name()
            .is_some_and(|name| name == backend),
        "Invalid backend"
    );
    let (client, _) = connect(&project_state_dir(project)?.join(backend)).await?;
    let response = client
        .request(roder_protocol::JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(1.into()),
            method: "desktop/mobile".into(),
            params: Some(serde_json::to_value(action)?),
        })
        .await;
    crate::decode_response(response)
}

pub(super) struct Listener {
    server: Arc<AppServer>,
    active: Option<RemoteServerController>,
}

impl Listener {
    pub(super) fn new(server: Arc<AppServer>) -> Self {
        Self {
            server,
            active: None,
        }
    }

    pub(super) fn connected(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|controller| controller.connected_clients() > 0)
    }

    pub(super) async fn request(&mut self, params: serde_json::Value) -> Result<serde_json::Value> {
        let pairing = self
            .apply(serde_json::from_value(params)?, mobile_addresses())
            .await?;
        Ok(serde_json::to_value(pairing)?)
    }

    async fn apply(&mut self, action: Action, addresses: Vec<Ipv4Addr>) -> Result<Pairing> {
        match action {
            Action::Status => {}
            Action::Start(ip) => {
                ensure!(
                    addresses.contains(&ip),
                    "Choose a current private network address"
                );
                ensure!(self.active.is_none(), "Mobile sharing is already running");
                self.active = Some(
                    listen_remote_websocket_controller(
                        self.server.clone(),
                        RemoteServerOptions {
                            listen: format!("ws://{ip}:0"),
                            token: generate_remote_token_from_os()?,
                            token_ttl: None,
                            allowed_origins: Vec::new(),
                            print_qr: false,
                            workspace: Some(std::env::current_dir()?.display().to_string()),
                        },
                    )
                    .await?,
                );
            }
            Action::Stop => {
                if let Some(controller) = self.active.take() {
                    controller.stop().await?;
                }
            }
        }
        let active = self.active.as_ref().map(|controller| Active {
            endpoint: format!("ws://{}", controller.handle().listen_addr),
            link: controller.handle().pairing_url.clone(),
            clients: controller.connected_clients(),
        });
        Ok(Pairing { addresses, active })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn pairing_requires_an_explicit_interface_and_rotates_after_stop() -> Result<()> {
        let server = Arc::new(AppServer::new(Arc::new(roder_core::Runtime::fake()?)));
        let mut listener = Listener::new(server);
        let addr = Ipv4Addr::LOCALHOST;
        assert!(
            listener
                .apply(Action::Status, vec![addr])
                .await?
                .active
                .is_none()
        );
        assert!(
            listener
                .apply(Action::Start(Ipv4Addr::UNSPECIFIED), vec![addr])
                .await
                .is_err()
        );
        let first = listener
            .apply(Action::Start(addr), vec![addr])
            .await?
            .active
            .unwrap();
        assert!(first.link.starts_with("roder://connect?payload="));
        assert!(first.endpoint.starts_with("ws://127.0.0.1:"));
        assert!(
            listener
                .apply(Action::Status, vec![addr])
                .await?
                .active
                .unwrap()
                .link
                == first.link
        );
        assert!(listener.apply(Action::Stop, vec![]).await?.active.is_none());
        let second = listener
            .apply(Action::Start(addr), vec![addr])
            .await?
            .active
            .unwrap();
        assert!(second.link != first.link);
        listener.apply(Action::Stop, vec![]).await?;
        Ok(())
    }
}
