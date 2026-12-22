use std::path::PathBuf;
use std::sync::Arc;

use roder_api::policy_mode::PolicyMode;
use roder_api::remote_runner::RemoteWorkspace;
use roder_api::tools::ToolExecutionContext;
use roder_search::SearchOptions;

use super::*;
use crate::remote_test_support::{RecordingRunnerSession, RecordingRunnerState};
use crate::workspace::Workspace;

fn remote_context(state: Arc<RecordingRunnerState>) -> ToolExecutionContext {
    ToolExecutionContext::new("thread-remote", "turn-remote", PolicyMode::Default)
        .with_remote_workspace(Arc::new(RemoteWorkspace {
            session: Arc::new(RecordingRunnerSession { state }),
            root: PathBuf::from("/sandbox/workspace"),
            read_roots: Vec::new(),
        }))
}

fn local_fallback(prefix: &str) -> (PathBuf, Workspace, WorkspaceBackendHandle) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("{prefix}-{nanos}"));
    std::fs::create_dir_all(&root).unwrap();
    let workspace = Workspace::new(root.clone()).unwrap();
    let backend: WorkspaceBackendHandle = Arc::new(LocalWorkspaceBackend::new(workspace.clone()));
    (root, workspace, backend)
}

#[tokio::test]
async fn remote_context_routes_file_operations_through_runner_session() {
    let state = Arc::new(RecordingRunnerState::default());
    let ctx = remote_context(state.clone());
    let (root, fallback_workspace, fallback_backend) = local_fallback("runner-backend-files");

    let backend =
        backend_from_context_or_fallback(&ctx, &fallback_workspace, &fallback_backend).unwrap();
    backend
        .write_text("notes/todo.txt", "remote contents".to_string())
        .await
        .unwrap();
    let (path, text) = backend.read_text("notes/todo.txt").await.unwrap();

    assert_eq!(path, "notes/todo.txt");
    assert_eq!(text, "remote contents");
    assert_eq!(
        state
            .files
            .lock()
            .unwrap()
            .get("notes/todo.txt")
            .map(|contents| contents.as_slice()),
        Some(b"remote contents".as_slice())
    );
    // Nothing may leak onto the local fallback workspace.
    assert!(!root.join("notes").exists());
    assert!(!std::path::Path::new("/sandbox/workspace").exists());

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn remote_edit_matches_local_ambiguity_semantics() {
    let state = Arc::new(RecordingRunnerState::default());
    state
        .files
        .lock()
        .unwrap()
        .insert("notes/dup.txt".to_string(), b"same\nsame\n".to_vec());
    let ctx = remote_context(state.clone());
    let (root, fallback_workspace, fallback_backend) = local_fallback("runner-backend-edit");

    let backend =
        backend_from_context_or_fallback(&ctx, &fallback_workspace, &fallback_backend).unwrap();

    // Ambiguous old_string is refused; the runner file stays untouched.
    let ambiguous = backend
        .edit_text("notes/dup.txt", "same", "changed")
        .await
        .unwrap();
    assert_eq!(ambiguous, None);
    assert_eq!(
        state
            .files
            .lock()
            .unwrap()
            .get("notes/dup.txt")
            .map(|contents| contents.as_slice()),
        Some(b"same\nsame\n".as_slice())
    );
    let multi_ambiguous = backend
        .multi_edit_text(
            "notes/dup.txt",
            vec![TextEdit {
                old_string: "same".to_string(),
                new_string: "changed".to_string(),
            }],
        )
        .await
        .unwrap();
    assert_eq!(multi_ambiguous, Err(0));

    let unique = backend
        .edit_text("notes/dup.txt", "same\nsame", "one\ntwo")
        .await
        .unwrap();
    assert_eq!(
        unique,
        Some(EditOutcome {
            path: "notes/dup.txt".to_string(),
            replacements: 1,
        })
    );
    assert_eq!(
        state
            .files
            .lock()
            .unwrap()
            .get("notes/dup.txt")
            .map(|contents| contents.as_slice()),
        Some(b"one\ntwo\n".as_slice())
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn remote_grep_runs_a_single_server_side_search() {
    let state = Arc::new(RecordingRunnerState::default());
    let ctx = remote_context(state.clone());
    let (root, fallback_workspace, fallback_backend) = local_fallback("runner-backend-grep");

    let backend =
        backend_from_context_or_fallback(&ctx, &fallback_workspace, &fallback_backend).unwrap();
    let (start, matches, metadata) = backend
        .grep_search(SearchOptions::new("needle"))
        .await
        .unwrap();

    assert_eq!(start, "");
    // The recording session returns one canned stdout line per command.
    assert_eq!(matches, vec!["remote ok".to_string()]);
    assert!(metadata.elapsed_ms < 10_000);
    let commands = state.commands.lock().unwrap();
    assert_eq!(commands.len(), 1, "grep must be a single runner round trip");
    let script = commands[0].args.last().unwrap();
    assert!(script.contains("find '.' -type f"), "{script}");
    assert!(
        script.contains("grep -nF -e 'needle' /dev/null"),
        "{script}"
    );

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn remote_context_applies_codex_patches_through_runner_session() {
    let state = Arc::new(RecordingRunnerState::default());
    state
        .files
        .lock()
        .unwrap()
        .insert("src/lib.rs".to_string(), b"old line\n".to_vec());
    let ctx = remote_context(state.clone());
    let (root, fallback_workspace, fallback_backend) = local_fallback("runner-backend-patch");

    let backend =
        backend_from_context_or_fallback(&ctx, &fallback_workspace, &fallback_backend).unwrap();
    let summary = backend
        .apply_patch(
            "*** Begin Patch\n*** Update File: src/lib.rs\n@@\n-old line\n+new line\n*** End Patch\n",
        )
        .await
        .unwrap();

    assert_eq!(
        summary.summary,
        "Success. Updated the following files:\nM src/lib.rs\n"
    );
    assert_eq!(
        state
            .files
            .lock()
            .unwrap()
            .get("src/lib.rs")
            .map(|contents| contents.as_slice()),
        Some(b"new line\n".as_slice())
    );
    assert!(!root.join("src").exists());

    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn file_tools_refuse_a_named_pipe_instead_of_waiting_on_it() {
    use std::os::unix::ffi::OsStrExt;
    let (root, _, backend) = local_fallback("backend-named-pipe");
    let pipe = std::ffi::CString::new(root.join("pipe").as_os_str().as_bytes()).unwrap();
    // SAFETY: `pipe` is a valid NUL-terminated path for the whole call.
    assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
    let edit = TextEdit {
        old_string: "a".into(),
        new_string: "b".into(),
    };
    let attempts = async {
        [
            backend.read_text("pipe").await.unwrap_err(),
            backend.read_bytes("pipe").await.unwrap_err(),
            backend.write_text("pipe", "x".into()).await.unwrap_err(),
            backend.edit_text("pipe", "a", "b").await.unwrap_err(),
            backend
                .multi_edit_text("pipe", vec![edit])
                .await
                .unwrap_err(),
            backend
                .apply_patch("*** Begin Patch\n*** Update File: pipe\n@@\n-a\n+b\n*** End Patch\n")
                .await
                .unwrap_err(),
            backend
                .apply_patch("*** Begin Patch\n*** Delete File: pipe\n*** End Patch\n")
                .await
                .unwrap_err(),
        ]
    };
    let errors = tokio::time::timeout(std::time::Duration::from_secs(10), attempts)
        .await
        .expect("no file tool may wait on a named pipe");
    for error in errors {
        assert!(format!("{error:#}").contains("named pipe"), "{error:#}");
    }
    assert!(root.join("pipe").exists());
    let _ = std::fs::remove_dir_all(root);
}
