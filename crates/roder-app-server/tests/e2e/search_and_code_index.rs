use super::*;

#[tokio::test]
async fn search_index_methods_manage_status_warmup_rebuild_and_clear() {
    let _guard = SEARCH_INDEX_TEST_LOCK.lock().await;
    roder_search::set_search_index_enabled(true);

    let root = std::env::temp_dir().join(format!(
        "roder-search-index-app-server-{}",
        uuid::Uuid::new_v4()
    ));
    let workspace = root.join("workspace");
    let home = root.join("home");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::write(
        workspace.join("main.rs"),
        "fn main() { println!(\"needle\"); }\n",
    )
    .unwrap();
    unsafe {
        std::env::set_var("RODER_SEARCH_INDEX_HOME", &home);
    }

    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();
    let workspace_param = workspace.display().to_string();

    let status: SearchIndexStatusResult = rpc_expect_ok(
        &client,
        "search_index/status",
        SearchIndexStatusParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert_eq!(status.status.state, SearchIndexStatusState::Missing);
    assert!(status.status.enabled);

    let warmup: SearchIndexWarmupResult = rpc_expect_ok(
        &client,
        "search_index/warmup",
        SearchIndexWarmupParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert_eq!(warmup.status.state, SearchIndexStatusState::Ready);
    assert_eq!(warmup.status.document_count, Some(1));

    let building =
        wait_for_notification(&mut notifications, "search_index/statusChanged", None).await;
    assert_eq!(building.params["status"]["state"], "building");
    let ready = wait_for_notification(&mut notifications, "search_index/statusChanged", None).await;
    assert_eq!(ready.params["status"]["state"], "ready");
    assert_eq!(ready.params["status"]["documentCount"], 1);

    std::fs::write(
        workspace.join("main.rs"),
        "fn main() { println!(\"changed\"); }\n",
    )
    .unwrap();
    let stale: SearchIndexStatusResult = rpc_expect_ok(
        &client,
        "search_index/status",
        SearchIndexStatusParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert_eq!(stale.status.state, SearchIndexStatusState::Stale);
    assert!(stale.status.stale);

    let rebuild: SearchIndexRebuildResult = rpc_expect_ok(
        &client,
        "search_index/rebuild",
        SearchIndexRebuildParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert_eq!(rebuild.status.state, SearchIndexStatusState::Ready);

    let clear: SearchIndexClearResult = rpc_expect_ok(
        &client,
        "search_index/clear",
        SearchIndexClearParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert_eq!(clear.status.state, SearchIndexStatusState::Cleared);
    let cleared =
        wait_for_notification(&mut notifications, "search_index/statusChanged", None).await;
    assert_eq!(cleared.params["status"]["state"], "building");
    let cleared =
        wait_for_notification(&mut notifications, "search_index/statusChanged", None).await;
    assert_eq!(cleared.params["status"]["state"], "ready");
    let cleared =
        wait_for_notification(&mut notifications, "search_index/statusChanged", None).await;
    assert_eq!(cleared.params["status"]["state"], "cleared");

    let missing: SearchIndexStatusResult = rpc_expect_ok(
        &client,
        "search_index/status",
        SearchIndexStatusParams {
            workspace: Some(workspace_param),
        },
    )
    .await;
    assert_eq!(missing.status.state, SearchIndexStatusState::Missing);

    roder_search::set_search_index_enabled(false);
    let disabled: SearchIndexStatusResult = rpc_expect_ok(
        &client,
        "search_index/status",
        SearchIndexStatusParams { workspace: None },
    )
    .await;
    assert_eq!(disabled.status.state, SearchIndexStatusState::Disabled);
    roder_search::set_search_index_enabled(true);
    unsafe {
        std::env::remove_var("RODER_SEARCH_INDEX_HOME");
    }
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn code_index_methods_rebuild_search_read_chunks_and_list_proofs() {
    let root = std::env::temp_dir().join(format!(
        "roder-code-index-app-server-{}",
        uuid::Uuid::new_v4()
    ));
    let workspace = root.join("workspace");
    let home = root.join("home");
    std::fs::create_dir_all(workspace.join("src")).unwrap();
    std::fs::write(
        workspace.join("src/auth.rs"),
        "pub fn oauth_refresh_token() {\n    let token = \"refresh\";\n}\n",
    )
    .unwrap();
    unsafe {
        std::env::set_var("RODER_CODE_INDEX_HOME", &home);
    }

    let runtime = Arc::new(Runtime::fake().unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();
    let workspace_param = workspace.display().to_string();

    let status: CodeIndexStatusResult = rpc_expect_ok(
        &client,
        "index/status",
        CodeIndexStatusParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert_eq!(status.status.status, CodeIndexStatus::Missing);

    let rebuild: CodeIndexRebuildResult = rpc_expect_ok(
        &client,
        "index/rebuild",
        CodeIndexRebuildParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert_eq!(rebuild.status.status, CodeIndexStatus::Ready);
    assert_eq!(rebuild.status.stats.file_count, 1);
    let ready = wait_for_notification(&mut notifications, "index/statusChanged", None).await;
    assert_eq!(ready.params["status"]["status"], "ready");

    let search: CodeIndexSearchResultEnvelope = rpc_expect_ok(
        &client,
        "index/search",
        CodeIndexSearchParams {
            workspace: Some(workspace_param.clone()),
            query: "oauth refresh token".to_string(),
            limit: Some(5),
        },
    )
    .await;
    assert_eq!(search.status.status, CodeIndexStatus::Ready);
    assert_eq!(search.response.generation.status, CodeIndexStatus::Ready);
    assert!(!search.response.results.is_empty());
    assert!(search.response.results[0].proof_verified);
    let chunk_hash = search.response.results[0].chunk.chunk_hash.clone();

    let denied: JsonRpcError = rpc_expect_err(
        &client,
        "index/readChunk",
        CodeIndexReadChunkParams {
            workspace: Some(workspace_param.clone()),
            chunk_hash: chunk_hash.clone(),
            offset: None,
            limit: None,
            include_source: false,
        },
    )
    .await;
    assert!(denied.message.contains("includeSource=true"));

    let read: CodeIndexReadChunkResult = rpc_expect_ok(
        &client,
        "index/readChunk",
        CodeIndexReadChunkParams {
            workspace: Some(workspace_param.clone()),
            chunk_hash,
            offset: Some(0),
            limit: Some(32),
            include_source: true,
        },
    )
    .await;
    assert!(read.page.total_bytes >= read.page.text.len());
    assert!(read.page.text.contains("oauth") || read.page.text.contains("token"));

    let proofs: CodeIndexProofsListResult = rpc_expect_ok(
        &client,
        "index/proofs/list",
        CodeIndexProofsListParams {
            workspace: Some(workspace_param.clone()),
        },
    )
    .await;
    assert!(!proofs.proofs.is_empty());
    assert_eq!(
        proofs.proofs[0].generation_id,
        rebuild.status.generation_id.unwrap()
    );

    std::fs::write(
        workspace.join("src/auth.rs"),
        "pub fn oauth_refresh_token_changed() {}\n",
    )
    .unwrap();
    let stale: CodeIndexStatusResult = rpc_expect_ok(
        &client,
        "index/status",
        CodeIndexStatusParams {
            workspace: Some(workspace_param),
        },
    )
    .await;
    assert_eq!(stale.status.status, CodeIndexStatus::Stale);
    assert!(stale.status.stale);

    unsafe {
        std::env::remove_var("RODER_CODE_INDEX_HOME");
    }
    let _ = std::fs::remove_dir_all(root);
}
