use serde_json::json;

use super::{run_tool, test_workspace};
use crate::{BuiltinCodingToolsContributor, ToolContributor, ToolRegistry};

#[tokio::test]
async fn builtin_coding_tools_paginate_line_outputs() {
    let root = test_workspace("paging");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/a.rs"), "needle a\n").unwrap();
    std::fs::write(root.join("src/b.rs"), "needle b\n").unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let files = run_tool(
        &registry,
        &root,
        "list_files",
        json!({ "path": "src", "limit": 1 }),
    )
    .await;
    assert_eq!(files.text.lines().next(), Some("a.rs"));
    assert_eq!(files.data["next_offset"], 1);

    let grep = run_tool(
        &registry,
        &root,
        "grep",
        json!({ "query": "needle", "path": "src", "limit": 1 }),
    )
    .await;
    assert!(grep.text.contains("src/a.rs:1:needle a"));
    assert_eq!(grep.data["next_offset"], 1);

    let glob = run_tool(
        &registry,
        &root,
        "glob",
        json!({ "pattern": "src/*.rs", "offset": 1, "limit": 1 }),
    )
    .await;
    assert_eq!(glob.text.lines().next(), Some("src/b.rs"));
    assert_eq!(glob.data["offset"], 1);

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn builtin_grep_supports_regex_modes_and_metadata() {
    let root = test_workspace("grep-search-index");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/a.rs"), "ErrorKind\nterror\nerror\n").unwrap();
    std::fs::write(root.join("src/b.rs"), "nothing\n").unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let grep = run_tool(
        &registry,
        &root,
        "grep",
        json!({
            "query": "error",
            "path": "src",
            "regex": true,
            "case_sensitive": false,
            "word_boundary": true,
            "mode": "auto"
        }),
    )
    .await;

    assert!(grep.text.contains("src/a.rs:3:error"));
    assert!(!grep.text.contains("terror"));
    assert_eq!(grep.data["engine"], "indexed");
    assert_eq!(grep.data["candidate_files"], 1);
    assert_eq!(grep.data["verified_files"], 1);
    assert_eq!(grep.data["stale"], false);
    assert_eq!(grep.data["index_version"], "roder-search-v2");
    assert_eq!(grep.data["retrieval_mode"], "exact_text");

    let scan = run_tool(
        &registry,
        &root,
        "grep",
        json!({ "query": "nothing", "path": "src", "mode": "scan" }),
    )
    .await;
    assert!(scan.text.contains("src/b.rs:1:nothing"));
    assert_eq!(scan.data["engine"], "scan");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn search_tools_advertise_retrieval_metadata() {
    let root = test_workspace("retrieval-metadata");
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let grep = registry.get("grep").unwrap().spec();
    assert_eq!(grep.parameters["x-roder"]["retrievalMode"], "exact_text");
    let glob = registry.get("glob").unwrap().spec();
    assert_eq!(glob.parameters["x-roder"]["retrievalMode"], "file_name");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn builtin_grep_refreshes_index_after_workspace_writes() {
    let root = test_workspace("grep-search-refresh");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/a.rs"), "needle a\n").unwrap();
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();

    let first = run_tool(
        &registry,
        &root,
        "grep",
        json!({ "query": "needle", "mode": "indexed" }),
    )
    .await;
    assert_eq!(first.data["engine"], "indexed");
    assert!(first.text.contains("src/a.rs:1:needle a"));

    let write = run_tool(
        &registry,
        &root,
        "write_file",
        json!({ "path": "src/b.rs", "content": "needle b\n" }),
    )
    .await;
    assert_eq!(write.text, "wrote src/b.rs");

    let second = run_tool(
        &registry,
        &root,
        "grep",
        json!({ "query": "needle", "mode": "indexed" }),
    )
    .await;
    assert!(second.text.contains("src/a.rs:1:needle a"));
    assert!(second.text.contains("src/b.rs:1:needle b"));

    let _ = std::fs::remove_dir_all(root);
}
