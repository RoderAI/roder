use super::*;
use std::io::Write;
use std::path::{Path, PathBuf};

fn path() -> PathBuf {
    roder_config::config_dir().join("compute-api-key")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Environment,
    Saved,
    Missing,
}

pub fn key_source() -> KeySource {
    if std::env::var("COMPUTE_API_KEY").is_ok_and(|s| !s.trim().is_empty()) {
        KeySource::Environment
    } else if path().is_file() {
        KeySource::Saved
    } else {
        KeySource::Missing
    }
}

pub(crate) fn config() -> Option<McpServerConfig> {
    let mut server = router();
    match key_source() {
        KeySource::Environment => server.auth_token_env = Some("COMPUTE_API_KEY".into()),
        KeySource::Saved => server.auth_token_file = Some(path()),
        KeySource::Missing => return None,
    }
    Some(server)
}

fn persist(file: &Path, key: &str) -> Result<()> {
    let dir = file
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing key directory"))?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(key.as_bytes())?;
    tmp.persist(file)?;
    Ok(())
}

pub async fn save_key(input: String) -> Result<()> {
    ensure!(
        key_source() != KeySource::Environment,
        "COMPUTE_API_KEY is set outside Flash."
    );
    let key = input.trim();
    ensure!(
        key.starts_with("csdk_") && key.len() > 16 && key.bytes().all(|b| b.is_ascii_graphic()),
        "Copy a ComputeSDK API key first."
    );
    let client = McpHttpClient::new(router().with_auth_token(key))?;
    let result = client.call_tool("list_sandboxes", json!({"limit":1})).await;
    let _ = client.shutdown().await;
    ensure!(
        result.is_ok_and(|out| !out.is_error && out.data["sandboxes"].is_array()),
        "Key check failed. No changes saved."
    );
    persist(&path(), key)
}

pub fn remove_key() -> Result<()> {
    ensure!(key_source() == KeySource::Saved, "No active saved key.");
    std::fs::remove_file(path())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_and_removal_are_visible_to_existing_config() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("key");
        let mut cfg = router();
        cfg.auth_token_file = Some(file.clone());
        for key in ["first", "second"] {
            persist(&file, key).unwrap();
            assert_eq!(cfg.resolve_auth_token().as_deref(), Some(key));
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(file.metadata().unwrap().permissions().mode() & 0o077, 0);
            }
        }
        std::fs::remove_file(file).unwrap();
        assert!(cfg.resolve_auth_token().is_none());
    }
}
