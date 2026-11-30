use std::fs;

use uuid::Uuid;

use super::store::Store;

pub(crate) const KIMI_CODE_PLATFORM: &str = "kimi_code_cli";
const KIMI_CODE_USER_AGENT_PRODUCT: &str = "kimi-code-cli";
pub(crate) const RODER_VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn inference_headers() -> anyhow::Result<Vec<(String, String)>> {
    let mut headers = device_headers()?
        .into_iter()
        .map(|(name, value)| (name.to_string(), value))
        .collect::<Vec<_>>();
    headers.push(("User-Agent".to_string(), kimi_code_user_agent()));
    Ok(headers)
}

pub(crate) fn kimi_code_user_agent() -> String {
    format!("{KIMI_CODE_USER_AGENT_PRODUCT}/{RODER_VERSION} (roder)")
}

pub(crate) fn device_header_map() -> anyhow::Result<reqwest::header::HeaderMap> {
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in device_headers()? {
        headers.insert(
            reqwest::header::HeaderName::from_bytes(name.as_bytes())
                .map_err(|err| anyhow::anyhow!("invalid kimi-code header name: {err}"))?,
            reqwest::header::HeaderValue::from_str(&value).map_err(|err| {
                anyhow::anyhow!("invalid kimi-code header value for {name}: {err}")
            })?,
        );
    }
    Ok(headers)
}

pub(crate) fn device_headers() -> anyhow::Result<Vec<(&'static str, String)>> {
    let store = Store::new();
    Ok(vec![
        ("X-Msh-Platform", KIMI_CODE_PLATFORM.to_string()),
        ("X-Msh-Version", RODER_VERSION.to_string()),
        ("X-Msh-Device-Name", ascii_header(hostname(), "unknown")),
        (
            "X-Msh-Device-Model",
            ascii_header(device_model(), "unknown"),
        ),
        ("X-Msh-Os-Version", ascii_header(os_version(), "unknown")),
        ("X-Msh-Device-Id", read_or_create_device_id(&store)?),
    ])
}

fn read_or_create_device_id(store: &Store) -> anyhow::Result<String> {
    let path = store.device_id_path();
    if let Ok(contents) = fs::read_to_string(&path) {
        let id = contents.trim();
        if !id.is_empty() {
            return Ok(id.to_string());
        }
    }
    let id = Uuid::new_v4().to_string();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, format!("{id}\n"))?;
    Ok(id)
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "unknown".to_string())
}

fn os_version() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(version) = std::process::Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
        {
            let text = String::from_utf8_lossy(&version.stdout).trim().to_string();
            if !text.is_empty() {
                return text;
            }
        }
    }
    std::env::consts::OS.to_string()
}

fn device_model() -> String {
    let os = std::env::consts::OS;
    let arch = std::env::consts::ARCH;
    if os == "macos" {
        format!("macOS {} {arch}", os_version())
    } else if os == "windows" {
        format!("Windows {arch}")
    } else {
        format!("{os} {arch}")
    }
}

fn ascii_header(value: String, fallback: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|ch| (' '..='~').contains(ch))
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}
