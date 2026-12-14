//! Public, stable Flash releases. This repository also publishes unrelated
//! packages, so neither the repository's latest release nor its order suffices.
use super::{Progress, watch};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::{Client, Response, StatusCode, redirect::Policy};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const RELEASES: &str = "https://api.github.com/repos/RoderAI/roder/releases";
const ARCHIVE: &str = "Roder-Flash-aarch64-apple-darwin.zip";
const PER_PAGE: usize = 100;
const MAX_PAGES: usize = 5;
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

pub(super) enum Availability<T> {
    Current,
    Pending(Version),
    Available(T),
}

struct Update {
    version: Version,
    size: u64,
    sha256: [u8; 32],
}

async fn latest<F: Future<Output = Result<Vec<Release>>>>(
    current: &Version,
    fetch: impl Fn(usize) -> F,
) -> Result<Availability<Update>> {
    let mut pending: Option<Version> = None;
    for page in 1..=MAX_PAGES {
        let releases = fetch(page).await?;
        let mut last = releases.len() < PER_PAGE;
        let candidate = releases
            .into_iter()
            .filter(|release| !release.draft && !release.prerelease)
            .filter_map(|release| {
                let version =
                    Version::parse(release.tag_name.strip_prefix("roder-gpui/v")?).ok()?;
                if !version.pre.is_empty() || !version.build.is_empty() {
                    return None;
                }
                // The installed release marks our stopping point even on old
                // tags without archives. Still check the rest of this page.
                if &version <= current {
                    last = true;
                    return None;
                }
                let Some(asset) = release
                    .assets
                    .into_iter()
                    .find(|asset| asset.name == ARCHIVE && asset.state == "uploaded")
                else {
                    if pending.as_ref().is_none_or(|v| v < &version) {
                        pending = Some(version);
                    }
                    return None;
                };
                Some((version, asset))
            })
            .max_by(|a, b| a.0.cmp(&b.0));
        if let Some((version, asset)) = candidate {
            return validate(version, asset).map(Availability::Available);
        }
        if last {
            return Ok(pending.map_or(Availability::Current, Availability::Pending));
        }
    }
    bail!("Could not locate a Flash release within {MAX_PAGES} pages of GitHub releases")
}

fn validate(version: Version, asset: Asset) -> Result<Update> {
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
    Ok(Update {
        version,
        size: asset.size,
        sha256,
    })
}

async fn releases(client: &Client, page: usize) -> Result<Vec<Release>> {
    // Build each page URL locally rather than following arbitrary feed links.
    let mut response = client
        .get(format!("{RELEASES}?per_page={PER_PAGE}&page={page}"))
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
    serde_json::from_slice(&bytes).context("Invalid release feed")
}

pub(super) async fn download(
    current: &Version,
    destination: &Path,
    progress: &watch::Sender<Progress>,
) -> Result<Availability<Version>> {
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
    let update = match latest(current, |page| releases(&client, page)).await? {
        Availability::Current => return Ok(Availability::Current),
        Availability::Pending(version) => return Ok(Availability::Pending(version)),
        Availability::Available(update) => update,
    };
    progress.send_replace(Progress::Downloading(0));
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
    save(response, &update, destination, progress).await?;
    Ok(Availability::Available(update.version))
}

async fn save(
    mut response: Response,
    update: &Update,
    destination: &Path,
    progress: &watch::Sender<Progress>,
) -> Result<()> {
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
        let percent = ((update.size - remaining) * 100 / update.size) as u8;
        progress.send_if_modified(|stage| {
            let next = Progress::Downloading(percent);
            let changed = *stage != next;
            *stage = next;
            changed
        });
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

    impl Availability<Update> {
        fn available(self) -> Update {
            let Self::Available(update) = self else {
                panic!("expected downloadable update")
            };
            update
        }
    }

    fn release(tag: &str) -> Value {
        json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets": [{
                "name": ARCHIVE, "state": "uploaded", "size": 3,
                "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
            }]
        })
    }

    async fn select(releases: Vec<Value>) -> Result<Availability<Update>> {
        let releases = &releases;
        latest(&Version::new(0, 1, 8), |page| async move {
            assert_eq!(page, 1);
            Ok(serde_json::from_value(Value::Array(releases.clone()))?)
        })
        .await
    }

    #[tokio::test]
    async fn newest_stable_uploaded_build_wins_independent_of_order() {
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
        assert!(matches!(
            select(vec![]).await.unwrap(),
            Availability::Current
        ));
        assert!(
            matches!(select(releases.clone()).await.unwrap(), Availability::Pending(v) if v == Version::new(1,3,0))
        );
        releases.push(release("roder-gpui/v0.1.10"));
        releases.push(release("roder-gpui/v0.1.9"));
        assert_eq!(
            select(releases).await.unwrap().available().version,
            Version::new(0, 1, 10)
        );
    }

    fn full_page(first: Value) -> Result<Vec<Release>> {
        let mut page = vec![release("roder/v1.0.0"); PER_PAGE];
        page[0] = first;
        Ok(serde_json::from_value(Value::Array(page))?)
    }

    #[tokio::test]
    async fn skips_unrelated_and_still_building_releases_across_pages() {
        let found = latest(&Version::new(0, 2, 0), |page| async move {
            match page {
                1 => full_page(release("other/v1.0.0")),
                2 => {
                    let mut pending = release("roder-gpui/v0.4.0");
                    pending["assets"] = json!([]);
                    full_page(pending)
                }
                3 => full_page(release("roder-gpui/v0.3.0")),
                _ => panic!("unnecessary extra page"),
            }
        })
        .await
        .unwrap()
        .available();
        assert_eq!(found.version, Version::new(0, 3, 0));
    }

    #[tokio::test]
    async fn stops_at_installed_archives_or_before_the_updater_existed() {
        let mut historical = release("roder-gpui/v0.1.13");
        historical["assets"] = json!([]);
        for tag in [
            release("roder-gpui/v0.2.1"),
            release("roder-gpui/v0.2.0"),
            historical,
        ] {
            let tag = &tag;
            let result = latest(&Version::new(0, 2, 1), |page| async move {
                assert_eq!(page, 1);
                full_page(tag.clone())
            })
            .await
            .unwrap();
            assert!(matches!(result, Availability::Current));
        }
    }

    #[tokio::test]
    async fn exhausted_search_is_not_reported_as_up_to_date() {
        let result = latest(&Version::new(0, 2, 0), |page| async move {
            assert!(page <= MAX_PAGES);
            full_page(release("other/v1.0.0"))
        })
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn refuses_invalid_integrity_metadata() {
        for (key, value) in [
            ("digest", Value::Null),
            ("digest", json!("sha256:123")),
            ("digest", json!(format!("sha256:{}", "g".repeat(64)))),
            ("size", json!(0)),
            ("size", json!(MAX_ARCHIVE + 1)),
        ] {
            let mut candidate = release("roder-gpui/v0.2.0");
            candidate["assets"][0][key] = value;
            assert!(select(vec![candidate]).await.is_err());
        }
    }

    #[tokio::test]
    async fn publishes_only_a_complete_matching_archive_and_never_clobbers() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("update.zip");
        let update = select(vec![release("roder-gpui/v0.2.0")])
            .await
            .unwrap()
            .available();
        let (progress, receiver) = watch::channel(Progress::Checking);
        for (status, body) in [(403, "abc"), (200, "ab"), (200, "abcd"), (200, "xyz")] {
            let response = http::Response::builder().status(status).body(body).unwrap();
            assert!(
                save(response.into(), &update, &destination, &progress)
                    .await
                    .is_err()
            );
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
        }
        let valid = || http::Response::new("abc").into();
        save(valid(), &update, &destination, &progress)
            .await
            .unwrap();
        assert_eq!(*receiver.borrow(), Progress::Downloading(100));
        assert_eq!(std::fs::read(&destination).unwrap(), b"abc");
        std::fs::write(&destination, b"keep").unwrap();
        assert!(
            save(valid(), &update, &destination, &progress)
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(&destination).unwrap(), b"keep");
    }
}
