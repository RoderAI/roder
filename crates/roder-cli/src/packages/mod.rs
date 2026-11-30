//! `roder install` / `roder remove` / `roder update` / `roder packages` CLI
//! (roadmap phase 97), plus the ephemeral `-e <spec>` TUI launch support and
//! the package -> process-extension merge used by the runtime builder.
//!
//! These subcommands operate directly on the `roder_config::packages` ops
//! layer (no app-server round trip): package state is plain files under the
//! user config dir and `<workspace>/.roder`.

mod display;
mod ephemeral;
mod init;

use std::path::PathBuf;

use anyhow::Context;
use roder_api::packages::{
    PackageRecord, PackageResource, PackageResourceKind, PackageScope, parse_package_resource_id,
    parse_package_spec,
};
use roder_api::process_extension::ProcessExtensionConfig;
use roder_config::packages::{
    InstallOptions, PackagePaths, SyncStatus, UpdateStatus, approve_extensions, install_package,
    list_packages, package_process_extensions, remove_package, set_filters, set_package_enabled,
    set_resource_enabled, sync_project_packages, update_packages,
};

use display::{
    PACKAGES_HELP, package_root, print_package_resources, print_packages_list, resource_summary,
};
pub(crate) use ephemeral::{apply_ephemeral_package_args, merged_process_extensions};

pub(crate) fn run_install_cli(args: &[String]) -> anyhow::Result<()> {
    let mut spec = None;
    let mut local = false;
    let mut allow_scripts = false;
    for arg in args {
        match arg.as_str() {
            "-l" | "--local" => local = true,
            "--allow-scripts" => allow_scripts = true,
            other if other.starts_with("--") => {
                anyhow::bail!("unknown install flag {other}\n{INSTALL_USAGE}")
            }
            other => {
                if spec.replace(other.to_string()).is_some() {
                    anyhow::bail!("{INSTALL_USAGE}");
                }
            }
        }
    }
    let Some(spec) = spec else {
        anyhow::bail!("{INSTALL_USAGE}");
    };
    let paths = standard_paths();
    let scope = scope_for_local(&paths, local)?;
    let installed = install_package(
        &paths,
        scope,
        &spec,
        InstallOptions {
            allow_scripts,
            ..InstallOptions::default()
        },
    )
    .with_context(|| format!("install package {spec}"))?;

    let record = &installed.record;
    println!(
        "installed {} ({}) in {} scope",
        record.package_id, record.identity, record.scope
    );
    if let Some(resolved) = &record.resolved {
        println!("  resolved: {resolved}");
    }
    println!("  resources: {}", resource_summary(&installed.resources));
    for diagnostic in &installed.diagnostics {
        println!("  warning: {diagnostic}");
    }
    let extensions: Vec<&PackageResource> = installed
        .resources
        .iter()
        .filter(|resource| resource.kind == PackageResourceKind::Extension)
        .collect();
    if !extensions.is_empty() {
        if record.extensions_approved {
            println!("  process extensions are approved and will launch");
        } else {
            println!(
                "  process extensions are pending approval; run `roder packages approve {}` to allow them to launch",
                record.package_id
            );
        }
    }
    Ok(())
}

const INSTALL_USAGE: &str = "usage: roder install <spec> [-l|--local] [--allow-scripts]";

pub(crate) fn run_remove_cli(args: &[String]) -> anyhow::Result<()> {
    let mut spec_or_id = None;
    let mut local = false;
    for arg in args {
        match arg.as_str() {
            "-l" | "--local" => local = true,
            other if other.starts_with("--") => {
                anyhow::bail!(
                    "unknown remove flag {other}\nusage: roder remove <spec-or-id> [-l|--local]"
                )
            }
            other => {
                if spec_or_id.replace(other.to_string()).is_some() {
                    anyhow::bail!("usage: roder remove <spec-or-id> [-l|--local]");
                }
            }
        }
    }
    let Some(spec_or_id) = spec_or_id else {
        anyhow::bail!("usage: roder remove <spec-or-id> [-l|--local]");
    };
    let paths = standard_paths();
    let scope = scope_for_local(&paths, local)?;
    let removed = remove_package(&paths, scope, &spec_or_id)?;
    println!(
        "removed {} ({}) from {} scope",
        removed.package_id, removed.identity, removed.scope
    );
    Ok(())
}

pub(crate) fn run_update_cli(args: &[String]) -> anyhow::Result<()> {
    let mut target = None;
    for arg in args {
        match arg.as_str() {
            // Accepted for forward compatibility: `roder update` only
            // updates packages today (binary self-update is out of scope).
            "--packages-only" => {}
            other if other.starts_with("--") => anyhow::bail!(
                "unknown update flag {other}\nusage: roder update [<spec-or-id>] [--packages-only]"
            ),
            other => {
                if target.replace(other.to_string()).is_some() {
                    anyhow::bail!("usage: roder update [<spec-or-id>] [--packages-only]");
                }
            }
        }
    }
    let paths = standard_paths();
    let outcomes = update_packages(&paths, None, target.as_deref())?;
    if outcomes.is_empty() {
        println!("no packages installed");
        return Ok(());
    }
    for outcome in outcomes {
        match outcome.status {
            UpdateStatus::Updated { resolved } => println!(
                "updated\t{}\t{}\t{}",
                outcome.package_id,
                outcome.scope,
                resolved.unwrap_or_else(|| "-".to_string())
            ),
            UpdateStatus::SkippedPinned => println!(
                "skipped\t{}\t{}\tpinned (update it explicitly with `roder update {}`)",
                outcome.package_id, outcome.scope, outcome.package_id
            ),
            UpdateStatus::Failed { message } => println!(
                "failed\t{}\t{}\t{}",
                outcome.package_id, outcome.scope, message
            ),
        }
    }
    Ok(())
}

pub(crate) fn run_packages_cli(args: &[String]) -> anyhow::Result<()> {
    match args.first().map(String::as_str) {
        None | Some("list") => print_packages_list(),
        Some("resources") => {
            let Some(id) = args.get(1) else {
                anyhow::bail!("usage: roder packages resources <package-id>");
            };
            print_package_resources(id)
        }
        Some("enable") => set_enabled_cli(args.get(1), true),
        Some("disable") => set_enabled_cli(args.get(1), false),
        Some("approve") => approve_cli(args.get(1), true),
        Some("revoke") => approve_cli(args.get(1), false),
        Some("filter") => filter_cli(&args[1..]),
        Some("sync") => sync_cli(),
        Some("init") => {
            let Some(dir) = args.get(1) else {
                anyhow::bail!("usage: roder packages init <dir>");
            };
            init::run_packages_init(dir)
        }
        Some("help") | Some("--help") | Some("-h") => {
            println!("{PACKAGES_HELP}");
            Ok(())
        }
        _ => anyhow::bail!(
            "usage: roder packages \
             <list|resources|enable|disable|approve|revoke|filter|sync|init|help>"
        ),
    }
}

/// `roder packages filter <package-id> <kind> [--clear|--none|<pattern>...]`.
fn filter_cli(args: &[String]) -> anyhow::Result<()> {
    let (Some(id), Some(kind_arg)) = (args.first(), args.get(1)) else {
        anyhow::bail!(
            "usage: roder packages filter <package-id> \
             <extensions|skills|commands|themes> [--clear|--none|<pattern>...]"
        );
    };
    let kind: PackageResourceKind = kind_arg.parse()?;
    let rest = &args[2..];
    let patterns = match rest.first().map(String::as_str) {
        None | Some("--clear") => None,
        Some("--none") => Some(Vec::new()),
        _ => Some(rest.to_vec()),
    };
    let paths = standard_paths();
    let record = find_record(&paths, id)?;
    let mut filters = record.filters.clone();
    filters.set_for_kind(kind, patterns.clone());
    let record = set_filters(&paths, id, filters)?;
    match patterns {
        None => println!(
            "cleared {kind} filter for {} (loads all)",
            record.package_id
        ),
        Some(patterns) if patterns.is_empty() => println!(
            "set {kind} filter for {} to load nothing (use +<path> entries to force-include)",
            record.package_id
        ),
        Some(patterns) => println!(
            "set {kind} filter for {}: {}",
            record.package_id,
            patterns.join(" ")
        ),
    }
    print_package_resources(&record.package_id)
}

fn set_enabled_cli(id: Option<&String>, enabled: bool) -> anyhow::Result<()> {
    let action = if enabled { "enable" } else { "disable" };
    let Some(id) = id else {
        anyhow::bail!("usage: roder packages {action} <package-id-or-resource-id>");
    };
    let paths = standard_paths();
    let record = if parse_package_resource_id(id).is_ok() {
        set_resource_enabled(&paths, id, enabled)?
    } else {
        set_package_enabled(&paths, id, enabled)?
    };
    println!("{action}d {id} ({} scope)", record.scope);
    Ok(())
}

fn approve_cli(id: Option<&String>, approved: bool) -> anyhow::Result<()> {
    let action = if approved { "approve" } else { "revoke" };
    let Some(id) = id else {
        anyhow::bail!("usage: roder packages {action} <package-id>");
    };
    let paths = standard_paths();
    let record = approve_extensions(&paths, id, approved)?;
    if !approved {
        println!(
            "revoked process extension approval for {}; its extensions will no longer launch",
            record.package_id
        );
        return Ok(());
    }
    println!("approved process extensions for {}", record.package_id);
    let launching: Vec<ProcessExtensionConfig> = package_process_extensions(&paths)
        .into_iter()
        .filter(|extension| extension_belongs_to_record(extension, &record))
        .collect();
    if launching.is_empty() {
        println!("  no enabled process extensions found in this package");
    }
    for extension in launching {
        println!(
            "  will launch: {} ({} {})",
            extension.id,
            extension.command,
            extension.args.join(" ")
        );
    }
    Ok(())
}

/// Matches a launchable extension config back to a record by manifest path:
/// package extension manifests live under the package root.
fn extension_belongs_to_record(extension: &ProcessExtensionConfig, record: &PackageRecord) -> bool {
    let Some(root) = package_root(record) else {
        return false;
    };
    PathBuf::from(&extension.manifest).starts_with(&root)
}

fn sync_cli() -> anyhow::Result<()> {
    let paths = standard_paths();
    let outcomes = sync_project_packages(&paths)?;
    if outcomes.is_empty() {
        println!("no project packages to sync");
        return Ok(());
    }
    for outcome in outcomes {
        match outcome.status {
            SyncStatus::Materialized { resolved } => println!(
                "materialized\t{}\t{}",
                outcome.package_id,
                resolved.unwrap_or_else(|| "-".to_string())
            ),
            SyncStatus::AlreadyPresent => println!("present\t{}", outcome.package_id),
            SyncStatus::Failed { message } => {
                println!("failed\t{}\t{}", outcome.package_id, message)
            }
        }
    }
    Ok(())
}

pub(super) fn standard_paths() -> PackagePaths {
    let workspace = std::env::current_dir().ok();
    PackagePaths::standard(workspace.as_deref())
}

fn scope_for_local(paths: &PackagePaths, local: bool) -> anyhow::Result<PackageScope> {
    if !local {
        return Ok(PackageScope::User);
    }
    anyhow::ensure!(
        paths.workspace.is_some(),
        "-l/--local needs a workspace; run from the workspace directory"
    );
    Ok(PackageScope::Project)
}

/// First record matching a package id or spec; project records come first in
/// `list_packages`, so the shadowing winner wins here too.
pub(super) fn find_record(paths: &PackagePaths, query: &str) -> anyhow::Result<PackageRecord> {
    let parsed_identity = parse_package_spec(query)
        .ok()
        .map(|source| source.identity());
    list_packages(paths)?
        .into_iter()
        .map(|entry| entry.record)
        .find(|record| {
            record.package_id == query
                || record.source.spec() == query
                || parsed_identity
                    .as_ref()
                    .is_some_and(|identity| &record.identity == identity)
        })
        .with_context(|| format!("package {query:?} is not installed"))
}
