//! Materialize persisted image inputs for a resumed timeline. A thread may be remote,
//! so only embedded content can supply a file, never a path from its transcript.
use base64::{Engine, engine::general_purpose::STANDARD};
use roder_api::transcript::InputImage;
use sha2::{Digest, Sha256};
use std::{io::Write, path::PathBuf};

#[derive(Debug, Default)]
pub(in crate::app) struct StoredImages(Option<tempfile::TempDir>);

impl StoredImages {
    pub(super) fn paths(&mut self, images: &[InputImage]) -> Vec<PathBuf> {
        images
            .iter()
            .filter_map(|image| self.materialize(&image.image_url))
            .collect()
    }

    pub(in crate::app) fn materialize(&mut self, url: &str) -> Option<PathBuf> {
        let (mime, encoded) = url.strip_prefix("data:image/")?.split_once(";base64,")?;
        let extension = match mime {
            "jpeg" => "jpg",
            "png" | "gif" | "webp" | "bmp" | "tiff" | "avif" | "heic" | "heif" => mime,
            "svg+xml" => "svg",
            _ => return None,
        };
        if self.0.is_none() {
            self.0 = Some(tempfile::tempdir().ok()?);
        }
        let dir = self.0.as_ref()?.path();
        let hash = Sha256::digest(encoded.as_bytes());
        let path = dir.join(format!(
            "image-{}.{extension}",
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash)
        ));
        if !path.exists() {
            let bytes = STANDARD.decode(encoded).ok()?;
            let mut file = tempfile::NamedTempFile::new_in(dir).ok()?;
            file.write_all(&bytes).ok()?;
            file.persist(&path).ok()?;
        }
        Some(path)
    }
}

/// A dropped file may belong to another app's temporary drag session. Snapshot
/// it while it exists so editing or reopening the draft always uses those bytes.
pub(in crate::app) fn cache_attachment(source: &std::path::Path) -> anyhow::Result<PathBuf> {
    let name = source
        .file_name()
        .ok_or_else(|| anyhow::anyhow!("Missing attachment filename"))?;
    anyhow::ensure!(
        std::fs::metadata(source)?.is_file(),
        "Expected a regular file"
    );
    cache_bytes(name, std::fs::File::open(source)?)
}

pub(in crate::app) fn cache_clipboard_image(
    extension: &str,
    bytes: &[u8],
) -> anyhow::Result<PathBuf> {
    anyhow::ensure!(
        !bytes.is_empty() && extension.bytes().all(|ch| ch.is_ascii_alphanumeric()),
        "Invalid clipboard image"
    );
    cache_bytes(
        std::ffi::OsStr::new(&format!("Clipboard.{extension}")),
        bytes,
    )
}

fn cache_bytes(name: &std::ffi::OsStr, mut input: impl std::io::Read) -> anyhow::Result<PathBuf> {
    let root = roder_config::config_dir()
        .join("desktop")
        .join("attachments");
    std::fs::create_dir_all(&root)?;
    let mut copy = tempfile::NamedTempFile::new_in(&root)?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 32 * 1024];
    loop {
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        copy.write_all(&buffer[..count])?;
    }
    let dir = root.join(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(hash.finalize()));
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(name);
    if let Err(e) = copy.persist_noclobber(&path)
        && e.error.kind() != std::io::ErrorKind::AlreadyExists
    {
        return Err(e.error.into());
    }
    Ok(path)
}

pub(in crate::app) fn cache_inline(image: &InputImage) -> Option<PathBuf> {
    let mut images = StoredImages::default();
    cache_attachment(&images.materialize(&image.image_url)?).ok()
}
