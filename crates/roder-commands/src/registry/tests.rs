use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::spec::CommandSource;

use super::{CommandDirectory, CommandsRegistry, CommandsRegistryOptions};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

#[test]
fn builtin_registry_available_without_command_directories() {
    let registry = CommandsRegistry::load(None::<&PathBuf>, None::<&PathBuf>, []).unwrap();

    for name in [
        "init",
        "clear",
        "compact",
        "help",
        "goal",
        "retry",
        "model",
        "agents",
        "tasks",
        "ps",
        "memory",
        "snapshot",
        "review",
        "marketplace",
        "plugin",
        "packages",
        "remote",
        "voice",
        "roadmap",
        "deep-research",
    ] {
        let spec = registry
            .get(name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(spec.source, CommandSource::BuiltIn);
        assert!(!spec.body.is_empty());
    }
    assert_eq!(
        registry
            .get("ps")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("all|stop <id>|stop-all --confirm|<id>")
    );
    assert_eq!(
        registry
            .get("review")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("[--base <branch>] [--commit <sha>] [--uncommitted] [--publish <id>] [instructions]")
    );
    assert_eq!(
        registry
            .get("marketplace")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("list|install-default|add|remove|refresh|search|show [args]")
    );
    assert_eq!(
        registry
            .get("plugin")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("preview|install|install-all|list|disable|uninstall [args]")
    );
    assert_eq!(
        registry
            .get("packages")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("list|install|remove|update|enable|disable|approve|sync [args]")
    );
    assert_eq!(
        registry
            .get("voice")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("[hold|tap|off|status]")
    );
    assert_eq!(
        registry
            .get("roadmap")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("[plan]")
    );
    assert_eq!(
        registry
            .get("deep-research")
            .and_then(|spec| spec.argument_hint.as_deref()),
        Some("[text or JSON]")
    );
}

#[test]
fn builtin_override_requires_explicit_option_and_records_audit() {
    let dir = tempdir("builtin_override_requires_explicit_option_and_records_audit");
    write(&dir.join("help.md"), "---\nname: help\n---\n\nProject help");

    let err = CommandsRegistry::load(None::<&PathBuf>, Some(&dir), [])
        .unwrap_err()
        .to_string();
    assert!(err.contains("duplicate command `help`"), "{err}");
    assert!(err.contains("built-in command"), "{err}");

    let registry = CommandsRegistry::load_with_options(
        None::<&PathBuf>,
        Some(&dir),
        [],
        CommandsRegistryOptions {
            allow_builtin_override: true,
            ..CommandsRegistryOptions::default()
        },
    )
    .unwrap();
    let spec = registry.get("help").unwrap();
    assert_eq!(spec.source, CommandSource::Workspace);
    assert_eq!(spec.body, "Project help");
    assert_eq!(registry.override_audits().len(), 1);
    assert_eq!(registry.override_audits()[0].name, "help");
    assert_eq!(
        registry.override_audits()[0].overridden_source,
        CommandSource::BuiltIn
    );
}

#[test]
fn package_commands_load_flat_and_yield_to_user_and_workspace() {
    let dir = tempdir("package_commands_load_flat_and_yield_to_user_and_workspace");
    let package = dir.join("package");
    let user = dir.join("user");
    write(&package.join("greet.md"), "---\nname: greet\n---\n\nPkg");
    write(&package.join("only.md"), "---\nname: only\n---\n\nOnly");
    write(&user.join("greet.md"), "---\nname: greet\n---\n\nUser");

    let package_dir = CommandDirectory {
        root: package.clone(),
        source: CommandSource::Package {
            package_id: "demo-pkg".to_string(),
        },
    };

    // Package loads after user: user keeps the name.
    let registry = CommandsRegistry::from_directories([
        CommandDirectory {
            root: user.clone(),
            source: CommandSource::User,
        },
        package_dir.clone(),
    ])
    .unwrap();
    assert_eq!(registry.get("greet").unwrap().body, "User");
    assert_eq!(
        registry.get("only").unwrap().source,
        CommandSource::Package {
            package_id: "demo-pkg".to_string()
        }
    );
    assert_eq!(registry.override_audits().len(), 1);

    // Package loads before user: user replaces the package command.
    let registry = CommandsRegistry::from_directories([
        package_dir,
        CommandDirectory {
            root: user,
            source: CommandSource::User,
        },
    ])
    .unwrap();
    assert_eq!(registry.get("greet").unwrap().body, "User");
    assert_eq!(registry.override_audits().len(), 1);
}

#[test]
fn package_command_never_overrides_builtin_and_conflicts_with_other_package() {
    let dir = tempdir("package_command_never_overrides_builtin");
    let package = dir.join("package");
    write(&package.join("help.md"), "---\nname: help\n---\n\nPkg help");

    let registry = CommandsRegistry::from_directories([CommandDirectory {
        root: package,
        source: CommandSource::Package {
            package_id: "demo-pkg".to_string(),
        },
    }])
    .unwrap();
    // Built-in stays; the package command is shadowed with an audit.
    assert_eq!(registry.get("help").unwrap().source, CommandSource::BuiltIn);
    assert_eq!(registry.override_audits().len(), 1);

    let first = dir.join("first");
    let second = dir.join("second");
    write(&first.join("greet.md"), "---\nname: greet\n---\n\nOne");
    write(&second.join("greet.md"), "---\nname: greet\n---\n\nTwo");
    let err = CommandsRegistry::from_directories([
        CommandDirectory {
            root: first,
            source: CommandSource::Package {
                package_id: "pkg-one".to_string(),
            },
        },
        CommandDirectory {
            root: second,
            source: CommandSource::Package {
                package_id: "pkg-two".to_string(),
            },
        },
    ])
    .unwrap_err()
    .to_string();
    assert!(err.contains("duplicate command `greet`"), "{err}");
    assert!(err.contains("pkg-one") && err.contains("pkg-two"), "{err}");
}

fn tempdir(name: &str) -> PathBuf {
    let unique = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "roder-commands-{name}-{}-{nanos}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&path).unwrap();
    path
}

fn write(path: &PathBuf, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}
