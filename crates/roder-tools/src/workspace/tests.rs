use std::path::PathBuf;

use super::*;

#[test]
fn workdir_resolution_accepts_common_workspace_root_spellings() {
    let root = temp_workspace("roder-workdir-root");
    std::fs::create_dir_all(&root).unwrap();
    let workspace = Workspace::new(root.clone()).unwrap();
    let canonical = root.canonicalize().unwrap();

    for value in [
        "", " ", ".", "./", " . ", " . /", "'.'", "\"./\"", "` . / `",
    ] {
        assert_eq!(
            workspace.resolve_existing_workdir(value).unwrap(),
            canonical
        );
    }

    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn remote_workspace_resolves_paths_lexically_without_local_disk() {
    let workspace = Workspace::remote(
        PathBuf::from("/sandbox/workspace"),
        ToolPathScope::Workspace,
    )
    .unwrap();

    // None of these paths exist locally; resolution must not touch local disk.
    assert_eq!(
        workspace.resolve_existing("src/main.rs").unwrap(),
        PathBuf::from("/sandbox/workspace/src/main.rs")
    );
    assert_eq!(
        workspace.resolve_for_write("src/../notes.txt").unwrap(),
        PathBuf::from("/sandbox/workspace/notes.txt")
    );
    assert_eq!(
        workspace.resolve_existing_workdir("./").unwrap(),
        PathBuf::from("/sandbox/workspace")
    );

    let escape = workspace.resolve_for_write("../outside.txt").unwrap_err();
    assert!(escape.to_string().contains("outside workspace"));
    let home = workspace.resolve_existing("~/secrets").unwrap_err();
    assert!(home.to_string().contains("not supported"));
    let user_scheme = workspace
        .resolve_existing("user://.codex/skills/demo/SKILL.md")
        .unwrap_err();
    assert!(user_scheme.to_string().contains("not supported"));
}

#[test]
fn remote_workspace_requires_an_absolute_root() {
    let error =
        Workspace::remote(PathBuf::from("workspace"), ToolPathScope::Workspace).unwrap_err();
    assert!(error.to_string().contains("absolute"));
}

#[test]
fn remote_read_roots_widen_reads_but_not_writes_or_workdir() {
    let workspace = Workspace::remote_with_read_roots(
        PathBuf::from("/var/workspace/session"),
        ToolPathScope::Workspace,
        vec![PathBuf::from("/var/workspace/skills")],
    )
    .unwrap();

    // A read under a declared read root resolves.
    assert_eq!(
        workspace
            .resolve_existing("/var/workspace/skills/global/x/SKILL.md")
            .unwrap(),
        PathBuf::from("/var/workspace/skills/global/x/SKILL.md")
    );
    // Reads under the primary root still resolve.
    assert_eq!(
        workspace.resolve_existing("notes.md").unwrap(),
        PathBuf::from("/var/workspace/session/notes.md")
    );

    // A read outside every declared root is rejected.
    let undeclared = workspace
        .resolve_existing("/var/workspace/documents/a.md")
        .unwrap_err();
    assert!(undeclared.to_string().contains("outside workspace"));

    // Writes stay confined to the primary root even under a read root.
    let write_escape = workspace
        .resolve_for_write("/var/workspace/skills/global/x/out.md")
        .unwrap_err();
    assert!(write_escape.to_string().contains("outside workspace"));

    // The working directory stays confined to the primary root.
    let workdir_escape = workspace
        .resolve_existing_workdir("/var/workspace/skills/global")
        .unwrap_err();
    assert!(workdir_escape.to_string().contains("outside workspace"));
}

#[test]
fn remote_read_roots_must_be_absolute() {
    let error = Workspace::remote_with_read_roots(
        PathBuf::from("/var/workspace/session"),
        ToolPathScope::Workspace,
        vec![PathBuf::from("skills")],
    )
    .unwrap_err();
    assert!(error.to_string().contains("absolute"));
}

#[test]
fn workdir_resolution_still_accepts_normal_relative_directories() {
    let root = temp_workspace("roder-workdir-subdir");
    let subdir = root.join("crates").join("roder-tools");
    std::fs::create_dir_all(&subdir).unwrap();
    let workspace = Workspace::new(root.clone()).unwrap();

    assert_eq!(
        workspace
            .resolve_existing_workdir("'crates/roder-tools'")
            .unwrap(),
        subdir.canonicalize().unwrap()
    );

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(not(windows))]
#[test]
fn path_schemes_expand_user_and_workspace_prefixes() {
    let root = temp_workspace("roder-path-schemes");
    let skill_dir = root.join(".agents").join("skills").join("review");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "body").unwrap();

    let home = temp_workspace("roder-path-schemes-home");
    let user_skill = home.join(".codex").join("skills").join("roadmap");
    std::fs::create_dir_all(&user_skill).unwrap();
    std::fs::write(user_skill.join("SKILL.md"), "user").unwrap();

    let previous_home = std::env::var_os("HOME");
    // SAFETY: unit test mutates HOME only for this process-local assertion.
    unsafe {
        std::env::set_var("HOME", &home);
    }

    let workspace = Workspace::new(root.clone()).unwrap();
    let resolved_user = workspace
        .resolve_existing("user://.codex/skills/roadmap/SKILL.md")
        .unwrap();
    let resolved_workspace = workspace
        .resolve_existing("workspace://.agents/skills/review/SKILL.md")
        .unwrap();

    match previous_home {
        Some(value) => unsafe {
            std::env::set_var("HOME", value);
        },
        None => unsafe {
            std::env::remove_var("HOME");
        },
    }

    assert_eq!(
        resolved_user,
        user_skill.join("SKILL.md").canonicalize().unwrap()
    );
    assert_eq!(
        resolved_workspace,
        skill_dir.join("SKILL.md").canonicalize().unwrap()
    );
    assert_eq!(
        workspace
            .resolve_for_write("workspace://notes.txt")
            .unwrap(),
        root.canonicalize().unwrap().join("notes.txt")
    );

    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn expand_home_maps_user_scheme_to_home_directory() {
    let home = home_dir().unwrap();
    assert_eq!(expand_home("user://").unwrap(), home);
    assert_eq!(
        expand_home("user://.codex/skills/demo/SKILL.md").unwrap(),
        home.join(".codex/skills/demo/SKILL.md")
    );
    assert_eq!(expand_home("~/.roder").unwrap(), home.join(".roder"));
}

fn temp_workspace(prefix: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("{prefix}-{nanos}"))
}
