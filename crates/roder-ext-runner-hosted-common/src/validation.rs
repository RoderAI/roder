use std::path::{Component, Path};

use roder_api::remote_runner::{RunnerMount, RunnerMountCapabilities, RunnerMountKind};

/// Validate that every requested mount is supported by `capabilities`.
pub fn validate_mounts(
    provider_id: &str,
    mounts: &[RunnerMount],
    capabilities: &RunnerMountCapabilities,
) -> anyhow::Result<()> {
    for mount in mounts {
        validate_mount_supported(provider_id, mount, capabilities)?;
    }
    Ok(())
}

/// Validate that a single mount kind is supported by `capabilities`.
pub fn validate_mount_supported(
    provider_id: &str,
    mount: &RunnerMount,
    capabilities: &RunnerMountCapabilities,
) -> anyhow::Result<()> {
    let supported = match mount.intent.kind {
        RunnerMountKind::S3 => capabilities.s3,
        RunnerMountKind::Gcs => capabilities.gcs,
        RunnerMountKind::R2 => capabilities.r2,
        RunnerMountKind::AzureBlob => capabilities.azure_blob,
        RunnerMountKind::BoxStorage => capabilities.box_storage,
        RunnerMountKind::ProviderNative => capabilities.provider_native,
    };
    if !supported {
        anyhow::bail!(
            "{provider_id} runner does not support {:?} mounts",
            mount.intent.kind
        );
    }
    Ok(())
}

/// Validate and normalize a workspace-relative path, rejecting absolute paths,
/// parent-directory escapes, and empty paths.
pub fn normalize_workspace_path(path: &Path) -> anyhow::Result<String> {
    if path.is_absolute() {
        anyhow::bail!("runner path must be workspace-relative");
    }
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().to_string()),
            Component::CurDir => {}
            Component::ParentDir => anyhow::bail!("runner path cannot escape workspace"),
            Component::RootDir | Component::Prefix(_) => {
                anyhow::bail!("runner path must be workspace-relative")
            }
        }
    }
    if parts.is_empty() {
        anyhow::bail!("runner path cannot be empty");
    }
    Ok(parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_escapes_and_normalizes_relative_paths() {
        assert!(normalize_workspace_path(Path::new("../secret")).is_err());
        assert!(normalize_workspace_path(Path::new("/tmp/secret")).is_err());
        assert!(normalize_workspace_path(Path::new(".")).is_err());
        assert_eq!(
            normalize_workspace_path(Path::new("./src/lib.rs")).unwrap(),
            "src/lib.rs"
        );
    }
}
