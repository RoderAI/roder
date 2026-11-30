use std::fs;
use std::path::PathBuf;

use roder_api::packages::{PackageResourceKind, PackageScope, PackageSource};
use roder_config::packages::{
    InstallOptions, ManifestSourceKind, UpdateStatus, install_package, load_package_manifest,
    load_settings, update_packages,
};

use crate::{fixture_root, git, init_origin_repo, resource_ids, test_paths, write};

#[test]
fn local_path_install_records_and_enumerates_all_resource_kinds() {
    let (paths, _base) = test_paths("local-install");
    let fixture = fixture_root();

    let installed = install_package(
        &paths,
        PackageScope::User,
        &fixture.display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();

    let record = &installed.record;
    assert_eq!(record.package_id, "demo-pkg");
    assert_eq!(record.scope, PackageScope::User);
    assert_eq!(record.install_path, None, "local paths load in place");
    assert!(record.enabled);
    assert!(!record.allow_scripts);
    assert!(!record.extensions_approved);
    assert!(record.content_hash.is_some());
    assert_eq!(
        record.source,
        PackageSource::LocalPath {
            path: fixture.display().to_string()
        }
    );

    let ids = resource_ids(&installed);
    assert!(
        ids.contains(&"demo-pkg:skill/changelog".to_string()),
        "{ids:?}"
    );
    assert!(
        ids.contains(&"demo-pkg:command/greet".to_string()),
        "{ids:?}"
    );
    assert!(
        ids.contains(&"demo-pkg:theme/demo-dark".to_string()),
        "{ids:?}"
    );
    assert!(
        ids.contains(&"demo-pkg:extension/hello-tools".to_string()),
        "{ids:?}"
    );
    assert_eq!(installed.resources.len(), 4);
    let extension = installed
        .resources
        .iter()
        .find(|resource| resource.kind == PackageResourceKind::Extension)
        .unwrap();
    assert!(extension.requires_approval);
    assert_eq!(extension.path, "extensions/hello/roder-extension.toml");

    // Settings file landed in the user scope dir.
    let settings = load_settings(&paths.settings_path(PackageScope::User).unwrap()).unwrap();
    assert_eq!(settings.packages.len(), 1);

    // Relative specs resolve against `resolve_base`.
    let installed_relative = install_package(
        &paths,
        PackageScope::User,
        "./demo-pkg",
        InstallOptions {
            resolve_base: Some(fixture.parent().unwrap().to_path_buf()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        installed_relative.record.identity,
        installed.record.identity
    );
    let settings = load_settings(&paths.settings_path(PackageScope::User).unwrap()).unwrap();
    assert_eq!(settings.packages.len(), 1, "re-install must not duplicate");
}

#[test]
fn empty_root_installs_with_zero_resources_and_diagnostic() {
    let (paths, base) = test_paths("empty-root");
    let empty = base.join("empty-pkg");
    fs::create_dir_all(&empty).unwrap();

    let installed = install_package(
        &paths,
        PackageScope::User,
        &empty.display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();

    assert_eq!(installed.record.package_id, "empty-pkg");
    assert!(installed.resources.is_empty());
    assert!(
        installed
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("declares no resources")),
        "{:?}",
        installed.diagnostics
    );
}

#[test]
fn conventional_dirs_only_package_derives_id_and_enumerates() {
    let (paths, base) = test_paths("conventional");
    let root = base.join("conv-pkg");
    write(
        &root.join("skills/release-notes/SKILL.md"),
        "---\nname: release-notes\ndescription: Notes.\n---\nBody.\n",
    );
    write(
        &root.join("commands/ship.md"),
        "---\ndescription: Ship\n---\nShip it.\n",
    );
    write(
        &root.join("themes/conv-light.css"),
        ":root { --bg: #fff; }\n",
    );
    write(
        &root.join("extensions/probe/roder-extension.toml"),
        "id = \"probe\"\nname = \"Probe\"\nversion = \"0.1.0\"\napi_version = \"^0.1\"\nprovides = [{ type = \"event_sink\", id = \"probe-sink\" }]\n\n[launch]\ncommand = \"python3\"\nargs = [\"probe.py\"]\n",
    );

    let source = PackageSource::LocalPath {
        path: root.display().to_string(),
    };
    let (manifest, _diagnostics) = load_package_manifest(&root, &source).unwrap();
    assert_eq!(manifest.source, ManifestSourceKind::Conventional);

    let installed = install_package(
        &paths,
        PackageScope::User,
        &root.display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();
    assert_eq!(installed.record.package_id, "conv-pkg");
    let ids = resource_ids(&installed);
    assert!(
        ids.contains(&"conv-pkg:skill/release-notes".to_string()),
        "{ids:?}"
    );
    assert!(
        ids.contains(&"conv-pkg:command/ship".to_string()),
        "{ids:?}"
    );
    assert!(
        ids.contains(&"conv-pkg:theme/conv-light".to_string()),
        "{ids:?}"
    );
    assert!(
        ids.contains(&"conv-pkg:extension/probe".to_string()),
        "{ids:?}"
    );
}

#[test]
fn package_json_roder_key_declares_resources_and_falls_back_to_derived_id() {
    let (paths, base) = test_paths("package-json");
    let root = base.join("json-demo");
    write(
        &root.join("package.json"),
        r#"{
  "name": "@roder-test/json-demo",
  "version": "2.0.0",
  "keywords": ["roder-package"],
  "roder": {
    "id": "json-pkg",
    "skills": ["skills"],
    "commands": ["commands"]
  }
}
"#,
    );
    write(
        &root.join("skills/triage/SKILL.md"),
        "---\nname: triage\ndescription: Triage.\n---\nBody.\n",
    );
    write(
        &root.join("commands/triage.md"),
        "---\ndescription: Triage\n---\nGo.\n",
    );
    // Present on disk but NOT declared in the roder key: must not enumerate.
    write(&root.join("themes/sneaky.css"), ":root {}\n");

    let source = PackageSource::LocalPath {
        path: root.display().to_string(),
    };
    let (manifest, _diagnostics) = load_package_manifest(&root, &source).unwrap();
    assert_eq!(manifest.source, ManifestSourceKind::PackageJson);
    assert_eq!(manifest.spec.id, "json-pkg");
    assert_eq!(manifest.spec.version.as_deref(), Some("2.0.0"));

    let installed = install_package(
        &paths,
        PackageScope::User,
        &root.display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();
    let ids = resource_ids(&installed);
    assert!(
        ids.contains(&"json-pkg:skill/triage".to_string()),
        "{ids:?}"
    );
    assert!(
        ids.contains(&"json-pkg:command/triage".to_string()),
        "{ids:?}"
    );
    assert!(
        !ids.iter().any(|id| id.contains(":theme/")),
        "undeclared themes must not enumerate: {ids:?}"
    );

    // No explicit id: falls back to derive_package_id (directory name).
    let fallback_root = base.join("fallback-demo");
    write(
        &fallback_root.join("package.json"),
        r#"{ "name": "fallback", "roder": { "skills": ["skills"] } }"#,
    );
    write(
        &fallback_root.join("skills/helper/SKILL.md"),
        "---\nname: helper\ndescription: Helper.\n---\nBody.\n",
    );
    let installed = install_package(
        &paths,
        PackageScope::User,
        &fallback_root.display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();
    assert_eq!(installed.record.package_id, "fallback-demo");
}

#[test]
fn duplicate_package_id_in_scope_is_rejected_with_actionable_error() {
    let (paths, base) = test_paths("duplicate-id");
    for name in ["first", "second"] {
        let root = base.join(name);
        write(
            &root.join("roder.toml"),
            "[package]\nid = \"same-id\"\n\n[resources]\nskills = []\n",
        );
    }
    install_package(
        &paths,
        PackageScope::User,
        &base.join("first").display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();
    let err = install_package(
        &paths,
        PackageScope::User,
        &base.join("second").display().to_string(),
        InstallOptions::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("same-id"), "{err}");
    assert!(err.contains("already used"), "{err}");
}

#[test]
fn git_install_from_local_repo_and_pinned_tag() {
    let (paths, base) = test_paths("git-install");
    let (origin, url) = init_origin_repo(&base);
    let head = git(&origin, &["rev-parse", "HEAD"]);

    let installed = install_package(
        &paths,
        PackageScope::User,
        &format!("git:{url}"),
        InstallOptions::default(),
    )
    .unwrap();
    assert_eq!(installed.record.package_id, "demo-pkg");
    assert_eq!(installed.record.resolved.as_deref(), Some(head.as_str()));
    let store = PathBuf::from(installed.record.install_path.clone().unwrap());
    assert!(store.starts_with(paths.store_root(PackageScope::User).unwrap()));
    assert!(store.join(".git").exists(), "clone keeps .git for updates");
    assert!(store.join("skills/changelog/SKILL.md").exists());
    assert_eq!(resource_ids(&installed).len(), 4);

    // Pin to a tag: same identity, record updates in place.
    git(&origin, &["tag", "v1"]);
    write(&origin.join("extra.txt"), "after v1\n");
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-m", "after v1"]);

    let pinned = install_package(
        &paths,
        PackageScope::User,
        &format!("git:{url}@v1"),
        InstallOptions::default(),
    )
    .unwrap();
    assert_eq!(pinned.record.identity, installed.record.identity);
    assert_eq!(pinned.record.resolved.as_deref(), Some(head.as_str()));
    assert!(pinned.record.source.pinned());
    assert!(
        !store.join("extra.txt").exists(),
        "pinned clone stays at v1"
    );

    let settings = load_settings(&paths.settings_path(PackageScope::User).unwrap()).unwrap();
    assert_eq!(
        settings.packages.len(),
        1,
        "pin reinstall must not duplicate"
    );
}

#[test]
fn git_update_reconciles_unpinned_and_pinned_clones() {
    let (paths, base) = test_paths("git-update");
    let (origin, url) = init_origin_repo(&base);
    let first = git(&origin, &["rev-parse", "HEAD"]);

    let installed = install_package(
        &paths,
        PackageScope::User,
        &format!("git:{url}"),
        InstallOptions::default(),
    )
    .unwrap();
    assert_eq!(installed.record.resolved.as_deref(), Some(first.as_str()));
    let store = PathBuf::from(installed.record.install_path.clone().unwrap());

    // Advance origin; bulk update reconciles the unpinned clone to the tip.
    write(&origin.join("extra.txt"), "second commit\n");
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-m", "second"]);
    let second = git(&origin, &["rev-parse", "HEAD"]);

    let outcomes = update_packages(&paths, None, None).unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        outcomes[0].status,
        UpdateStatus::Updated {
            resolved: Some(second.clone())
        }
    );
    assert!(store.join("extra.txt").exists());
    let settings = load_settings(&paths.settings_path(PackageScope::User).unwrap()).unwrap();
    assert_eq!(
        settings.packages[0].resolved.as_deref(),
        Some(second.as_str())
    );

    // Pin to v1 (the first commit), advance origin again, and bulk update:
    // pinned git clones still reconcile to their ref.
    git(&origin, &["tag", "v1", &first]);
    install_package(
        &paths,
        PackageScope::User,
        &format!("git:{url}@v1"),
        InstallOptions::default(),
    )
    .unwrap();
    write(&origin.join("extra2.txt"), "third commit\n");
    git(&origin, &["add", "."]);
    git(&origin, &["commit", "-m", "third"]);

    let outcomes = update_packages(&paths, None, None).unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        outcomes[0].status,
        UpdateStatus::Updated {
            resolved: Some(first.clone())
        }
    );
    assert!(
        !store.join("extra2.txt").exists(),
        "pinned clone stays at v1"
    );

    // Single-target update works by package id too.
    let outcomes = update_packages(&paths, None, Some("demo-pkg")).unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(
        outcomes[0].status,
        UpdateStatus::Updated {
            resolved: Some(first.clone())
        }
    );
}
