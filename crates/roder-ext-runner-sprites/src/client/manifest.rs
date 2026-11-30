use std::path::{Component, Path};

use anyhow::{Context, bail};
use roder_api::remote_runner::{RunnerManifest, RunnerMountCapabilities};
use roder_ext_runner_hosted_common::config::shell_quote;
use roder_ext_runner_hosted_common::validation::validate_mounts;

use super::SpritesClient;
use crate::config::PROVIDER_ID;
use crate::filesystem::normalize_workspace_path;

impl SpritesClient {
    pub async fn materialize_manifest(
        &self,
        sprite_name: &str,
        manifest: &RunnerManifest,
    ) -> anyhow::Result<()> {
        validate_mounts(
            PROVIDER_ID,
            &manifest.mounts,
            &RunnerMountCapabilities {
                provider_native: true,
                ..Default::default()
            },
        )?;
        for entry in &manifest.entries {
            let source = &entry.source;
            let target = normalize_workspace_path(&entry.target)?;
            if source.is_file() {
                let contents = tokio::fs::read(source)
                    .await
                    .with_context(|| format!("read manifest source {}", source.display()))?;
                self.write_file_bytes(sprite_name, &target, contents)
                    .await?;
            } else if source.is_dir() {
                self.materialize_manifest_dir(sprite_name, source, &target)
                    .await?;
            } else {
                bail!("runner manifest source {} does not exist", source.display());
            }
        }
        Ok(())
    }

    async fn materialize_manifest_dir(
        &self,
        sprite_name: &str,
        source: &Path,
        target: &str,
    ) -> anyhow::Result<()> {
        let archive = build_manifest_archive(source)?;
        let archive_path = format!(".roder/manifests/{}.tar", uuid::Uuid::new_v4().simple());
        self.write_file_bytes(sprite_name, &archive_path, archive)
            .await?;
        let extract_dir = if target.is_empty() { "." } else { target };
        self.run_install_shell(
            sprite_name,
            format!(
                "mkdir -p {} && tar -xf {} -C {} && rm -f {}",
                shell_quote(extract_dir),
                shell_quote(&archive_path),
                shell_quote(extract_dir),
                shell_quote(&archive_path)
            ),
        )
        .await?;
        Ok(())
    }
}

fn build_manifest_archive(source: &Path) -> anyhow::Result<Vec<u8>> {
    let mut archive = tar::Builder::new(Vec::new());
    {
        let mut pending = vec![source.to_path_buf()];
        while let Some(dir) = pending.pop() {
            let entries = std::fs::read_dir(&dir)
                .with_context(|| format!("read manifest directory {}", dir.display()))?;
            for entry in entries {
                let entry = entry
                    .with_context(|| format!("read manifest directory entry {}", dir.display()))?;
                let path = entry.path();
                let file_type = entry
                    .file_type()
                    .with_context(|| format!("stat manifest source {}", path.display()))?;
                let relative = path.strip_prefix(source).with_context(|| {
                    format!("strip manifest source prefix {}", source.display())
                })?;
                if should_skip_manifest_entry(relative, file_type.is_dir()) {
                    continue;
                }
                if file_type.is_dir() {
                    pending.push(path);
                } else if file_type.is_file() {
                    archive
                        .append_path_with_name(&path, relative)
                        .with_context(|| format!("archive manifest source {}", path.display()))?;
                }
            }
        }
    }
    archive.finish().context("finish manifest archive")?;
    archive.into_inner().context("read manifest archive")
}

fn should_skip_manifest_entry(relative: &Path, is_dir: bool) -> bool {
    if !is_dir {
        return false;
    }
    let components = relative
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>();
    if components.first().map(|name| name.as_ref()) == Some("roadmap")
        && components.get(1).map(|name| name.as_ref()) == Some("assets")
    {
        return true;
    }
    let Some(Component::Normal(name)) = relative.components().next() else {
        return false;
    };
    matches!(
        name.to_string_lossy().as_ref(),
        ".git"
            | ".hg"
            | ".svn"
            | ".roder"
            | ".codex"
            | "target"
            | "node_modules"
            | ".next"
            | "dist"
            | "build"
    )
}
