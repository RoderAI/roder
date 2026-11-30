use std::sync::Arc;
#[cfg(not(windows))]
use std::sync::{Mutex, OnceLock};

use serde_json::json;

use super::{call, context_with_workspace, context_without_handles, run_tool, test_workspace};
use crate::{
    BuiltinCodingToolsContributor, ToolContributor, ToolPathScope, ToolRegistrar, ToolRegistry,
    artifacts,
};

#[tokio::test]
async fn artifacts_tools_read_grep_and_tail_current_thread_store() {
    let mut registry = ToolRegistry::default();
    artifacts::register(&mut ToolRegistrar::new(&mut registry)).unwrap();
    let store = Arc::new(FakeArtifactStore);
    let ctx = context_without_handles().with_context_artifacts(store);

    let read = registry
        .get("read_artifact")
        .unwrap()
        .execute(
            ctx.clone(),
            call(
                "read_artifact",
                json!({ "artifact_id": "artifact-1", "start_line": 2, "limit": 1 }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(read.text, "    2: needle");
    assert_eq!(read.data["nextStartLine"], 3);

    let grep = registry
        .get("grep_artifact")
        .unwrap()
        .execute(
            ctx.clone(),
            call(
                "grep_artifact",
                json!({ "artifact_id": "artifact-1", "query": "needle" }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(grep.text, "2: needle");

    let tail = registry
        .get("tail_artifact")
        .unwrap()
        .execute(
            ctx,
            call(
                "tail_artifact",
                json!({ "artifact_id": "artifact-1", "lines": 1 }),
            ),
        )
        .await
        .unwrap();
    assert_eq!(tail.text, "    3: omega");
}

#[tokio::test]
async fn builtin_coding_tools_allow_paths_outside_workspace_by_default() {
    let root = test_workspace("path-global-root");
    let outside = test_workspace("path-global-outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    let outside_file = outside.join("outside.txt");
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let write = run_tool(
        &registry,
        &root,
        "write_file",
        json!({ "path": outside_file.display().to_string(), "content": "yes" }),
    )
    .await;
    assert_eq!(
        write.text,
        format!("wrote {}", outside_file.display()).replace('\\', "/")
    );

    let list = run_tool(
        &registry,
        &root,
        "list_files",
        json!({ "path": outside.display().to_string() }),
    )
    .await;
    assert_eq!(list.text, "outside.txt");

    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(outside);
}

#[cfg(not(windows))]
#[tokio::test]
// reason: serializes process-wide HOME mutations across tests
#[allow(clippy::await_holding_lock)]
async fn builtin_coding_tools_list_files_expands_home_directory() {
    let _guard = env_lock().lock().unwrap();
    let previous_home = std::env::var_os("HOME");
    let previous_userprofile = std::env::var_os("USERPROFILE");
    let root = test_workspace("home-root");
    let home = test_workspace("home-dir");
    std::fs::write(home.join("home-file.txt"), "yes").unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    // SAFETY: this test holds a process-wide mutex while mutating HOME.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("USERPROFILE", &home);
    }
    let list = run_tool(&registry, &root, "list_files", json!({ "path": "~/" })).await;
    restore_home(previous_home);
    restore_userprofile(previous_userprofile);

    assert_eq!(list.text, "home-file.txt");

    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(home);
}

#[cfg(not(windows))]
#[tokio::test]
// reason: serializes process-wide HOME mutations across tests
#[allow(clippy::await_holding_lock)]
async fn builtin_coding_tools_read_file_expands_user_scheme() {
    let _guard = env_lock().lock().unwrap();
    let previous_home = std::env::var_os("HOME");
    let previous_userprofile = std::env::var_os("USERPROFILE");
    let root = test_workspace("user-scheme-root");
    let home = test_workspace("user-scheme-home");
    let skill = home.join(".codex").join("skills").join("roadmap");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "roadmap body").unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    // SAFETY: this test holds a process-wide mutex while mutating HOME.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("USERPROFILE", &home);
    }
    let read = run_tool(
        &registry,
        &root,
        "read_file",
        json!({ "path": "user://.codex/skills/roadmap/SKILL.md" }),
    )
    .await;
    restore_home(previous_home);
    restore_userprofile(previous_userprofile);

    assert!(
        read.text.contains("roadmap body"),
        "unexpected read_file output: {}",
        read.text
    );

    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(home);
}

#[tokio::test]
async fn builtin_coding_tools_can_restrict_paths_to_workspace() {
    let root = test_workspace("path-safety");
    std::fs::create_dir_all(&root).unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new_with_path_scope(root.clone(), ToolPathScope::Workspace)
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let err = registry
        .get("write_file")
        .unwrap()
        .execute(
            context_with_workspace(&root),
            call(
                "write_file",
                json!({ "path": "../outside.txt", "content": "nope" }),
            ),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("outside workspace"));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn workspace_tools_require_scoped_workspace_handle() {
    let root = test_workspace("missing-workspace-handle");
    std::fs::write(root.join("note.txt"), "secret\n").unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let err = registry
        .get("read_file")
        .unwrap()
        .execute(
            context_without_handles(),
            call("read_file", json!({ "path": "note.txt" })),
        )
        .await
        .unwrap_err()
        .to_string();

    assert!(err.contains("workspace handle is not available"));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn shell_tool_requires_scoped_process_runner() {
    let root = test_workspace("missing-process-handle");
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let err = registry
        .get("shell")
        .unwrap()
        .execute(
            context_without_handles(),
            call("shell", json!({ "command": "printf hi" })),
        )
        .await
        .unwrap_err()
        .to_string();

    assert!(err.contains("process runner is not available"));

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(not(windows))]
fn env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

#[cfg(not(windows))]
fn restore_home(previous_home: Option<std::ffi::OsString>) {
    // SAFETY: callers hold env_lock while restoring HOME.
    unsafe {
        if let Some(previous_home) = previous_home {
            std::env::set_var("HOME", previous_home);
        } else {
            std::env::remove_var("HOME");
        }
    }
}

#[cfg(not(windows))]
fn restore_userprofile(previous_userprofile: Option<std::ffi::OsString>) {
    // SAFETY: callers hold env_lock while restoring USERPROFILE.
    unsafe {
        if let Some(previous_userprofile) = previous_userprofile {
            std::env::set_var("USERPROFILE", previous_userprofile);
        } else {
            std::env::remove_var("USERPROFILE");
        }
    }
}

struct FakeArtifactStore;

impl roder_api::artifacts::ContextArtifactAccess for FakeArtifactStore {
    fn create_artifact(
        &self,
        request: roder_api::artifacts::CreateArtifactRequest<'_>,
    ) -> anyhow::Result<roder_api::artifacts::ContextArtifact> {
        Ok(roder_api::artifacts::ContextArtifact {
            id: "artifact-1".to_string(),
            kind: request.kind,
            thread_id: request.thread_id.to_string(),
            turn_id: request.turn_id.to_string(),
            byte_count: request.bytes.len() as u64,
            line_count: String::from_utf8_lossy(request.bytes).lines().count() as u64,
            source_tool_id: request.source_tool_id.map(ToString::to_string),
            label: request.label.map(ToString::to_string),
            store_path: "/private/artifact-1.txt".to_string(),
            retention_expires_at: None,
            created_at: time::OffsetDateTime::UNIX_EPOCH,
            roder_owned: true,
        })
    }

    fn append_artifact(
        &self,
        thread_id: &roder_api::events::ThreadId,
        _artifact_id: &roder_api::artifacts::ContextArtifactId,
        _bytes: &[u8],
    ) -> anyhow::Result<roder_api::artifacts::ContextArtifact> {
        Ok(artifact(thread_id))
    }

    fn list_artifacts(
        &self,
        thread_id: &roder_api::events::ThreadId,
    ) -> anyhow::Result<Vec<roder_api::artifacts::ContextArtifact>> {
        Ok(vec![artifact(thread_id)])
    }

    fn read_artifact(
        &self,
        thread_id: &roder_api::events::ThreadId,
        _artifact_id: &roder_api::artifacts::ContextArtifactId,
        start_line: usize,
        _limit: usize,
    ) -> anyhow::Result<roder_api::artifacts::ArtifactReadPage> {
        let lines = ["    1: alpha", "    2: needle", "    3: omega"];
        Ok(roder_api::artifacts::ArtifactReadPage {
            artifact: artifact(thread_id).descriptor(),
            text: lines[start_line - 1].to_string(),
            start_line,
            limit: 1,
            shown: 1,
            total_lines: 3,
            next_start_line: Some(start_line + 1).filter(|line| *line <= 3),
            truncated: start_line < 3,
        })
    }

    fn grep_artifact(
        &self,
        thread_id: &roder_api::events::ThreadId,
        _artifact_id: &roder_api::artifacts::ContextArtifactId,
        query: &str,
        _offset: usize,
        _limit: usize,
    ) -> anyhow::Result<roder_api::artifacts::ArtifactGrepPage> {
        Ok(roder_api::artifacts::ArtifactGrepPage {
            artifact: artifact(thread_id).descriptor(),
            query: query.to_string(),
            text: "2: needle".to_string(),
            offset: 0,
            limit: 200,
            shown: 1,
            total_matches: 1,
            next_offset: None,
            truncated: false,
        })
    }

    fn tail_artifact(
        &self,
        thread_id: &roder_api::events::ThreadId,
        _artifact_id: &roder_api::artifacts::ContextArtifactId,
        lines: usize,
    ) -> anyhow::Result<roder_api::artifacts::ArtifactTailPage> {
        Ok(roder_api::artifacts::ArtifactTailPage {
            artifact: artifact(thread_id).descriptor(),
            text: "    3: omega".to_string(),
            start_line: 3,
            lines,
            shown: 1,
            total_lines: 3,
            truncated: true,
        })
    }

    fn delete_artifact(
        &self,
        _thread_id: &roder_api::events::ThreadId,
        _artifact_id: &roder_api::artifacts::ContextArtifactId,
    ) -> anyhow::Result<bool> {
        Ok(true)
    }
}

fn artifact(thread_id: &str) -> roder_api::artifacts::ContextArtifact {
    roder_api::artifacts::ContextArtifact {
        id: "artifact-1".to_string(),
        kind: roder_api::artifacts::ContextArtifactKind::ToolOutput,
        thread_id: thread_id.to_string(),
        turn_id: "turn-a".to_string(),
        byte_count: 18,
        line_count: 3,
        source_tool_id: Some("call-a".to_string()),
        label: Some("stdout".to_string()),
        store_path: "/private/artifact-1.txt".to_string(),
        retention_expires_at: None,
        created_at: time::OffsetDateTime::UNIX_EPOCH,
        roder_owned: true,
    }
}
