use roder_app_client::AppClient;
use roder_protocol::{JsonRpcRequest, ThreadRenameParams, ThreadRenameResult};

use super::{TuiApp, decode_response};

impl<C: AppClient> TuiApp<C> {
    pub(super) async fn run_pi_rename_slash_command(&mut self, args: &str) {
        let name = args.trim();
        if name.is_empty() {
            self.record_error("Usage: /rename <name>".into());
            return;
        }
        let params = ThreadRenameParams {
            thread_id: self.thread_id.clone(),
            name: name.into(),
        };
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(serde_json::json!("thread/rename")),
                method: "thread/rename".into(),
                params: Some(serde_json::json!(params)),
            })
            .await;
        match decode_response::<ThreadRenameResult>(response) {
            Ok(result) => {
                self.timeline
                    .push_system(format!("Renamed conversation to {}.", result.name));
                self.thread_title = Some(result.name);
            }
            Err(error) => self.record_error(format!("thread/rename failed: {error}")),
        }
    }
}
