//! Only a verified, notarized Flash bundle may replace the current installation.
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) const EXECUTABLE: &str = "Contents/MacOS/roder-gpui";
const BUNDLE: &str = "Roder Flash.app";
// The identifier alone is public and can be copied by any signer. Allow
// certificate rotation within the project's Developer ID Application team.
const REQUIREMENT: &str = r#"identifier "sh.roder.workspace" and anchor apple generic and certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = "7UNZ734ZYN" and notarized"#;

pub(super) fn installation(exe: &Path, home: &Path) -> Option<PathBuf> {
    [PathBuf::from("/Applications"), home.join("Applications")]
        .into_iter()
        .map(|dir| dir.join(BUNDLE))
        .find(|app| exe == app.join(EXECUTABLE))
}

#[derive(Deserialize)]
struct Info {
    #[serde(rename = "CFBundleIdentifier")]
    id: String,
    #[serde(rename = "CFBundleExecutable")]
    executable: String,
    #[serde(rename = "CFBundleVersion")]
    build: String,
    #[serde(rename = "CFBundleShortVersionString")]
    version: String,
}

fn run(command: &mut Command, action: &str) -> Result<Vec<u8>> {
    let result = command.output().with_context(|| action.to_owned())?;
    ensure!(
        result.status.success(),
        "{action}. {}",
        String::from_utf8_lossy(&result.stderr).trim()
    );
    Ok(result.stdout)
}

pub(super) fn version(app: &Path) -> Result<Version> {
    ensure!(
        app.symlink_metadata()?.is_dir(),
        "Expected a Flash application directory"
    );
    let data = run(
        Command::new("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-"])
            .arg(app.join("Contents/Info.plist")),
        "Could not read the application version",
    )?;
    let info: Info = serde_json::from_slice(&data)?;
    ensure!(
        info.id == "sh.roder.workspace"
            && info.executable == "roder-gpui"
            && info.build == info.version
            && app.join(EXECUTABLE).symlink_metadata()?.is_file(),
        "Unexpected Flash bundle identity"
    );
    Ok(Version::parse(&info.version)?)
}

pub(super) fn verify(app: &Path, expected: &Version) -> Result<()> {
    run(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(format!("-R={REQUIREMENT}"))
            .arg(app),
        "Flash signature or notarization check failed",
    )?;
    run(
        Command::new("/usr/sbin/spctl")
            .args(["--assess", "--type", "execute"])
            .arg(app),
        "macOS declined the Flash update",
    )?;
    ensure!(
        version(app)? == *expected,
        "Release and bundle versions differ"
    );
    Ok(())
}

fn exchange(a: &Path, b: &Path) -> std::io::Result<()> {
    let a = CString::new(a.as_os_str().as_bytes())?;
    let b = CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: both paths are live, NUL-terminated strings for the duration of
    // renamex_np. RENAME_SWAP requires both to exist and never unlinks either.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn apply(
    app: &Path,
    archive: &Path,
    current: &Version,
    next: &Version,
    installing: impl FnOnce(),
) -> Result<()> {
    ensure!(next > current, "Refusing to downgrade or reinstall Flash");
    let staging = tempfile::Builder::new()
        .prefix(".flash-update-")
        .tempdir_in(app.parent().context("Missing application directory")?)
        .context("Flash needs write access to its Applications folder")?;
    run(
        Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(archive)
            .arg(staging.path()),
        "Could not unpack the Flash update",
    )?;
    let candidate = staging.path().join(BUNDLE);
    verify(&candidate, next)?;

    // A second workspace or an external installer may have upgraded Flash
    // during the download. Never overwrite a different installation.
    let installed = fs::File::open(app)?;
    installed
        .try_lock()
        .context("Another installation is in progress")?;
    ensure!(
        version(app)? == *current,
        "Flash changed during the update. Please check again."
    );
    installing();
    exchange(&candidate, app).context("Could not replace Flash in Applications")?;
    // The old bundle now lives in staging. Roll back before dropping it if
    // verification at the final path fails.
    if let Err(error) = verify(app, next) {
        if let Err(rollback) = exchange(&candidate, app) {
            let backup = staging.keep();
            anyhow::bail!(
                "Could not restore the previous Flash build ({rollback}). Backup at {}",
                backup.display()
            );
        }
        return Err(error);
    }
    Ok(())
}
