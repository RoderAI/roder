use std::collections::BTreeMap;
use std::path::PathBuf;

use roder_api::packages::{PackageRecord, PackageResource, PackageResourceKind, PackageSource};
use roder_config::packages::{enumerate_resources, list_packages, load_package_manifest};

use super::{find_record, standard_paths};

pub(crate) const PACKAGES_HELP: &str = "\
Roder packages: installable bundles of process extensions, skills, slash
commands, and themes fetched from npm, git, or a local path.

usage:
  roder install <spec> [-l|--local] [--allow-scripts]
      Install a package for your user, or into this workspace with -l.
      Specs: npm:<name>[@version], git:<url>[@ref], a protocol URL, or a
      local path. --allow-scripts permits npm lifecycle scripts.
  roder remove <spec-or-id> [-l|--local]
      Remove an installed package (user scope, or project scope with -l).
  roder update [<spec-or-id>] [--packages-only]
      Update installed packages in both scopes. Bulk update skips pinned
      npm versions. --packages-only is accepted for forward compatibility
      and currently behaves identically: binary self-update is not part of
      `roder update` yet.
  roder packages [list]
      List installed packages from both scopes.
  roder packages resources <package-id>
      List a package's resources with their enabled state and resource ids.
  roder packages enable|disable <package-id-or-resource-id>
      Toggle a whole package, or one resource by id
      (<package-id>:<kind>/<name>).
  roder packages approve|revoke <package-id>
      Allow (or forbid) a package's process extensions to launch.
  roder packages filter <package-id> <kind> [--clear|--none|<pattern>...]
      Narrow which resources of one kind load: include globs, !excludes,
      +path/-path exact forces. --clear loads all, --none loads nothing.
  roder packages sync
      Materialize missing project-scope package stores (e.g. after cloning
      a repo with a committed .roder/packages.json).
  roder packages init <dir>
      Scaffold a new package: roder.toml, a skill, a command, a theme, and
      a Python process extension.
  roder packages help
      Show this help.

ephemeral packages (TUI launch):
  roder -e <spec> [--approve-ephemeral-extensions]
      Load packages for this run only without installing them. Repeatable.
      Process extensions from ephemeral packages launch only when
      --approve-ephemeral-extensions is also passed.";

pub(super) fn print_packages_list() -> anyhow::Result<()> {
    let paths = standard_paths();
    let listed = list_packages(&paths)?;
    if listed.is_empty() {
        println!("no packages installed; run `roder install <spec>` (see `roder packages help`)");
        return Ok(());
    }
    println!("ID\tSOURCE\tSCOPE\tENABLED\tPINNED\tEXTENSIONS\tPATH");
    let mut diagnostics = Vec::new();
    for entry in &listed {
        let record = &entry.record;
        let (resources, resource_diagnostics) = record_resources(record);
        diagnostics.extend(
            resource_diagnostics
                .into_iter()
                .map(|diagnostic| format!("{}: {diagnostic}", record.package_id)),
        );
        let has_extensions = resources
            .iter()
            .any(|resource| resource.kind == PackageResourceKind::Extension);
        let extensions = if !has_extensions {
            "-"
        } else if record.extensions_approved {
            "approved"
        } else {
            "pending"
        };
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}{}",
            record.package_id,
            record.source.spec(),
            record.scope,
            if record.enabled {
                "enabled"
            } else {
                "disabled"
            },
            if record.source.pinned() {
                "pinned"
            } else {
                "-"
            },
            extensions,
            package_root_display(record),
            if entry.shadowed_by_project {
                "\t[shadowed by project]"
            } else {
                ""
            },
        );
    }
    for diagnostic in diagnostics {
        println!("warning: {diagnostic}");
    }
    Ok(())
}

pub(super) fn print_package_resources(id: &str) -> anyhow::Result<()> {
    let paths = standard_paths();
    let record = find_record(&paths, id)?;
    let (resources, diagnostics) = record_resources(&record);
    if resources.is_empty() {
        println!("{} declares no resources", record.package_id);
    }
    for resource in resources {
        println!(
            "{}\t{}\t{}\t{}",
            resource.id(),
            if resource.enabled {
                "enabled"
            } else {
                "disabled"
            },
            resource.kind,
            resource.path
        );
    }
    for diagnostic in diagnostics {
        println!("warning: {diagnostic}");
    }
    Ok(())
}

/// Enumerates a record's resources from its root (works for disabled
/// packages too; their resources report enabled = false).
fn record_resources(record: &PackageRecord) -> (Vec<PackageResource>, Vec<String>) {
    let Some(root) = package_root(record) else {
        return (
            Vec::new(),
            vec![
                "package has no materialized root; run `roder packages sync` or reinstall"
                    .to_string(),
            ],
        );
    };
    if !root.is_dir() {
        return (
            Vec::new(),
            vec![format!(
                "package root {} is missing; run `roder packages sync` or reinstall",
                root.display()
            )],
        );
    }
    let (manifest, mut diagnostics) = match load_package_manifest(&root, &record.source) {
        Ok(loaded) => loaded,
        Err(err) => return (Vec::new(), vec![format!("{err:#}")]),
    };
    let (resources, resource_diagnostics) = enumerate_resources(&root, &manifest.spec, record);
    diagnostics.extend(resource_diagnostics);
    (resources, diagnostics)
}

pub(super) fn package_root(record: &PackageRecord) -> Option<PathBuf> {
    if let Some(install_path) = &record.install_path {
        return Some(PathBuf::from(install_path));
    }
    match &record.source {
        PackageSource::LocalPath { path } => Some(PathBuf::from(path)),
        _ => None,
    }
}

fn package_root_display(record: &PackageRecord) -> String {
    package_root(record)
        .map(|root| root.display().to_string())
        .unwrap_or_else(|| "-".to_string())
}

/// Counts by kind plus names, e.g.
/// `1 command (greet); 1 extension (hello-tools); 2 skills (a, b)`.
pub(super) fn resource_summary(resources: &[PackageResource]) -> String {
    if resources.is_empty() {
        return "none".to_string();
    }
    let mut by_kind: BTreeMap<PackageResourceKind, Vec<&str>> = BTreeMap::new();
    for resource in resources {
        by_kind
            .entry(resource.kind)
            .or_default()
            .push(resource.name.as_str());
    }
    by_kind
        .iter()
        .map(|(kind, names)| {
            format!(
                "{} {}{} ({})",
                names.len(),
                kind,
                if names.len() == 1 { "" } else { "s" },
                names.join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}
