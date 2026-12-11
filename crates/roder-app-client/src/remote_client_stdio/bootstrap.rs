//! Install only the selected Flash server in the authenticated SSH user's cache.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::Command;

#[derive(Deserialize)]
struct Asset {
    sha256: String,
}

const STORE: &str = r#"store="$HOME/.local/share/roder/flash-server""#;
const CHECKSUM: &str = r#"checksum() { if command -v sha256sum >/dev/null 2>&1; then sha256sum < "$1"; else shasum -a 256 < "$1"; fi; }"#;

pub(super) struct Payload {
    digest: String,
    path: PathBuf,
    compressed: bool,
}

impl Payload {
    pub fn launch(&self, attach: &str) -> String {
        format!(
            r#"RODER_FLASH_SERVER_BUILD={} exec "$HOME/.local/share/roder/flash-server/roder-{}" {}"#,
            self.digest, self.digest, attach
        )
    }
}

fn resources(exe: &Path) -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("RODER_FLASH_SERVER_DIR") {
        return Ok(dir.into());
    }
    Ok(exe
        .parent()
        .and_then(Path::parent)
        .context("Cannot locate Flash resources")?
        .join("Resources/flash-servers"))
}

async fn payload(platform: &str) -> Result<Payload> {
    let exe = std::env::current_exe()?;
    let dir = resources(&exe)?;
    let manifest = dir.join("manifest.json");
    if manifest.is_file() {
        let assets: BTreeMap<String, Asset> =
            serde_json::from_slice(&tokio::fs::read(&manifest).await?)?;
        let asset = assets
            .get(platform)
            .with_context(|| format!("This Flash bundle has no app-server for {platform}"))?;
        ensure!(
            asset.sha256.len() == 64 && asset.sha256.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid Flash server checksum"
        );
        return Ok(Payload {
            digest: asset.sha256.clone(),
            path: dir.join(format!("{platform}.gz")),
            compressed: true,
        });
    }
    let local = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    ensure!(
        platform == local,
        "Package a Flash app-server for {platform} in {}",
        dir.display()
    );
    let path = exe.with_file_name("roder");
    let digest = tokio::task::spawn_blocking({
        let path = path.clone();
        move || -> Result<String> {
            let mut hash = Sha256::new();
            use std::io::Read;
            let mut file = std::fs::File::open(&path).with_context(|| {
                format!("Build the roder CLI beside Flash ({})", path.display())
            })?;
            let mut buffer = [0u8; 65536];
            loop {
                let len = file.read(&mut buffer)?;
                if len == 0 {
                    break;
                }
                hash.update(&buffer[..len]);
            }
            Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
        }
    })
    .await??;
    Ok(Payload {
        digest,
        path,
        compressed: false,
    })
}

pub(super) fn shell(script: &str) -> String {
    format!("sh -c '{}'", script.replace('\'', "'\\''"))
}

fn ssh(args: &[String], command: &str) -> Command {
    let mut child = Command::new("ssh");
    child
        .args(args)
        .arg(shell(command))
        .stdin(Stdio::null())
        .kill_on_drop(true);
    child
}
async fn probe(args: &[String], command: &str) -> Result<String> {
    let out = tokio::time::timeout(Duration::from_secs(40), ssh(args, command).output())
        .await
        .context("SSH host inspection timed out")??;
    ensure!(
        out.status.success(),
        "SSH host inspection failed: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    String::from_utf8(out.stdout).context("Invalid response from SSH host")
}
pub(super) async fn prepare(args: &[String]) -> Result<Payload> {
    let platform = probe(
        args,
        r#"printf '\nRODER_PLATFORM %s %s\n' "$(uname -s)" "$(uname -m)""#,
    )
    .await?;
    let identity = platform
        .lines()
        .find_map(|l| l.strip_prefix("RODER_PLATFORM "))
        .context("Missing remote platform")?;
    let platform = match identity {
        "Darwin arm64" => "macos-aarch64",
        "Darwin x86_64" => "macos-x86_64",
        "Linux aarch64" | "Linux arm64" => "linux-aarch64",
        "Linux x86_64" | "Linux amd64" => "linux-x86_64",
        other => bail!("Unsupported Flash SSH platform: {other}"),
    };
    let image = payload(platform).await?;
    let digest = &image.digest;
    let check = format!(
        r#"{STORE}
{CHECKSUM}
file="$store/roder-{digest}"
if [ -x "$file" ]; then hash=$(checksum "$file") || exit 1; printf '\nRODER_HASH %s\n' "${{hash%% *}}"; fi"#
    );
    if probe(args, &check)
        .await?
        .lines()
        .any(|l| l.strip_prefix("RODER_HASH ") == Some(digest.as_str()))
    {
        return Ok(image);
    }
    let unpack = if image.compressed { "gzip -dc" } else { "cat" };
    let install = format!(
        r#"set -eu
umask 077
{STORE}
{CHECKSUM}
mkdir -p "$store"
tmp=$(mktemp "$store/.upload.XXXXXXXX")
trap 'rm -f "$tmp"' EXIT
trap 'exit 1' HUP INT TERM
{unpack} > "$tmp"
hash=$(checksum "$tmp")
[ "${{hash%% *}}" = "{digest}" ] || {{ echo "Flash server checksum mismatch" >&2; exit 1; }}
chmod 700 "$tmp"
"$tmp" --version >/dev/null
mv -f "$tmp" "$store/roder-{digest}""#
    );
    let input = std::fs::File::open(&image.path)
        .with_context(|| format!("Read Flash server {}", image.path.display()))?;
    let output = tokio::time::timeout(
        Duration::from_secs(600),
        ssh(args, &install).stdin(input).output(),
    )
    .await
    .context("SSH app-server upload timed out")??;
    ensure!(
        output.status.success(),
        "SSH app-server installation failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(image)
}
