//! Public, stable Flash releases. This repository also publishes unrelated
//! packages, so neither the repository's latest release nor its order suffices.
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use reqwest::{Client, Response, StatusCode, redirect::Policy};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const RELEASES: &str = "https://api.github.com/repos/RoderAI/roder/releases?per_page=100";
const ARCHIVE: &str = if cfg!(target_arch = "aarch64") {
    "Roder-Flash-aarch64-apple-darwin.zip"
} else {
    "Roder-Flash-x86_64-apple-darwin.zip"
};
const MAX_FEED: usize = 8 * 1024 * 1024;
const MAX_ARCHIVE: u64 = 512 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
}

struct Update {
    version: Version,
    size: u64,
    sha256: [u8; 32],
}

fn latest(bytes: &[u8], current: &Version) -> Result<Option<Update>> {
    let releases: Vec<Release> = serde_json::from_slice(bytes).context("Invalid release feed")?;
    let candidate = releases
        .into_iter()
        .filter(|release| !release.draft && !release.prerelease)
        .filter_map(|release| {
            let version = Version::parse(release.tag_name.strip_prefix("roder-gpui/v")?).ok()?;
            if !version.pre.is_empty() || !version.build.is_empty() || &version <= current {
                return None;
            }
            let asset = release
                .assets
                .into_iter()
                .find(|asset| asset.name == ARCHIVE && asset.state == "uploaded")?;
            Some((version, asset))
        })
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((version, asset)) = candidate else {
        return Ok(None);
    };
    ensure!(
        (1..=MAX_ARCHIVE).contains(&asset.size),
        "Invalid update size"
    );
    let digest = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| s.len() == 64 && s.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .context("Missing or invalid update SHA-256")?;
    let mut sha256 = [0; 32];
    for (i, byte) in sha256.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&digest[2 * i..2 * i + 2], 16).context("Invalid update SHA-256")?;
    }
    Ok(Some(Update {
        version,
        size: asset.size,
        sha256,
    }))
}

pub(super) async fn download(current: &Version, destination: &Path) -> Result<Option<Version>> {
    let client = Client::builder()
        .user_agent(concat!("Roder-Flash/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .referer(false)
        .redirect(Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() > 4
                || !matches!(
                    url.host_str(),
                    Some(
                        "github.com"
                            | "api.github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                    )
                )
            {
                return attempt.error("Unexpected Flash update redirect");
            }
            attempt.follow()
        }))
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(600))
        .build()?;
    let mut response = client
        .get(RELEASES)
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .context("Could not contact GitHub for Flash updates")?;
    ensure!(
        response.status() == StatusCode::OK,
        "GitHub returned HTTP {}",
        response.status()
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= MAX_FEED,
            "Update feed too large"
        );
        bytes.extend_from_slice(&chunk);
    }
    let Some(update) = latest(&bytes, current)? else {
        return Ok(None);
    };
    // Construct a first-party URL using only the parsed version. Ignore any
    // download URLs in release metadata.
    let response = client
        .get(format!(
            "https://github.com/RoderAI/roder/releases/download/roder-gpui/v{}/{ARCHIVE}",
            update.version
        ))
        .send()
        .await
        .map_err(reqwest::Error::without_url)
        .context("Could not download the Flash update")?;
    save(response, &update, destination).await?;
    Ok(Some(update.version))
}

async fn save(mut response: Response, update: &Update, destination: &Path) -> Result<()> {
    ensure!(
        response.status() == StatusCode::OK,
        "Update returned HTTP {}",
        response.status()
    );
    ensure!(
        response
            .content_length()
            .is_none_or(|size| size == update.size),
        "Unexpected update size"
    );
    let parent = destination.parent().context("Missing update directory")?;
    let (file, path) = tempfile::NamedTempFile::new_in(parent)?.into_parts();
    let mut file = tokio::fs::File::from_std(file);
    let mut digest = Sha256::new();
    let mut remaining = update.size;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        remaining = remaining
            .checked_sub(chunk.len() as u64)
            .context("Update too large")?;
        digest.update(&chunk);
        file.write_all(&chunk).await?;
    }
    ensure!(remaining == 0, "Incomplete update download");
    ensure!(
        digest.finalize().as_slice() == update.sha256,
        "Update SHA-256 mismatch"
    );
    file.flush().await?;
    drop(file);
    path.persist_noclobber(destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn release(tag: &str) -> Value {
        json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets": [{
                "name": ARCHIVE, "state": "uploaded", "size": 3,
                "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            }]
        })
    }

    fn select(releases: Vec<Value>) -> Result<Option<Update>> {
        latest(&serde_json::to_vec(&releases)?, &Version::new(0, 1, 8))
    }

    #[test]
    fn newest_stable_uploaded_build_wins_independent_of_order() {
        let mut draft = release("roder-gpui/v1.0.0");
        draft["draft"] = json!(true);
        let mut preview = release("roder-gpui/v1.1.0");
        preview["prerelease"] = json!(true);
        let mut wrong_platform = release("roder-gpui/v1.2.0");
        wrong_platform["assets"][0]["name"] = json!("Roder-Flash-other.zip");
        let mut pending = release("roder-gpui/v1.3.0");
        pending["assets"][0]["state"] = json!("starter");
        let mut releases = vec![
            draft,
            preview,
            wrong_platform,
            pending,
            release("roder/v8.0.0"),
            release("roder-gpui/v2.0.0-beta.1"),
            release("roder-gpui/v2.0.0+local"),
            release("roder-gpui/v0.1.8"),
            release("roder-gpui/v0.1.7"),
            release("roder-gpui/v2.0.0/extra"),
        ];
        assert!(select(vec![]).unwrap().is_none());
        assert!(select(releases.clone()).unwrap().is_none());
        releases.push(release("roder-gpui/v0.1.10"));
        releases.push(release("roder-gpui/v0.1.9"));
        assert_eq!(
            select(releases).unwrap().unwrap().version,
            Version::new(0, 1, 10)
        );
    }

    #[test]
    fn refuses_invalid_integrity_metadata() {
        for (key, value) in [
            ("digest", Value::Null),
            ("digest", json!("sha256:123")),
            ("digest", json!(format!("sha256:{}", "g".repeat(64)))),
            ("size", json!(0)),
            ("size", json!(MAX_ARCHIVE + 1)),
        ] {
            let mut candidate = release("roder-gpui/v0.2.0");
            candidate["assets"][0][key] = value;
            assert!(select(vec![candidate]).is_err());
        }
    }

    #[tokio::test]
    async fn publishes_only_a_complete_matching_archive_and_never_clobbers() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("update.zip");
        let update = select(vec![release("roder-gpui/v0.2.0")]).unwrap().unwrap();
        for (status, body) in [(403, "abc"), (200, "ab"), (200, "abcd"), (200, "xyz")] {
            let response = http::Response::builder().status(status).body(body).unwrap();
            assert!(save(response.into(), &update, &destination).await.is_err());
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        let valid = || http::Response::new("abc").into();
        save(valid(), &update, &destination).await.unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"abc");
        std::fs::write(&destination, b"keep").unwrap();
        assert!(save(valid(), &update, &destination).await.is_err());
        assert_eq!(std::fs::read(&destination).unwrap(), b"keep");
    }
}
