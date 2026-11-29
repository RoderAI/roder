use std::path::Path;

use roder_app_server::AppClient;
use roder_protocol::{JsonRpcRequest, ThreadExportParams, ThreadExportResult};
use tokio::io::AsyncWriteExt;

use super::{TuiApp, decode_response};

impl<C: AppClient> TuiApp<C> {
    pub(super) async fn run_pi_export_slash_command(&mut self, args: &str) {
        let path = Path::new(args.trim());
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
        {
            self.record_error("Usage: /export <file.html>".into());
            return;
        }
        let params = ThreadExportParams {
            thread_id: self.thread_id.clone(),
        };
        let response = self
            .client
            .send_request(JsonRpcRequest {
                jsonrpc: "2.0".into(),
                id: Some(serde_json::json!("thread/export")),
                method: "thread/export".into(),
                params: Some(serde_json::json!(params)),
            })
            .await;
        match decode_response::<ThreadExportResult>(response) {
            Ok(result) => match save_export(path, &result.html).await {
                Ok(()) => self
                    .timeline
                    .push_system(format!("Saved HTML export to {}.", path.display())),
                Err(error) => {
                    self.record_error(format!("Could not save {}: {error}", path.display()))
                }
            },
            Err(error) => self.record_error(format!("thread/export failed: {error}")),
        }
    }
}

async fn save_export(path: &Path, html: &str) -> std::io::Result<()> {
    let mut options = tokio::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).await?;
    file.write_all(html.as_bytes()).await?;
    file.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn export_saves_html_without_overwriting_existing_files() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("roder-export-{}-{nonce}", std::process::id()));
        tokio::fs::create_dir(&dir).await.unwrap();
        let path = dir.join("session.html");
        let html = "<!doctype html><title>Pi transcript</title>";
        let created = save_export(&path, html).await;
        let overwrite = save_export(&path, "replacement").await;
        let content = tokio::fs::read_to_string(&path).await;
        tokio::fs::remove_file(path).await.unwrap();
        tokio::fs::remove_dir(dir).await.unwrap();

        created.unwrap();
        assert_eq!(
            overwrite.unwrap_err().kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(content.unwrap(), html);
    }
}
