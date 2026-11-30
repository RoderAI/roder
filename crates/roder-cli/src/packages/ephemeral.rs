use std::path::PathBuf;

use anyhow::Context;
use roder_api::packages::{PackageScope, PackageSource, parse_package_spec};
use roder_api::process_extension::ProcessExtensionConfig;
use roder_config::packages::{
    InstallOptions, PackagePaths, RODER_EPHEMERAL_APPROVE_ENV, RODER_EPHEMERAL_PACKAGES_ENV,
    install_package, package_process_extensions,
};

/// `-e <spec>` / `--extension <spec>` (repeatable) on the default TUI launch
/// path: resolve local paths in place, install other sources into a fresh
/// temp store, and export the ephemeral env vars before the registry/config
/// is built. Returns the args with the ephemeral flags stripped.
pub(crate) fn apply_ephemeral_package_args(args: &[String]) -> anyhow::Result<Vec<String>> {
    let mut stripped = Vec::with_capacity(args.len());
    let mut specs = Vec::new();
    let mut approve = false;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-e" | "--extension" => {
                let Some(spec) = args.get(i + 1) else {
                    anyhow::bail!("{} requires a package spec", args[i]);
                };
                specs.push(spec.clone());
                i += 1;
            }
            arg if arg.starts_with("--extension=") => {
                specs.push(arg["--extension=".len()..].to_string());
            }
            "--approve-ephemeral-extensions" => approve = true,
            _ => stripped.push(args[i].clone()),
        }
        i += 1;
    }
    if specs.is_empty() {
        if approve {
            eprintln!(
                "warning: --approve-ephemeral-extensions has no effect without -e/--extension"
            );
        }
        return Ok(stripped);
    }
    let mut roots = Vec::new();
    for spec in &specs {
        let root = resolve_ephemeral_root(spec)?;
        println!("ephemeral package: {spec} -> {}", root.display());
        roots.push(root);
    }
    let joined = std::env::join_paths(&roots).context("join ephemeral package roots")?;
    // SAFETY: applied at CLI startup before the registry/config is built or
    // read, mirroring the --config-dir override in main.
    unsafe {
        std::env::set_var(RODER_EPHEMERAL_PACKAGES_ENV, &joined);
        if approve {
            std::env::set_var(RODER_EPHEMERAL_APPROVE_ENV, "1");
        }
    }
    Ok(stripped)
}

/// Local paths load in place; npm/git specs install into a throwaway store
/// for this run and contribute their materialized root.
fn resolve_ephemeral_root(spec: &str) -> anyhow::Result<PathBuf> {
    let source = parse_package_spec(spec)
        .with_context(|| format!("parse ephemeral package spec {spec:?}"))?;
    if let PackageSource::LocalPath { path } = &source {
        let root = resolve_local_path(path)?;
        anyhow::ensure!(
            root.is_dir(),
            "ephemeral package path {} does not exist or is not a directory",
            root.display()
        );
        return Ok(root);
    }
    let temp = std::env::temp_dir().join(format!(
        "roder-ephemeral-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::create_dir_all(&temp)
        .with_context(|| format!("create ephemeral package store {}", temp.display()))?;
    let paths = PackagePaths {
        user_dir: temp,
        workspace: None,
        ephemeral_roots: Vec::new(),
        ephemeral_extensions_approved: false,
    };
    let installed = install_package(&paths, PackageScope::User, spec, InstallOptions::default())
        .with_context(|| format!("fetch ephemeral package {spec}"))?;
    installed
        .record
        .install_path
        .map(PathBuf::from)
        .with_context(|| format!("ephemeral package {spec} produced no materialized root"))
}

fn resolve_local_path(path: &str) -> anyhow::Result<PathBuf> {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .context("cannot resolve `~`: no home directory")
    };
    let expanded = if path == "~" {
        home()?
    } else if let Some(rest) = path.strip_prefix("~/") {
        home()?.join(rest)
    } else {
        PathBuf::from(path)
    };
    let absolute = if expanded.is_absolute() {
        expanded
    } else {
        std::env::current_dir()
            .context("resolve relative package path")?
            .join(expanded)
    };
    Ok(std::fs::canonicalize(&absolute).unwrap_or(absolute))
}

/// Config-declared `[[process_extensions]]` entries merged with
/// approval-gated package process extensions. A config entry explicitly
/// configured by the user beats a package-provided one with the same id.
pub(crate) fn merged_process_extensions(
    configured: Vec<ProcessExtensionConfig>,
    workspace: Option<&std::path::Path>,
) -> Vec<ProcessExtensionConfig> {
    let mut merged = configured;
    let paths = PackagePaths::standard(workspace);
    for extension in package_process_extensions(&paths) {
        if let Some(existing) = merged.iter().find(|existing| existing.id == extension.id) {
            eprintln!(
                "warning: package process extension {:?} is shadowed by an existing entry ({})",
                extension.id, existing.manifest
            );
            continue;
        }
        merged.push(extension);
    }
    merged
}
