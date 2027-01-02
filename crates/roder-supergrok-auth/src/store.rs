//! The sign-in file and the lock that keeps processes from refreshing it at once.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{Tokens, normalize};

/// Longer than a whole refresh can take: two requests of up to 15 seconds.
const LOCK_TIMEOUT: Duration = Duration::from_secs(45);
const LOCK_POLL: Duration = Duration::from_millis(50);

#[derive(Clone)]
pub struct Store {
    /// The folder the token files live in.
    auth_dir: PathBuf,
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

impl Store {
    /// The embedding program's sign-in folder, else `auth/` under Roder's
    /// data folder.
    pub fn new() -> Self {
        Self::in_dir(roder_api::cli_identity::auth_dir_or(
            roder_data_dir().join("auth"),
        ))
    }

    pub(crate) fn in_dir(auth_dir: PathBuf) -> Self {
        Self { auth_dir }
    }

    pub fn load(&self) -> anyhow::Result<Tokens> {
        let path = self.path();
        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Tokens::default());
            }
            Err(err) => return Err(err.into()),
        };
        // Older versions left this file readable by other users. Failing to
        // tighten it must not block sign-in.
        let _ = make_private(&path);
        if contents.trim().is_empty() {
            return Ok(Tokens::default());
        }
        let mut tokens: Tokens = serde_json::from_str(&contents)?;
        normalize(&mut tokens);
        Ok(tokens)
    }

    /// Replaces the sign-in in one step, readable only by this user. Callers
    /// hold [`Store::lock`].
    pub(crate) fn save(&self, mut tokens: Tokens) -> anyhow::Result<()> {
        normalize(&mut tokens);
        // Follow a symlinked sign-in file rather than replace the link.
        let path = fs::canonicalize(self.path()).unwrap_or_else(|_| self.path());
        let dir = path.parent().unwrap_or(&self.auth_dir);
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(&serde_json::to_vec_pretty(&tokens)?)?;
        file.write_all(b"\n")?;
        file.as_file().sync_all()?;
        file.persist(&path)?;
        Ok(())
    }

    /// Callers hold [`Store::lock`].
    pub(crate) fn delete(&self) -> anyhow::Result<()> {
        match fs::remove_file(self.path()) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
            _ => Ok(()),
        }
    }

    /// Waits for exclusive use of the sign-in, released when the file drops.
    /// The lock file is never deleted: unlinking it would let two processes
    /// hold "the" lock and spend the same single-use refresh token.
    pub(crate) async fn lock(&self) -> anyhow::Result<File> {
        fs::create_dir_all(&self.auth_dir)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.auth_dir.join("supergrok.lock"))?;
        let deadline = Instant::now() + LOCK_TIMEOUT;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    tokio::time::sleep(LOCK_POLL).await;
                }
                Err(TryLockError::WouldBlock) => {
                    anyhow::bail!("timed out waiting for another Roder to refresh the Grok sign-in")
                }
                Err(TryLockError::Error(err)) => return Err(err.into()),
            }
        }
    }

    pub(crate) fn path(&self) -> PathBuf {
        self.auth_dir.join("supergrok.json")
    }
}

#[cfg(unix)]
fn make_private(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if fs::metadata(path)?.permissions().mode() & 0o077 != 0 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn make_private(_path: &Path) -> std::io::Result<()> {
    Ok(())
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
