use anyhow::{Context, ensure};
use serde_json::json;
use tokio::io::AsyncReadExt;

use crate::rpc::Rpc;

const MAX_HTML_BYTES: usize = 4 * 1024 * 1024;

pub(crate) async fn html(rpc: &mut Rpc) -> anyhow::Result<String> {
    let directory = tempfile::tempdir().context("creating private Pi export directory")?;
    let path = directory.path().join("session.html");
    let result = rpc
        .request(json!({"type":"export_html","outputPath":path}))
        .await?;
    ensure!(
        result["path"]
            .as_str()
            .is_some_and(|value| path == std::path::Path::new(value)),
        "Pi returned an unexpected export path"
    );
    ensure!(
        tokio::fs::symlink_metadata(&path).await?.is_file(),
        "Pi did not create a regular HTML file"
    );
    let mut bytes = Vec::new();
    tokio::fs::File::open(&path)
        .await?
        .take(MAX_HTML_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .await?;
    ensure!(
        bytes.len() <= MAX_HTML_BYTES,
        "Pi HTML export exceeds 4 MiB"
    );
    String::from_utf8(bytes).context("Pi HTML export is not UTF-8")
}
