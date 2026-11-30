//! Sprites checkpoint create, list, and restore support.

use anyhow::Context;
use roder_api::remote_runner::RunnerSnapshotRef;
use serde::Deserialize;

use crate::client::SpritesClient;
use crate::config::PROVIDER_ID;

pub fn is_checkpoint_restore_supported() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct SpriteCheckpoint {
    pub id: String,
    #[serde(default)]
    pub comment: Option<String>,
    #[serde(default, alias = "created_at")]
    pub created_at: Option<String>,
}

impl SpritesClient {
    pub async fn snapshot(&self, sprite_name: &str) -> anyhow::Result<Option<RunnerSnapshotRef>> {
        let response = self
            .http
            .post(self.sprite_url(sprite_name, "/checkpoint"))
            .bearer_auth(&self.config.token)
            .json(&serde_json::json!({"comment": "Roder runner snapshot"}))
            .send()
            .await
            .context("snapshot sprites runner")?;
        let body = self
            .decode_ndjson_for_errors(response, "create checkpoint")
            .await?;
        let snapshot_id = checkpoint_id_from_ndjson(&body).unwrap_or_else(|| "latest".to_string());
        Ok(Some(RunnerSnapshotRef {
            provider_id: PROVIDER_ID.to_string(),
            snapshot_id,
            metadata: serde_json::json!({"sprite_name": sprite_name}),
        }))
    }

    pub async fn list_checkpoints(
        &self,
        sprite_name: &str,
    ) -> anyhow::Result<Vec<SpriteCheckpoint>> {
        let response = self
            .http
            .get(self.sprite_url(sprite_name, "/checkpoints"))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("list sprites runner checkpoints")?;
        self.decode_json(response, "list checkpoints").await
    }

    /// Restores the sprite filesystem from a checkpoint (NDJSON progress).
    pub async fn restore_checkpoint(
        &self,
        sprite_name: &str,
        checkpoint_id: &str,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            !checkpoint_id.trim().is_empty(),
            "checkpoint id is required for restore"
        );
        let response = self
            .http
            .post(self.sprite_url(
                sprite_name,
                &format!(
                    "/checkpoints/{}/restore",
                    urlencoding::encode(checkpoint_id)
                ),
            ))
            .bearer_auth(&self.config.token)
            .send()
            .await
            .context("restore sprites runner checkpoint")?;
        self.decode_ndjson_for_errors(response, "restore checkpoint")
            .await
            .map(|_| ())
    }
}

fn checkpoint_id_from_ndjson(body: &str) -> Option<String> {
    for line in body.lines().rev() {
        let value = serde_json::from_str::<serde_json::Value>(line).ok()?;
        for key in ["checkpoint_id", "id"] {
            if let Some(id) = value.get(key).and_then(serde_json::Value::as_str) {
                return Some(id.to_string());
            }
        }
        if value.get("type").and_then(serde_json::Value::as_str) == Some("complete")
            && let Some(data) = value.get("data").and_then(serde_json::Value::as_str)
            && let Some(id) = data.split_whitespace().find(|part| part.starts_with('v'))
        {
            return Some(
                id.trim_matches(|ch: char| !ch.is_alphanumeric())
                    .to_string(),
            );
        }
    }
    None
}
