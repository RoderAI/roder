use std::path::PathBuf;
use std::process::Command;

use roder_api::packages::PackageScope;
use roder_config::packages::{InstallOptions, install_package};

use crate::test_paths;

#[cfg(unix)]
fn write_stub_npm(
    dir: &std::path::Path,
    log: &std::path::Path,
    name: &str,
    version: &str,
    package_id: &str,
) -> PathBuf {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let script_path = dir.join("npm-stub");
    let script = format!(
        r#"#!/bin/sh
set -e
printf '%s\n' "$@" > "{log}"
prefix=""
prev=""
for arg in "$@"; do
  if [ "$prev" = "--prefix" ]; then prefix="$arg"; fi
  prev="$arg"
done
if [ -z "$prefix" ]; then echo "stub npm: missing --prefix" >&2; exit 1; fi
pkg="$prefix/node_modules/{name}"
mkdir -p "$pkg/skills/stub-skill"
cat > "$pkg/package.json" <<'EOF'
{{ "name": "{name}", "version": "{version}" }}
EOF
cat > "$pkg/roder.toml" <<'EOF'
[package]
id = "{package_id}"

[resources]
skills = ["skills"]
EOF
cat > "$pkg/skills/stub-skill/SKILL.md" <<'EOF'
---
name: stub-skill
description: Stub skill from the fake npm registry.
---
Stub body.
EOF
mkdir -p "$prefix/node_modules/dep-a"
printf '{{ "name": "dep-a", "version": "1.0.0" }}' > "$prefix/node_modules/dep-a/package.json"
"#,
        log = log.display(),
        name = name,
        version = version,
        package_id = package_id,
    );
    fs::write(&script_path, script).unwrap();
    fs::set_permissions(&script_path, fs::Permissions::from_mode(0o755)).unwrap();
    script_path
}

#[cfg(unix)]
#[test]
fn npm_stub_install_disables_scripts_by_default_and_records_resolved_version() {
    use std::fs;

    use roder_config::packages::{UpdateStatus, load_settings, update_packages};

    use crate::resource_ids;

    let (paths, base) = test_paths("npm-stub");
    let log = base.join("npm-argv.log");
    let stub = write_stub_npm(&base, &log, "@roder-test/demo", "1.2.3", "stub-npm-pkg");
    let options = || InstallOptions {
        npm_command: Some(vec![stub.display().to_string()]),
        ..Default::default()
    };

    let installed = install_package(
        &paths,
        PackageScope::User,
        "npm:@roder-test/demo@1.2.3",
        options(),
    )
    .unwrap();

    let argv = fs::read_to_string(&log).unwrap();
    let args: Vec<&str> = argv.lines().collect();
    assert!(args.contains(&"install"), "{args:?}");
    assert!(args.contains(&"@roder-test/demo@1.2.3"), "{args:?}");
    assert!(
        args.contains(&"--ignore-scripts"),
        "scripts must be off by default: {args:?}"
    );
    assert!(args.contains(&"--omit=dev"), "{args:?}");
    assert!(args.contains(&"--no-audit"), "{args:?}");
    assert!(args.contains(&"--no-fund"), "{args:?}");

    assert_eq!(installed.record.package_id, "stub-npm-pkg");
    assert_eq!(installed.record.resolved.as_deref(), Some("1.2.3"));
    assert!(installed.record.source.pinned());
    let store = PathBuf::from(installed.record.install_path.clone().unwrap());
    assert!(
        store.ends_with("packages/npm/@roder-test__demo"),
        "{}",
        store.display()
    );
    assert!(store.join("package.json").exists());
    assert!(
        store.join("node_modules/dep-a/package.json").exists(),
        "hoisted dependencies must move next to the package"
    );
    assert_eq!(
        resource_ids(&installed),
        vec!["stub-npm-pkg:skill/stub-skill"]
    );

    // Bulk update skips the pinned npm package without invoking npm.
    fs::remove_file(&log).unwrap();
    let outcomes = update_packages(&paths, Some(PackageScope::User), None).unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].status, UpdateStatus::SkippedPinned);
    assert!(!log.exists(), "skipped pinned npm package must not run npm");

    // `--allow-scripts` drops `--ignore-scripts` and is recorded.
    let installed = install_package(
        &paths,
        PackageScope::User,
        "npm:@roder-test/demo@1.2.3",
        InstallOptions {
            allow_scripts: true,
            ..options()
        },
    )
    .unwrap();
    assert!(installed.record.allow_scripts);
    let argv = fs::read_to_string(&log).unwrap();
    let args: Vec<&str> = argv.lines().collect();
    assert!(!args.contains(&"--ignore-scripts"), "{args:?}");
    let settings = load_settings(&paths.settings_path(PackageScope::User).unwrap()).unwrap();
    assert_eq!(settings.packages.len(), 1, "re-install must not duplicate");
}

/// Live end-to-end npm install. Opt in with:
/// `RODER_PACKAGES_LIVE=1 cargo test -p roder-config --test packages -- --ignored`
#[test]
#[ignore]
fn live_npm_install_end_to_end() {
    if std::env::var("RODER_PACKAGES_LIVE").ok().as_deref() != Some("1") {
        eprintln!("skipping live npm test: set RODER_PACKAGES_LIVE=1 to run");
        return;
    }
    if Command::new("npm").arg("--version").output().is_err() {
        eprintln!("skipping live npm test: npm not found on PATH");
        return;
    }
    let (paths, _base) = test_paths("live-npm");
    let installed = install_package(
        &paths,
        PackageScope::User,
        "npm:left-pad",
        InstallOptions::default(),
    )
    .unwrap();
    assert_eq!(installed.record.package_id, "left-pad");
    assert!(installed.record.resolved.is_some());
    let store = PathBuf::from(installed.record.install_path.clone().unwrap());
    assert!(store.join("package.json").exists());
    assert!(installed.record.content_hash.is_some());
}
