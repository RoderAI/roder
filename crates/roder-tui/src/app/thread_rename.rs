use roder_app_client::AppClient;
use roder_protocol::{ThreadRenameParams, ThreadRenameResult};

use super::TuiApp;

pub(super) async fn rename_thread(
    client: &impl AppClient,
    params: ThreadRenameParams,
) -> anyhow::Result<ThreadRenameResult> {
    super::rpc::thread_request(client, "thread/rename", params).await
}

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
        match rename_thread(&self.client, params).await {
            Ok(result) => {
                self.timeline
                    .push_system(format!("Renamed conversation to {}.", result.name));
                self.thread_title = Some(result.name);
            }
            Err(error) => self.record_error(format!("thread/rename failed: {error}")),
        }
    }
}
