mod persistence;
mod providers;
mod runtime;
mod storage_and_media;
mod tools_and_search;

use std::path::{Path, PathBuf};

pub(super) fn write_skill(dir: &Path, name: &str, description: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\nBody for {name}\n"),
    )
    .unwrap();
}

pub(super) fn temp_config_dir(name: &str) -> PathBuf {
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("roder-config-{name}-{suffix}"));
    std::fs::create_dir_all(&root).unwrap();
    root
}

pub(super) fn temp_config_path(name: &str) -> PathBuf {
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("roder-config-{name}-{suffix}.toml"))
}

#[test]
fn config_overlay_preserves_unset_fields_and_applies_overrides() {
    use crate::{AgentSwarmConfig, ConfigOverlay, LifecycleConfig};

    let mut base = LifecycleConfig {
        shutdown_drain_timeout_ms: Some(3_000),
        process_grace_timeout_ms: Some(200),
        process_kill_timeout_ms: None,
        cancel_tasks_on_session_end: Some(true),
        max_completed_process_diagnostics: None,
    };
    let overlay = LifecycleConfig {
        shutdown_drain_timeout_ms: None,
        process_grace_timeout_ms: Some(400),
        process_kill_timeout_ms: Some(800),
        cancel_tasks_on_session_end: None,
        max_completed_process_diagnostics: Some(128),
    };
    base.apply_overlay(&overlay);
    assert_eq!(base.shutdown_drain_timeout_ms, Some(3_000));
    assert_eq!(base.process_grace_timeout_ms, Some(400));
    assert_eq!(base.process_kill_timeout_ms, Some(800));
    assert_eq!(base.cancel_tasks_on_session_end, Some(true));
    assert_eq!(base.max_completed_process_diagnostics, Some(128));

    let mut swarm = AgentSwarmConfig {
        max_subagents: Some(4),
        ..Default::default()
    };
    swarm.apply_overlay(&AgentSwarmConfig {
        max_concurrency: Some(2),
        ..Default::default()
    });
    assert_eq!(swarm.max_subagents, Some(4));
    assert_eq!(swarm.max_concurrency, Some(2));
}
