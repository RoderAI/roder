use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, ensure};
use roder_api::backend::BackendModel;
use serde::Deserialize;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

pub(crate) const EFFORTS: &[&str] = &["low", "medium", "high", "xhigh", "max"];

pub(crate) async fn list(cli: &Path) -> anyhow::Result<Vec<BackendModel>> {
    let directory = tempfile::tempdir()?;
    let mut command = Command::new(cli);
    command
        .current_dir(directory.path())
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .args([
            "--print",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--setting-sources",
            "user",
            "--strict-mcp-config",
            "--mcp-config",
            r#"{"mcpServers":{}}"#,
            "--settings",
            r#"{"disableAllHooks":true}"#,
        ])
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().context("start Claude Code model probe")?;
    let mut stdin = child.stdin.take().context("Claude catalog stdin")?;
    let mut lines = BufReader::new(child.stdout.take().context("Claude catalog stdout")?).lines();
    let result = tokio::time::timeout(Duration::from_secs(15), async {
        stdin
            .write_all(b"{\"type\":\"control_request\",\"request_id\":\"catalog\",\"request\":{\"subtype\":\"initialize\"}}\n")
            .await?;
        while let Some(line) = lines.next_line().await? {
            let Ok(value) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let response = &value["response"];
            if value["type"] == "control_response" && response["request_id"] == "catalog" {
                ensure!(response["subtype"] == "success", "Claude Code rejected model discovery");
                return parse(&response["response"]["models"]);
            }
        }
        anyhow::bail!("Claude Code returned no model catalog; check its version and login")
    })
    .await
    .context("timed out reading Claude Code model catalog")?;
    drop(stdin);
    // The probe owns only this transient CLI process.
    let _ = child.kill().await;
    result
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Model {
    value: String,
    display_name: String,
    #[serde(default)]
    supported_effort_levels: Vec<String>,
}

fn parse(value: &Value) -> anyhow::Result<Vec<BackendModel>> {
    let models = value
        .as_array()
        .context("Claude Code did not report models")?;
    let mut seen = std::collections::HashSet::new();
    Ok(models
        .iter()
        .filter_map(|value| serde_json::from_value::<Model>(value.clone()).ok())
        .filter(|model| !model.value.trim().is_empty() && seen.insert(model.value.clone()))
        .map(|model| {
            let mut reasoning_efforts: Vec<_> = EFFORTS
                .iter()
                .filter(|level| {
                    model
                        .supported_effort_levels
                        .iter()
                        .any(|actual| actual == **level)
                })
                .map(|level| (*level).to_owned())
                .collect();
            if !reasoning_efforts.is_empty() {
                reasoning_efforts.insert(0, "auto".into());
            }
            BackendModel {
                provider: "anthropic".into(),
                is_default: model.value == "default",
                id: model.value,
                name: model.display_name,
                context_window: None,
                default_reasoning: "auto".into(),
                reasoning_efforts,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_cli_aliases_and_per_model_effort_levels() {
        let models = parse(&serde_json::json!([
            {"value":"default","displayName":"Default","supportedEffortLevels":["low","medium"]},
            {"value":"fable","resolvedModel":"claude-fable-5-2","displayName":"Fable 5.2","supportedEffortLevels":["low","medium","high","xhigh","max"]},
            {"value":"claude-haiku-4-5-20251001","displayName":"Haiku 4.5"},
        ])).unwrap();
        assert!(models[0].is_default);
        assert_eq!(
            models[1].model_ref("claude-code").to_string(),
            "claude-code/anthropic/fable"
        );
        assert_eq!(
            models[1].reasoning_efforts,
            ["auto", "low", "medium", "high", "xhigh", "max"]
        );
        assert!(models[2].reasoning_efforts.is_empty());
        assert_eq!(models[2].default_reasoning, "auto");
    }
}
