use std::fs;
use std::path::PathBuf;

use roder_api::packages::{PackageResourceFilters, PackageResourceKind, PackageScope};
use roder_config::packages::{
    InstallOptions, PackagePaths, SyncStatus, approve_extensions, enabled_package_resources,
    install_package, list_packages, load_settings, package_command_dirs,
    package_process_extensions, package_skill_roots, package_theme_dirs, remove_package,
    set_filters, set_package_enabled, set_resource_enabled, sync_project_packages,
};

use crate::{fixture_root, init_origin_repo, tempdir, test_paths, write};

#[test]
fn reinstall_preserves_user_decisions_and_applies_new_args() {
    let (paths, _base) = test_paths("reinstall");
    let fixture = fixture_root();
    let spec = fixture.display().to_string();

    install_package(&paths, PackageScope::User, &spec, InstallOptions::default()).unwrap();
    approve_extensions(&paths, "demo-pkg", true).unwrap();
    set_resource_enabled(&paths, "demo-pkg:command/greet", false).unwrap();

    let reinstalled = install_package(
        &paths,
        PackageScope::User,
        &spec,
        InstallOptions {
            filters: PackageResourceFilters {
                themes: Some(vec![]),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();

    let record = &reinstalled.record;
    assert!(
        record.extensions_approved,
        "approval preserved across re-install"
    );
    assert_eq!(record.disabled_resources, vec!["demo-pkg:command/greet"]);
    assert_eq!(record.filters.themes, Some(vec![]), "new filters applied");
    let greet = reinstalled
        .resources
        .iter()
        .find(|resource| resource.id() == "demo-pkg:command/greet")
        .unwrap();
    assert!(!greet.enabled);
    assert!(
        !reinstalled
            .resources
            .iter()
            .any(|resource| resource.kind == PackageResourceKind::Theme),
        "filtered-out themes must not enumerate"
    );
    let settings = load_settings(&paths.settings_path(PackageScope::User).unwrap()).unwrap();
    assert_eq!(settings.packages.len(), 1);
}

#[test]
fn project_records_shadow_user_records_in_list_and_snapshot() {
    let (paths, _base) = test_paths("shadowing");
    let spec = fixture_root().display().to_string();

    install_package(&paths, PackageScope::User, &spec, InstallOptions::default()).unwrap();
    install_package(
        &paths,
        PackageScope::Project,
        &spec,
        InstallOptions::default(),
    )
    .unwrap();

    let listed = list_packages(&paths).unwrap();
    assert_eq!(listed.len(), 2);
    let project = listed
        .iter()
        .find(|entry| entry.record.scope == PackageScope::Project)
        .unwrap();
    let user = listed
        .iter()
        .find(|entry| entry.record.scope == PackageScope::User)
        .unwrap();
    assert!(!project.shadowed_by_project);
    assert!(user.shadowed_by_project, "project entry wins on identity");

    let (snapshots, diagnostics) = enabled_package_resources(&paths);
    assert_eq!(snapshots.len(), 1, "{diagnostics:?}");
    assert_eq!(snapshots[0].record.scope, PackageScope::Project);

    // Removing the project record unshadows the user record.
    remove_package(&paths, PackageScope::Project, "demo-pkg").unwrap();
    let (snapshots, _diagnostics) = enabled_package_resources(&paths);
    assert_eq!(snapshots.len(), 1);
    assert_eq!(snapshots[0].record.scope, PackageScope::User);
}

#[test]
fn filters_narrow_enumeration_and_force_include_exact_paths() {
    let (paths, _base) = test_paths("filters");
    let spec = fixture_root().display().to_string();

    let installed = install_package(
        &paths,
        PackageScope::User,
        &spec,
        InstallOptions {
            filters: PackageResourceFilters {
                skills: Some(vec![]),
                ..Default::default()
            },
            ..Default::default()
        },
    )
    .unwrap();
    assert!(
        !installed
            .resources
            .iter()
            .any(|resource| resource.kind == PackageResourceKind::Skill),
        "`skills = []` loads no skills"
    );
    assert!(
        installed
            .resources
            .iter()
            .any(|resource| resource.kind == PackageResourceKind::Command),
        "other kinds stay unfiltered"
    );

    // `+path` force-includes an exact path even when the list is otherwise
    // empty.
    set_filters(
        &paths,
        "demo-pkg",
        PackageResourceFilters {
            skills: Some(vec!["+skills/changelog".to_string()]),
            ..Default::default()
        },
    )
    .unwrap();
    let (snapshots, _diagnostics) = enabled_package_resources(&paths);
    assert!(
        snapshots[0]
            .resources
            .iter()
            .any(|resource| resource.id() == "demo-pkg:skill/changelog")
    );
}

#[test]
fn resource_and_package_toggles_apply_to_snapshot_views() {
    let (paths, _base) = test_paths("toggles");
    let spec = fixture_root().display().to_string();
    install_package(&paths, PackageScope::User, &spec, InstallOptions::default()).unwrap();

    assert_eq!(package_command_dirs(&paths).len(), 1);
    assert_eq!(package_theme_dirs(&paths).len(), 1);
    let skill_roots = package_skill_roots(&paths);
    assert_eq!(skill_roots.len(), 1);
    let (package_id, skill_dir, canonical_prefix) = &skill_roots[0];
    assert_eq!(package_id, "demo-pkg");
    assert_eq!(skill_dir, &fixture_root().join("skills"));
    assert_eq!(canonical_prefix, "package://demo-pkg/skills");

    let record = set_resource_enabled(&paths, "demo-pkg:command/greet", false).unwrap();
    assert_eq!(record.disabled_resources, vec!["demo-pkg:command/greet"]);
    assert!(
        package_command_dirs(&paths).is_empty(),
        "directory with no enabled commands drops out"
    );
    set_resource_enabled(&paths, "demo-pkg:command/greet", true).unwrap();
    assert_eq!(package_command_dirs(&paths).len(), 1);

    // Disabling the whole package empties every view.
    set_package_enabled(&paths, "demo-pkg", false).unwrap();
    let (snapshots, _diagnostics) = enabled_package_resources(&paths);
    assert!(snapshots.is_empty());
    assert!(package_skill_roots(&paths).is_empty());
    set_package_enabled(&paths, "demo-pkg", true).unwrap();
    assert_eq!(package_skill_roots(&paths).len(), 1);
}

#[test]
fn approval_gates_process_extension_configs() {
    let (paths, _base) = test_paths("approval");
    let spec = fixture_root().display().to_string();
    install_package(&paths, PackageScope::User, &spec, InstallOptions::default()).unwrap();

    assert!(
        package_process_extensions(&paths).is_empty(),
        "unapproved packages must not produce launchable configs"
    );

    approve_extensions(&paths, "demo-pkg", true).unwrap();
    let configs = package_process_extensions(&paths);
    assert_eq!(configs.len(), 1);
    let config = &configs[0];
    assert_eq!(config.id, "hello-tools");
    assert!(config.enabled);
    assert_eq!(config.command, "python3");
    assert_eq!(config.args, vec!["main.py"]);
    let manifest_dir = fixture_root().join("extensions/hello");
    assert_eq!(
        config.cwd.as_deref(),
        Some(manifest_dir.display().to_string().as_str())
    );
    assert_eq!(
        config.manifest,
        manifest_dir
            .join("roder-extension.toml")
            .display()
            .to_string()
    );
    assert_eq!(config.startup_timeout_ms, 10_000);

    // Disabling the extension resource removes it even while approved.
    set_resource_enabled(&paths, "demo-pkg:extension/hello-tools", false).unwrap();
    assert!(package_process_extensions(&paths).is_empty());

    approve_extensions(&paths, "demo-pkg", false).unwrap();
    set_resource_enabled(&paths, "demo-pkg:extension/hello-tools", true).unwrap();
    assert!(package_process_extensions(&paths).is_empty());
}

#[test]
fn remove_deletes_store_dirs_but_never_local_roots() {
    let (paths, base) = test_paths("remove");
    let (_origin, url) = init_origin_repo(&base);

    let installed = install_package(
        &paths,
        PackageScope::User,
        &format!("git:{url}"),
        InstallOptions::default(),
    )
    .unwrap();
    let store = PathBuf::from(installed.record.install_path.clone().unwrap());
    assert!(store.exists());
    let removed = remove_package(&paths, PackageScope::User, "demo-pkg").unwrap();
    assert_eq!(removed.package_id, "demo-pkg");
    assert!(!store.exists(), "store dir is deleted on remove");
    let settings = load_settings(&paths.settings_path(PackageScope::User).unwrap()).unwrap();
    assert!(settings.packages.is_empty());

    // Local-path packages: the record goes away, the directory stays.
    let local = base.join("local-pkg");
    write(
        &local.join("roder.toml"),
        "[package]\nid = \"local-pkg\"\n\n[resources]\ncommands = [\"commands\"]\n",
    );
    write(
        &local.join("commands/hi.md"),
        "---\ndescription: Hi\n---\nHi.\n",
    );
    install_package(
        &paths,
        PackageScope::User,
        &local.display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();
    remove_package(&paths, PackageScope::User, "local-pkg").unwrap();
    assert!(
        local.join("commands/hi.md").exists(),
        "local roots are never deleted"
    );

    let err = remove_package(&paths, PackageScope::User, "local-pkg")
        .unwrap_err()
        .to_string();
    assert!(err.contains("not installed"), "{err}");
}

#[test]
fn sync_materializes_missing_project_stores() {
    let (paths, base) = test_paths("sync");
    let (_origin, url) = init_origin_repo(&base);
    let installed = install_package(
        &paths,
        PackageScope::Project,
        &format!("git:{url}"),
        InstallOptions::default(),
    )
    .unwrap();
    let store = PathBuf::from(installed.record.install_path.clone().unwrap());

    // Simulate a fresh checkout: settings committed, store missing.
    fs::remove_dir_all(&store).unwrap();
    let (snapshots, diagnostics) = enabled_package_resources(&paths);
    assert!(snapshots.is_empty());
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.contains("missing")),
        "{diagnostics:?}"
    );

    let outcomes = sync_project_packages(&paths).unwrap();
    assert_eq!(outcomes.len(), 1);
    assert!(
        matches!(outcomes[0].status, SyncStatus::Materialized { .. }),
        "{:?}",
        outcomes[0].status
    );
    assert!(store.join("skills/changelog/SKILL.md").exists());

    let outcomes = sync_project_packages(&paths).unwrap();
    assert_eq!(outcomes[0].status, SyncStatus::AlreadyPresent);
}

#[test]
fn ephemeral_roots_appear_in_snapshot_without_settings_records() {
    let base = tempdir("ephemeral");
    let user_dir = base.join("user-roder");
    fs::create_dir_all(&user_dir).unwrap();
    let mut paths = PackagePaths {
        user_dir,
        workspace: None,
        ephemeral_roots: vec![fixture_root()],
        ephemeral_extensions_approved: false,
    };

    let (snapshots, diagnostics) = enabled_package_resources(&paths);
    assert_eq!(snapshots.len(), 1, "{diagnostics:?}");
    let snapshot = &snapshots[0];
    assert_eq!(snapshot.record.package_id, "demo-pkg");
    assert_eq!(snapshot.record.scope, PackageScope::Project);
    assert!(!snapshot.record.extensions_approved);
    assert_eq!(snapshot.resources.len(), 4);
    assert!(
        package_process_extensions(&paths).is_empty(),
        "ephemeral extensions stay gated until approved"
    );
    assert_eq!(package_skill_roots(&paths).len(), 1);

    // No settings file was written anywhere.
    assert!(!paths.settings_path(PackageScope::User).unwrap().exists());

    paths.ephemeral_extensions_approved = true;
    let configs = package_process_extensions(&paths);
    assert_eq!(configs.len(), 1);
    assert_eq!(configs[0].id, "hello-tools");
}

#[test]
fn build_skills_registry_includes_project_package_skill_roots() {
    let (paths, _base) = test_paths("skills-registry");
    let workspace = paths.workspace.clone().unwrap();
    install_package(
        &paths,
        PackageScope::Project,
        &fixture_root().display().to_string(),
        InstallOptions::default(),
    )
    .unwrap();

    let registry = roder_config::build_skills_registry(&workspace, None);
    let changelog = registry
        .skills()
        .iter()
        .find(|skill| skill.descriptor.name == "changelog")
        .expect("package skill must surface through the registry");
    assert_eq!(
        changelog.descriptor.canonical_path,
        "package://demo-pkg/skills/changelog/SKILL.md"
    );
    assert_eq!(
        changelog.descriptor.source,
        roder_api::skills::SkillSource::Plugin {
            plugin_id: "pkg-demo-pkg".to_string()
        }
    );
}
