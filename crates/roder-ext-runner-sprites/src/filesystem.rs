use std::path::Path;

use anyhow::Context;
use roder_api::remote_runner::{
    RunnerFileReadRequest, RunnerFileReadResult, RunnerFileWriteRequest,
};
use roder_ext_runner_hosted_common::config::encode_query_pairs;
pub use roder_ext_runner_hosted_common::validation::normalize_workspace_path;
use serde::Deserialize;

use crate::client::SpritesClient;

/// One entry from `GET /v1/sprites/{name}/fs/list`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct SpriteFsEntry {
    pub name: String,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(default, alias = "is_dir", alias = "isDir")]
    pub dir: bool,
    #[serde(default)]
    pub mode: Option<String>,
}

/// Sprites filesystem operations (`read`, `write`, `list`, `delete`, `rename`,
/// `copy`, and `chmod`) under the per-sprite `/fs` endpoints. All paths are
/// workspace-relative and validated against traversal before they reach the wire.
impl SpritesClient {
    pub async fn read_file(
        &self,
        sprite_name: &str,
        request: RunnerFileReadRequest,
    ) -> anyhow::Result<RunnerFileReadResult> {
        let path = normalize_workspace_path(&request.path)?;
        let response = self
            .http
            .get(self.fs_url(
                sprite_name,
                "/fs/read",
                &path,
                &[("workingDir", &self.config.working_dir)],
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("read sprites runner file")?;
        let contents = self.decode_bytes(response, "read file").await?;
        Ok(RunnerFileReadResult {
            path: request.path,
            contents,
        })
    }

    pub async fn write_file(
        &self,
        sprite_name: &str,
        request: RunnerFileWriteRequest,
    ) -> anyhow::Result<()> {
        let path = normalize_workspace_path(&request.path)?;
        self.write_file_bytes(sprite_name, &path, request.contents)
            .await
    }

    pub(crate) async fn write_file_bytes(
        &self,
        sprite_name: &str,
        path: &str,
        contents: Vec<u8>,
    ) -> anyhow::Result<()> {
        let url = self.fs_url(
            sprite_name,
            "/fs/write",
            path,
            &[("workingDir", &self.config.working_dir), ("mkdir", "true")],
        );
        const MAX_FILE_WRITE_ATTEMPTS: u32 = 60;
        for attempt in 0..MAX_FILE_WRITE_ATTEMPTS {
            let response = self
                .http
                .put(&url)
                .bearer_auth(&self.config.token)
                .body(contents.clone())
                .send()
                .await
                .with_context(|| format!("write sprites runner file {path}"))?;
            let status = response.status();
            let body = response.bytes().await?;
            if status.is_success() {
                return Ok(());
            }
            if !is_retryable_file_write_status(status) || attempt + 1 == MAX_FILE_WRITE_ATTEMPTS {
                return Err(self.http_error(&format!("write file {path}"), status, &body));
            }
            let delay_ms = 250_u64 * u64::from((attempt + 1).min(8));
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        }
        Ok(())
    }

    pub async fn list_dir(
        &self,
        sprite_name: &str,
        path: &Path,
    ) -> anyhow::Result<Vec<SpriteFsEntry>> {
        let path = normalize_workspace_path(path)?;
        let response = self
            .http
            .get(self.fs_url(
                sprite_name,
                "/fs/list",
                &path,
                &[("workingDir", &self.config.working_dir)],
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("list sprites runner directory")?;
        self.decode_json(response, "list directory").await
    }

    pub async fn delete_path(&self, sprite_name: &str, path: &Path) -> anyhow::Result<()> {
        let path = normalize_workspace_path(path)?;
        let response = self
            .http
            .delete(self.fs_url(
                sprite_name,
                "/fs/delete",
                &path,
                &[("workingDir", &self.config.working_dir)],
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("delete sprites runner path")?;
        self.decode_empty(response, "delete path").await
    }

    pub async fn rename_path(
        &self,
        sprite_name: &str,
        from: &Path,
        to: &Path,
    ) -> anyhow::Result<()> {
        let from = normalize_workspace_path(from)?;
        let to = normalize_workspace_path(to)?;
        let response = self
            .http
            .post(self.fs_url(
                sprite_name,
                "/fs/rename",
                &from,
                &[
                    ("to", to.as_str()),
                    ("workingDir", &self.config.working_dir),
                ],
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("rename sprites runner path")?;
        self.decode_empty(response, "rename path").await
    }

    pub async fn copy_path(&self, sprite_name: &str, from: &Path, to: &Path) -> anyhow::Result<()> {
        let from = normalize_workspace_path(from)?;
        let to = normalize_workspace_path(to)?;
        let response = self
            .http
            .post(self.fs_url(
                sprite_name,
                "/fs/copy",
                &from,
                &[
                    ("to", to.as_str()),
                    ("workingDir", &self.config.working_dir),
                ],
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("copy sprites runner path")?;
        self.decode_empty(response, "copy path").await
    }

    pub async fn chmod_path(
        &self,
        sprite_name: &str,
        path: &Path,
        mode: &str,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            !mode.is_empty() && mode.len() <= 4 && mode.chars().all(|ch| ('0'..='7').contains(&ch)),
            "chmod mode must be an octal string like 755, got {mode:?}"
        );
        let path = normalize_workspace_path(path)?;
        let response = self
            .http
            .post(self.fs_url(
                sprite_name,
                "/fs/chmod",
                &path,
                &[("mode", mode), ("workingDir", &self.config.working_dir)],
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("chmod sprites runner path")?;
        self.decode_empty(response, "chmod path").await
    }

    fn fs_url(
        &self,
        sprite_name: &str,
        endpoint: &str,
        path: &str,
        extra: &[(&str, &str)],
    ) -> String {
        let mut pairs = vec![("path", path)];
        pairs.extend_from_slice(extra);
        format!(
            "{}?{}",
            self.sprite_url(sprite_name, endpoint),
            encode_query_pairs(&pairs)
        )
    }
}

fn is_retryable_file_write_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        reqwest::StatusCode::NOT_FOUND
            | reqwest::StatusCode::BAD_GATEWAY
            | reqwest::StatusCode::SERVICE_UNAVAILABLE
            | reqwest::StatusCode::GATEWAY_TIMEOUT
    )
}
