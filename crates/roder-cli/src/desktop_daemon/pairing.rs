use roder_app_server::{AppServer, agent_node::server::NodeLocalControl};
use roder_protocol::{JsonRpcError, JsonRpcRequest, JsonRpcResponse};
use roder_tui::RemotePanelController;
use std::{path::Path, sync::Arc};
use tokio::sync::Mutex;

pub(super) struct DaemonPairing {
    panel: Mutex<RemotePanelController>,
    mobile: Mutex<super::mobile::Listener>,
    pub(super) queue: super::queue::Queue,
    pub(super) restart: tokio::sync::Notify,
    server: Arc<AppServer>,
}
impl DaemonPairing {
    pub async fn can_restart(&self) -> bool {
        self.queue.is_empty().await
            && !self.mobile.lock().await.connected()
            && self
                .panel
                .lock()
                .await
                .listener_snapshot()
                .connected_clients
                == 0
    }

    pub async fn new(server: Arc<AppServer>, dir: &Path) -> anyhow::Result<Arc<Self>> {
        let mut panel = RemotePanelController::with_listen(
            Some(server.clone()),
            "ws://127.0.0.1:0".into(),
            Some(std::env::current_dir()?.display().to_string()),
        );
        if roder_app_server::remote::pairing::exists()
            && let Err(err) = panel.start().await
        {
            eprintln!("Could not resume browser pairing: {err}");
        }
        Ok(Arc::new(Self {
            panel: Mutex::new(panel),
            mobile: Mutex::new(super::mobile::Listener::new(server.clone())),
            queue: super::queue::Queue::open(server.clone(), &dir.join("queue.sqlite3"))?,
            restart: Default::default(),
            server,
        }))
    }
}
#[async_trait::async_trait]
impl NodeLocalControl for DaemonPairing {
    async fn request(&self, req: JsonRpcRequest) -> JsonRpcResponse {
        let direct = match req.method.as_str() {
            #[cfg(target_os = "macos")]
            "desktop/permissions" => Some(serde_json::json!(
                super::computer_use::Permissions::current()
            )),
            "desktop/restart" => {
                let idle = self.queue.is_empty().await && self.server.idle_for_update().await;
                if idle {
                    self.restart.notify_one();
                }
                Some(idle.into())
            }
            _ => None,
        };
        if direct.is_some() {
            return JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: req.id,
                result: direct,
                error: None,
            };
        }
        if matches!(req.method.as_str(), "desktop/queue" | "desktop/mobile") {
            let params = req.params.unwrap_or_default();
            let result = if req.method == "desktop/mobile" {
                self.mobile.lock().await.request(params).await
            } else {
                self.queue.request(params).await
            };
            return JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: req.id,
                result: result.as_ref().ok().cloned(),
                error: result.err().map(|err| JsonRpcError {
                    code: -32000,
                    message: err.to_string(),
                    data: None,
                }),
            };
        }
        let mut panel = self.panel.lock().await;
        let action = req
            .params
            .as_ref()
            .and_then(|p| p.get("action"))
            .and_then(|v| v.as_str());
        let (code, result) = match (req.method.as_str(), action) {
            ("desktop/pairing", Some("status")) => (0, Ok(())),
            ("desktop/pairing", Some("start")) if panel.is_running() => (0, Ok(())),
            ("desktop/pairing", Some("start")) => (-32000, panel.start().await),
            ("desktop/pairing", Some("rotate")) => (-32000, panel.rotate_pairing().await),
            ("desktop/pairing", Some("stop")) => (-32000, panel.stop().await),
            ("desktop/pairing", _) => (-32602, Err(anyhow::anyhow!("Unknown pairing action"))),
            _ => (-32601, Err(anyhow::anyhow!("Unknown desktop method"))),
        };
        let (result, error) = match result {
            Ok(()) => (Some(serde_json::json!(panel.listener_snapshot())), None),
            Err(e) => (
                None,
                Some(JsonRpcError {
                    code,
                    message: e.to_string(),
                    data: None,
                }),
            ),
        };
        JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: req.id,
            result,
            error,
        }
    }
}
