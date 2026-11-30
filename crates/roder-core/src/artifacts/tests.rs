use super::*;
use roder_api::artifacts::ContextArtifactKind;

#[test]
fn artifact_store_writes_thread_scoped_reads_greps_tails_and_deletes_by_thread() {
    let root =
        std::env::temp_dir().join(format!("roder-context-artifacts-{}", uuid::Uuid::new_v4()));
    let store = ContextArtifactStore::new_thread_scoped(&root);
    let artifact = store
        .create(CreateArtifactRequest {
            kind: ContextArtifactKind::ToolOutput,
            thread_id: &"thread-a".to_string(),
            turn_id: &"turn-a".to_string(),
            source_tool_id: Some("call-a"),
            label: Some("stdout"),
            bytes: b"alpha\nneedle\nomega\n",
        })
        .unwrap();

    assert!(
        artifact
            .store_path
            .starts_with(root.to_string_lossy().as_ref())
    );
    let store_path = Path::new(&artifact.store_path);
    assert!(store_path.starts_with(root.join("thread-a").join("artifacts").join("turn-a")));
    assert!(
        store_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("artifact-"))
    );
    assert_eq!(artifact.line_count, 3);
    assert_eq!(
        store.list_artifacts(&"thread-a".to_string()).unwrap().len(),
        1
    );

    let read = store
        .read_artifact(&"thread-a".to_string(), &artifact.id, 2, 1)
        .unwrap();
    assert!(read.text.contains("2: needle"));
    assert_eq!(read.next_start_line, Some(3));

    let grep = store
        .grep_artifact(&"thread-a".to_string(), &artifact.id, "needle", 0, 10)
        .unwrap();
    assert_eq!(grep.text, "2: needle");

    let tail = store
        .tail_artifact(&"thread-a".to_string(), &artifact.id, 2)
        .unwrap();
    assert!(tail.text.contains("2: needle"));
    assert!(tail.text.contains("3: omega"));

    let wrong_thread = store
        .read_artifact(&"thread-b".to_string(), &artifact.id, 1, 1)
        .unwrap_err()
        .to_string();
    assert!(wrong_thread.contains("does not belong to thread"));

    assert!(
        store
            .delete_artifact(&"thread-a".to_string(), &artifact.id)
            .unwrap()
    );
    assert!(
        store
            .list_artifacts(&"thread-a".to_string())
            .unwrap()
            .is_empty()
    );
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn artifact_store_appends_and_recounts_lossy_utf8() {
    let root =
        std::env::temp_dir().join(format!("roder-context-artifacts-{}", uuid::Uuid::new_v4()));
    let store = ContextArtifactStore::new(&root);
    let artifact = store
        .create(CreateArtifactRequest {
            kind: ContextArtifactKind::CommandStderr,
            thread_id: &"thread-a".to_string(),
            turn_id: &"turn-a".to_string(),
            source_tool_id: None,
            label: Some("stderr"),
            bytes: b"one\n",
        })
        .unwrap();

    let artifact = store
        .append(&"thread-a".to_string(), &artifact.id, b"\xfftwo\n")
        .unwrap();

    assert_eq!(artifact.line_count, 2);
    let read = store
        .read_artifact(&"thread-a".to_string(), &artifact.id, 1, 10)
        .unwrap();
    assert!(read.text.contains("two"));
    let _ = std::fs::remove_dir_all(root);
}
