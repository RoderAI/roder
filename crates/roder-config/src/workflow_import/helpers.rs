use roder_api::workflow::{WorkflowImportRisk, WorkflowSourceType};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

pub(super) fn parse_structured(path: &Path, text: &str) -> Result<serde_json::Value, String> {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("toml") => toml::from_str::<serde_json::Value>(text).map_err(|err| err.to_string()),
        Some("yaml") | Some("yml") => {
            serde_yaml::from_str::<serde_json::Value>(text).map_err(|err| err.to_string())
        }
        _ => serde_json::from_str::<serde_json::Value>(text).map_err(|err| err.to_string()),
    }
}

pub(super) fn file_hash(path: &Path) -> std::io::Result<String> {
    let bytes = fs::read(path)?;
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Ok(hex_digest(hasher.finalize()))
}

pub(super) fn import_id(source_type: &WorkflowSourceType, path: &str, hash: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(format!("{source_type:?}:{path}:{hash}"));
    let digest = hex_digest(hasher.finalize());
    format!("workflow-{}", &digest[..16])
}

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn front_matter_value(text: &str, key: &str) -> Option<String> {
    let mut lines = text.lines();
    if lines.next()? != "---" {
        return None;
    }
    for line in lines {
        if line == "---" {
            break;
        }
        let Some((found, value)) = line.split_once(':') else {
            continue;
        };
        if found.trim() == key {
            return Some(value.trim().trim_matches('"').to_string());
        }
    }
    None
}

pub(super) fn truncate(text: &str, max: usize) -> String {
    let mut out = text.chars().take(max).collect::<String>();
    if text.chars().count() > max {
        out.push_str("\n...");
    }
    out
}

pub(super) fn redact_json(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    if is_secret_key(&key) {
                        (key, serde_json::json!("[redacted]"))
                    } else {
                        (key, redact_json(value))
                    }
                })
                .collect(),
        ),
        serde_json::Value::Array(values) => {
            serde_json::Value::Array(values.into_iter().map(redact_json).collect())
        }
        other => other,
    }
}

pub(super) fn manifest_has_command_capable_components(value: &serde_json::Value) -> bool {
    [
        "mcp",
        "mcpServers",
        "hooks",
        "apps",
        "lspServers",
        "npm",
        "scripts",
        "bin",
    ]
    .into_iter()
    .any(|key| value.get(key).is_some())
}

pub(super) fn marketplace_manifest_risk(
    value: &serde_json::Value,
    command_capable: bool,
) -> WorkflowImportRisk {
    if value.get("hooks").is_some() {
        WorkflowImportRisk::RunsHook
    } else if command_capable {
        WorkflowImportRisk::StartsProcess
    } else {
        WorkflowImportRisk::Passive
    }
}

fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("token")
        || key.contains("secret")
        || key.contains("password")
        || key.contains("api_key")
        || key.contains("apikey")
        || key == "env"
}
