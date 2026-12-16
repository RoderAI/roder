use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    io::Cursor,
    path::{Path, PathBuf},
    time::Duration,
};

const RELEASE: &str = "https://github.com/RoderAI/roder-web-extention/releases/download/v0.5.0/roder-chrome-0.5.0.zip";
const SHA256: &str = "3a2d19d7e642a2348b7b10897ca15345a1078e333112e0854210a3a7a6f2af2b";

pub(super) async fn prepare() -> Result<PathBuf> {
    let root = roder_config::config_dir().join("chrome");
    let folder = root.join("Roder Flash 0.5.0");
    if folder.join("manifest.json").is_file() {
        return Ok(folder);
    }
    let mut response = reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(30))
        .build()?
        .get(RELEASE)
        .send()
        .await?
        .error_for_status()?;
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            data.len() + chunk.len() <= 1024 * 1024,
            "Unexpected extension size"
        );
        data.extend_from_slice(&chunk);
    }
    unpack(&folder, &data)?;
    Ok(folder)
}

fn unpack(folder: &Path, data: &[u8]) -> Result<()> {
    ensure!(
        Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            == SHA256,
        "Extension checksum mismatch"
    );
    let root = folder.parent().unwrap();
    std::fs::create_dir_all(root)?;
    let staging = tempfile::tempdir_in(root)?;
    zip::ZipArchive::new(Cursor::new(data))?.extract(staging.path())?;
    ensure!(
        staging.path().join("manifest.json").is_file(),
        "Missing manifest"
    );
    std::fs::rename(staging.path(), folder)?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn open(url: &str, _: &mut gpui::App) -> bool {
    use objc2_app_kit::{NSWorkspace, NSWorkspaceOpenConfiguration};
    use objc2_foundation::{NSArray, NSString, NSURL};
    let workspace = NSWorkspace::sharedWorkspace();
    let Some(chrome) =
        workspace.URLForApplicationWithBundleIdentifier(&NSString::from_str("com.google.Chrome"))
    else {
        return false;
    };
    let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return false;
    };
    // Never put the pairing fragment on a child process command line.
    workspace.openURLs_withApplicationAtURL_configuration_completionHandler(
        &NSArray::from_retained_slice(&[url]),
        &chrome,
        &NSWorkspaceOpenConfiguration::configuration(),
        None,
    );
    true
}

#[cfg(not(target_os = "macos"))]
pub(super) fn open(url: &str, cx: &mut gpui::App) -> bool {
    cx.open_url(url);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unverified_bytes_never_reach_the_extension_directory() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("extension");
        assert!(unpack(&folder, b"tampered").is_err());
        assert!(!folder.exists());
    }
}
