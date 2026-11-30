use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Tokens {
    #[serde(rename = "type", default = "default_token_type")]
    pub token_type: String,
    #[serde(default)]
    pub refresh: String,
    #[serde(default)]
    pub access: String,
    #[serde(default)]
    pub expires: i64,
    #[serde(default)]
    pub scope: String,
}

pub struct Store {
    auth_dir: PathBuf,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    pub fn new() -> Self {
        Self {
            auth_dir: roder_api::cli_identity::auth_dir_or(roder_data_dir().join("auth")),
        }
    }

    pub fn load(&self) -> anyhow::Result<Tokens> {
        load_tokens_from(&self.path())
    }

    pub fn save(&self, mut tokens: Tokens) -> anyhow::Result<()> {
        normalize(&mut tokens);
        let path = self.path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_vec_pretty(&tokens)?;
        fs::write(path, [data, b"\n".to_vec()].concat())?;
        Ok(())
    }

    pub fn delete(&self) -> anyhow::Result<()> {
        let path = self.path();
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.auth_dir.join("kimi-code.json")
    }

    #[cfg(test)]
    pub(crate) fn with_auth_dir(auth_dir: PathBuf) -> Self {
        Self { auth_dir }
    }

    pub(crate) fn device_id_path(&self) -> PathBuf {
        self.auth_dir.join("kimi-code-device-id")
    }
}

fn load_tokens_from(path: &PathBuf) -> anyhow::Result<Tokens> {
    match fs::read_to_string(path) {
        Ok(contents) if contents.trim().is_empty() => Ok(Tokens::default()),
        Ok(contents) => {
            let mut tokens: Tokens = serde_json::from_str(&contents)?;
            normalize(&mut tokens);
            Ok(tokens)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Tokens::default()),
        Err(err) => Err(err.into()),
    }
}

fn roder_data_dir() -> PathBuf {
    std::env::var_os("RODER_DATA_DIR")
        .or_else(|| std::env::var_os("RODER_CONFIG_DIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".roder")
        })
}

pub(crate) fn normalize(tokens: &mut Tokens) {
    if tokens.token_type.is_empty() {
        tokens.token_type = default_token_type();
    }
    tokens.refresh = tokens.refresh.trim().to_string();
    tokens.access = tokens.access.trim().to_string();
    tokens.scope = tokens.scope.trim().to_string();
}

pub(crate) fn default_token_type() -> String {
    "Bearer".to_string()
}

pub(crate) fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|_| Duration::from_secs(0))
        .as_millis() as i64
}
