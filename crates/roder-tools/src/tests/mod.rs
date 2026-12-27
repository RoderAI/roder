mod path_and_artifacts;
mod search_and_paging;

use std::path::{Path, PathBuf};
use std::sync::Arc;

#[cfg(unix)]
use crate::backend::RunnerWorkspaceBackend;
use roder_api::inference::ToolSearchConfig;
#[cfg(unix)]
use roder_api::remote_runner::{RemoteRunnerProvider, RunnerDestination, RunnerManifest};
use roder_api::tool_search_catalog::ToolSearchCatalog;
#[cfg(unix)]
use roder_ext_runner_unix_local::UnixLocalRunnerProvider;
use serde_json::json;

use crate::workspace::Workspace;
use crate::*;

#[test]
fn tool_search_catalog_over_builtin_tools_is_stable_and_provider_safe() {
    let workspace = std::env::temp_dir();
    let contributor = builtin_coding_tools_contributor(&workspace).expect("contributor");
    let mut registry = ToolRegistry::default();
    contributor.contribute(&mut registry).expect("register");
    let specs = registry.specs();
    assert!(!specs.is_empty());

    let config = ToolSearchConfig::default();
    let first = ToolSearchCatalog::build(&specs, &config);
    let second = ToolSearchCatalog::build(&specs, &config);
    assert_eq!(first, second, "catalog is stable across runs");

    // Every catalog item resolves back to a registered executor.
    for item in &first.items {
        assert!(
            registry.get(&item.name).is_some(),
            "{} must map to a canonical executor",
            item.name
        );
    }

    // Nothing credential-like or process-local leaves through payloads.
    let serialized = serde_json::to_string(&first).unwrap();
    for needle in ["sk-", "Bearer ", "api_key\":\"", "/Users/", "x-roder-"] {
        assert!(!serialized.contains(needle), "leaked {needle:?}");
    }
}

#[test]
fn echo_contributor_registers_echo_spec() {
    let mut registry = ToolRegistry::default();
    EchoToolContributor.contribute(&mut registry).unwrap();

    let specs = registry.specs();
    assert_eq!(specs.len(), 1);
    assert_eq!(specs[0].name, "echo");
    assert!(registry.get("echo").is_some());
}

#[tokio::test]
async fn echo_tool_returns_text_argument() {
    let tool = EchoTool;
    let result = tool
        .execute(
            context(),
            ToolCall {
                id: "call-a".to_string(),
                name: "echo".to_string(),
                arguments: json!({ "text": "hello harness" }),
                raw_arguments: "{}".to_string(),
                thread_id: "thread-a".to_string(),
                turn_id: "turn-a".to_string(),
            },
        )
        .await
        .unwrap();

    assert_eq!(result.text, "hello harness");
    assert_eq!(result.data, json!({ "text": "hello harness" }));
    assert!(!result.is_error);
}

#[tokio::test]
async fn builtin_coding_tools_read_search_and_edit_workspace_files() {
    let root = test_workspace("coding-tools");
    std::fs::create_dir_all(root.join("src")).unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let write = run_tool(
        &registry,
        &root,
        "write_file",
        json!({ "path": "src/main.rs", "content": "alpha\nneedle\nomega\n" }),
    )
    .await;
    assert_eq!(write.text, "wrote src/main.rs");

    let grep = run_tool(&registry, &root, "grep", json!({ "query": "needle" })).await;
    assert!(grep.text.contains("src/main.rs:2:needle"));

    let glob = run_tool(&registry, &root, "glob", json!({ "pattern": "src/*.rs" })).await;
    assert_eq!(glob.text, "src/main.rs");

    let edit = run_tool(
        &registry,
        &root,
        "edit",
        json!({ "path": "src/main.rs", "old_string": "needle", "new_string": "NEEDLE" }),
    )
    .await;
    assert_eq!(edit.text, "edited src/main.rs");

    let multi_edit = run_tool(
        &registry,
        &root,
        "multi_edit",
        json!({
            "path": "src/main.rs",
            "edits": [
                { "old_string": "alpha", "new_string": "ALPHA" },
                { "old_string": "omega", "new_string": "OMEGA" }
            ]
        }),
    )
    .await;
    assert_eq!(multi_edit.text, "edited src/main.rs (2 replacements)");

    run_tool(
        &registry,
        &root,
        "write_file",
        json!({ "path": "delete.txt", "content": "one\ntwo\nthree\n" }),
    )
    .await;
    let delete = json!({ "path": "delete.txt", "old_string": "one\n", "new_string": "" });
    assert!(!run_tool(&registry, &root, "edit", delete).await.is_error);
    let delete = json!({
        "path": "delete.txt",
        "edits": [{ "old_string": "two\n", "new_string": "" }]
    });
    assert!(
        !run_tool(&registry, &root, "multi_edit", delete)
            .await
            .is_error
    );
    assert_eq!(
        std::fs::read_to_string(root.join("delete.txt")).unwrap(),
        "three\n"
    );

    let patch = run_tool(
        &registry,
        &root,
        "apply_patch",
        json!({
            "patch": "*** Begin Patch\n*** Update File: src/main.rs\n@@\n-ALPHA\n+patched\n*** End Patch\n"
        }),
    )
    .await;
    assert_eq!(
        patch.text,
        "Success. Updated the following files:\nM src/main.rs\n"
    );

    let read = run_tool(
        &registry,
        &root,
        "read_file",
        json!({ "path": "src/main.rs", "start_line": 2, "limit": 1 }),
    )
    .await;
    assert!(read.text.contains("2: NEEDLE"));
    assert_eq!(read.data["next_start_line"], 3);

    let relative_read = run_tool(
        &registry,
        &root,
        "read_file",
        json!({ "path": "./src/../src/main.rs", "start_line": 1, "limit": 1 }),
    )
    .await;
    assert!(relative_read.text.contains("1: patched"));

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn builtin_apply_patch_respects_path_scope() {
    let root = test_workspace("apply-patch-root");
    let outside = test_workspace("apply-patch-outside");
    let target = outside.join("patched.txt");

    let patch = format!(
        "*** Begin Patch\n*** Add File: {}\n+yes\n*** End Patch\n",
        target.display()
    );

    let mut global_registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut global_registry)
        .unwrap();
    let result = run_tool(
        &global_registry,
        &root,
        "apply_patch",
        json!({ "patch": patch }),
    )
    .await;
    assert!(
        result
            .text
            .contains("Success. Updated the following files:")
    );
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "yes\n");

    let mut workspace_registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new_with_path_scope(root.clone(), ToolPathScope::Workspace)
        .unwrap()
        .contribute(&mut workspace_registry)
        .unwrap();
    let err = registry_apply_patch_error(&workspace_registry, &root, &target).await;
    assert!(err.contains("outside workspace"));

    let _ = std::fs::remove_dir_all(root);
    let _ = std::fs::remove_dir_all(outside);
}

#[test]
fn schema_snapshots_cover_model_facing_builtin_coding_tools() {
    let root = test_workspace("schema-snapshots");
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();
    let schemas = registry
        .specs()
        .into_iter()
        .filter(|spec| {
            matches!(
                spec.name.as_str(),
                "read_file"
                    | "grep"
                    | "glob"
                    | "edit"
                    | "multi_edit"
                    | "apply_patch"
                    | "shell"
                    | "exec_command"
            )
        })
        .map(|spec| (spec.name, serde_json::to_string(&spec.parameters).unwrap()))
        .collect::<std::collections::BTreeMap<_, _>>();

    assert!(
        schemas["read_file"].starts_with(r#"{"type":"object","required":["path"],"properties":"#)
    );
    assert!(schemas["grep"].starts_with(r#"{"type":"object","required":["query"],"properties":"#));
    assert!(
        schemas["glob"].starts_with(r#"{"type":"object","required":["pattern"],"properties":"#)
    );
    assert!(schemas["edit"].starts_with(
        r#"{"type":"object","required":["path","old_string","new_string"],"properties":"#
    ));
    assert!(
        schemas["apply_patch"]
            .starts_with(r#"{"type":"object","required":["patch"],"properties":"#)
    );
    assert!(
        schemas["shell"].starts_with(r#"{"type":"object","required":["command"],"properties":"#)
    );
    assert!(
        schemas["exec_command"].starts_with(r#"{"type":"object","required":["cmd"],"properties":"#)
    );
    assert_eq!(
        schemas["multi_edit"],
        r#"{"type":"object","required":["path","edits"],"properties":{"edits":{"type":"array","items":{"type":"object","required":["old_string","new_string"],"properties":{"new_string":{"type":"string"},"old_string":{"type":"string"}},"additionalProperties":false}},"path":{"type":"string"}},"additionalProperties":false}"#
    );
    assert!(
        schemas
            .values()
            .all(|schema| schema.contains(r#""additionalProperties":false"#))
    );
    let _ = std::fs::remove_dir_all(root);
}

#[cfg(unix)]
#[tokio::test]
async fn builtin_coding_tools_match_direct_local_and_unix_local_runner_backends() {
    let direct_root = test_workspace("coding-tools-direct");
    let runner_root = test_workspace("coding-tools-runner");
    let direct_outputs =
        run_coding_tool_sequence(BuiltinCodingToolsContributor::new(direct_root.clone()).unwrap())
            .await;

    let guard = Workspace::new(runner_root.clone()).unwrap();
    let provider = UnixLocalRunnerProvider::default();
    let session = provider
        .create_session(RunnerDestination {
            id: "unix-local".to_string(),
            provider_id: "unix-local".to_string(),
            config: serde_json::json!({ "root": runner_root.display().to_string() }),
            default_manifest: RunnerManifest::default(),
        })
        .await
        .unwrap();
    let runner_backend = Arc::new(RunnerWorkspaceBackend::new(guard, session));
    let runner_outputs = run_coding_tool_sequence(
        BuiltinCodingToolsContributor::new_with_backend(runner_root.clone(), runner_backend)
            .unwrap(),
    )
    .await;

    assert_eq!(runner_outputs, direct_outputs);

    let _ = std::fs::remove_dir_all(direct_root);
    let _ = std::fs::remove_dir_all(runner_root);
}

pub(super) async fn run_tool(
    registry: &ToolRegistry,
    workspace: &Path,
    name: &str,
    arguments: serde_json::Value,
) -> ToolResult {
    registry
        .get(name)
        .unwrap_or_else(|| panic!("missing tool {name}"))
        .execute(context_with_workspace(workspace), call(name, arguments))
        .await
        .unwrap()
}

async fn registry_apply_patch_error(
    registry: &ToolRegistry,
    workspace: &Path,
    target: &Path,
) -> String {
    let result = registry
        .get("apply_patch")
        .unwrap()
        .execute(
            context_with_workspace(workspace),
            call(
                "apply_patch",
                json!({
                    "patch": format!(
                        "*** Begin Patch\n*** Add File: {}\n+no\n*** End Patch\n",
                        target.display()
                    )
                }),
            ),
        )
        .await
        .unwrap();
    assert!(result.is_error);
    result.text
}

fn context() -> ToolExecutionContext {
    context_with_workspace(Path::new("."))
}

pub(super) fn context_with_workspace(workspace: &Path) -> ToolExecutionContext {
    context_without_handles()
        .with_workspace_handle(Arc::new(LocalWorkspaceHandle::new(workspace)))
        .with_process_runner(Arc::new(LocalProcessRunnerHandle))
}

pub(super) fn context_without_handles() -> ToolExecutionContext {
    ToolExecutionContext::new(
        "thread-a",
        "turn-a",
        roder_api::policy_mode::PolicyMode::Default,
    )
}

pub(super) fn call(name: &str, arguments: serde_json::Value) -> ToolCall {
    ToolCall {
        id: format!("call-{name}"),
        name: name.to_string(),
        raw_arguments: arguments.to_string(),
        arguments,
        thread_id: "thread-a".to_string(),
        turn_id: "turn-a".to_string(),
    }
}

pub(super) fn test_workspace(name: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!("roder-tools-{name}-{stamp}"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

#[cfg(unix)]
async fn run_coding_tool_sequence(contributor: BuiltinCodingToolsContributor) -> Vec<String> {
    let workspace = contributor.workspace.root().to_path_buf();
    let mut registry = ToolRegistry::default();
    contributor.contribute(&mut registry).unwrap();
    let calls = [
        (
            "write_file",
            json!({ "path": "src/main.rs", "content": "alpha\nneedle\nomega\n" }),
        ),
        ("list_files", json!({ "path": "src" })),
        ("grep", json!({ "query": "needle" })),
        ("glob", json!({ "pattern": "src/*.rs" })),
        (
            "edit",
            json!({ "path": "src/main.rs", "old_string": "needle", "new_string": "NEEDLE" }),
        ),
        (
            "multi_edit",
            json!({
                "path": "src/main.rs",
                "edits": [
                    { "old_string": "alpha", "new_string": "ALPHA" },
                    { "old_string": "omega", "new_string": "OMEGA" }
                ]
            }),
        ),
        (
            "apply_patch",
            json!({
                "patch": "*** Begin Patch\n*** Update File: src/main.rs\n@@\n-ALPHA\n+patched\n*** End Patch\n"
            }),
        ),
        (
            "read_file",
            json!({ "path": "src/main.rs", "start_line": 1, "limit": 3 }),
        ),
    ];
    let mut outputs = Vec::new();
    for (name, args) in calls {
        let result = run_tool(&registry, &workspace, name, args).await;
        assert!(!result.is_error, "{name}: {}", result.text);
        outputs.push(format!("{}\n{}", result.text, redact_volatile(result.data)));
    }
    outputs
}

/// Strip search-index metadata that legitimately varies between backends
/// (the local backend can build an on-disk index; the runner backend falls
/// back to scanning) or between runs (timings), so the comparison checks the
/// tool results themselves rather than these implementation details.
#[cfg(unix)]
fn redact_volatile(mut data: serde_json::Value) -> serde_json::Value {
    if let Some(obj) = data.as_object_mut() {
        for key in ["engine", "elapsed_ms", "index_build_time_ms", "index_bytes"] {
            if obj.contains_key(key) {
                obj.insert(key.to_string(), serde_json::Value::Null);
            }
        }
    }
    data
}
