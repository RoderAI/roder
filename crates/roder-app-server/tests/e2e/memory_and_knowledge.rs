use super::*;

#[tokio::test]
async fn memory_methods_save_query_read_update_delete_and_preview() {
    let root = std::env::temp_dir().join(format!("roder-memory-e2e-{}", uuid::Uuid::new_v4()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.install(MemoryExtension::new(root)).unwrap();
    builder
        .install(OpenAiEmbeddingsExtension::with_api_key("test-key"))
        .unwrap();
    builder
        .install(GoogleEmbeddingsExtension::with_api_key("test-key"))
        .unwrap();
    builder
        .install(ZeroEntropyEmbeddingsExtension::with_api_key("test-key"))
        .unwrap();
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let saved: MemorySaveResult = rpc_expect_ok(
        &client,
        "memory/save",
        MemorySaveParams {
            scope: MemoryScope::Project("roder".to_string()),
            text: "sqlite vector memories recall project facts".to_string(),
            metadata: serde_json::json!({"source":"test"}),
        },
    )
    .await;

    let listed: MemoryListResult = rpc_expect_ok(
        &client,
        "memory/list",
        MemoryListParams {
            scope: Some(MemoryScope::Project("roder".to_string())),
            limit: Some(10),
        },
    )
    .await;
    assert_eq!(listed.memories.len(), 1);

    let queried: MemoryQueryResult = rpc_expect_ok(
        &client,
        "memory/query",
        MemoryQueryParams {
            scope: Some(MemoryScope::Project("roder".to_string())),
            text: "vector recall".to_string(),
            limit: Some(5),
            include_global: false,
        },
    )
    .await;
    assert_eq!(
        queried.results[0].record.id.as_deref(),
        Some(saved.memory_id.as_str())
    );
    assert!(queried.results[0].citation.is_some());

    let read: MemoryReadResult = rpc_expect_ok(
        &client,
        "memory/read",
        MemoryReadParams {
            memory_id: saved.memory_id.clone(),
        },
    )
    .await;
    assert!(read.memory.unwrap().text.contains("sqlite vector"));

    let updated: MemorySaveResult = rpc_expect_ok(
        &client,
        "memory/update",
        MemoryUpdateParams {
            memory_id: saved.memory_id.clone(),
            text: "updated memory fact".to_string(),
            metadata: serde_json::json!({}),
        },
    )
    .await;
    assert_eq!(updated.memory_id, saved.memory_id);

    let providers: MemoryProviderListResult = request(&client, "memory/provider/list", None).await;
    assert!(
        providers
            .providers
            .iter()
            .any(|provider| provider.id == "openai")
    );
    assert!(
        providers
            .providers
            .iter()
            .any(|provider| provider.id == "google"
                && provider.default_model == "gemini-embedding-2")
    );
    assert!(
        providers
            .providers
            .iter()
            .any(|provider| provider.id == "zeroentropy" && provider.default_model == "zembed-1")
    );

    let preview: MemoryRecallPreviewResult = rpc_expect_ok(
        &client,
        "memory/recall/preview",
        MemoryRecallPreviewParams {
            thread_id: "thread".to_string(),
            turn_id: "turn".to_string(),
            scope: Some(MemoryScope::Project("roder".to_string())),
            text: "updated".to_string(),
            limit: Some(5),
            include_global: false,
        },
    )
    .await;
    assert!(!preview.citations.is_empty());

    let deleted: MemoryDeleteResult = rpc_expect_ok(
        &client,
        "memory/delete",
        MemoryDeleteParams {
            memory_id: saved.memory_id,
        },
    )
    .await;
    assert!(deleted.deleted);
}

#[tokio::test]
async fn knowledge_methods_cover_document_lifecycle_links_and_revisions() {
    let root = std::env::temp_dir().join(format!("roder-knowledge-e2e-{}", uuid::Uuid::new_v4()));
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.install(KnowledgeMdExtension::new(root)).unwrap();
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let scope = MemoryScope::Project("roder".to_string());
    let saved: KnowledgeSaveResult = rpc_expect_ok(
        &client,
        "knowledge/save",
        KnowledgeSaveParams {
            scope: scope.clone(),
            kind: roder_api::knowledge::KnowledgeKind::Decision,
            title: "Adopt markdown knowledge engine".to_string(),
            tags: vec!["adr".to_string()],
            body: "Knowledge lives in markdown files; codeword kestrel.".to_string(),
        },
    )
    .await;
    let doc_id = saved.document.id.clone();
    assert_eq!(saved.document.revision, 1);

    let second: KnowledgeSaveResult = rpc_expect_ok(
        &client,
        "knowledge/save",
        KnowledgeSaveParams {
            scope: scope.clone(),
            kind: roder_api::knowledge::KnowledgeKind::Note,
            title: "Older note".to_string(),
            tags: Vec::new(),
            body: "Superseded soon.".to_string(),
        },
    )
    .await;

    let listed: KnowledgeListResult = rpc_expect_ok(
        &client,
        "knowledge/list",
        KnowledgeListParams {
            scope: Some(scope.clone()),
            kind: None,
            tag: None,
            status: None,
            include_archived: false,
            limit: Some(10),
        },
    )
    .await;
    assert_eq!(listed.documents.len(), 2);

    let searched: KnowledgeSearchResults = rpc_expect_ok(
        &client,
        "knowledge/search",
        KnowledgeSearchParams {
            scope: Some(scope.clone()),
            text: "kestrel".to_string(),
            kind: None,
            limit: Some(5),
            include_global: false,
        },
    )
    .await;
    assert_eq!(searched.results.len(), 1);
    assert_eq!(searched.results[0].document.id, doc_id);
    assert!(searched.results[0].citation.snippet.contains("kestrel"));

    let updated: KnowledgeSaveResult = rpc_expect_ok(
        &client,
        "knowledge/update",
        KnowledgeUpdateParams {
            doc_id: doc_id.clone(),
            title: None,
            body: Some("Knowledge lives in markdown files; updated body.".to_string()),
            status: None,
            tags: None,
        },
    )
    .await;
    assert_eq!(updated.document.revision, 2);

    let original: KnowledgeReadResult = rpc_expect_ok(
        &client,
        "knowledge/read",
        KnowledgeReadParams {
            doc_id: doc_id.clone(),
            revision: Some(1),
        },
    )
    .await;
    assert!(original.document.unwrap().body.contains("kestrel"));

    let linked: KnowledgeSaveResult = rpc_expect_ok(
        &client,
        "knowledge/links/set",
        KnowledgeLinkSetParams {
            from: doc_id.clone(),
            to: second.document.id.clone(),
            link_type: roder_api::knowledge::KnowledgeLinkType::Supersedes,
            remove: false,
        },
    )
    .await;
    assert_eq!(linked.document.links.len(), 1);
    assert_eq!(linked.document.links[0].to, second.document.id);

    let revisions: KnowledgeRevisionsResult = rpc_expect_ok(
        &client,
        "knowledge/revisions/list",
        KnowledgeRevisionsParams {
            doc_id: doc_id.clone(),
        },
    )
    .await;
    assert_eq!(
        revisions
            .revisions
            .iter()
            .map(|info| info.revision)
            .collect::<Vec<_>>(),
        vec![3, 2, 1]
    );

    let deleted: KnowledgeDeleteResult = rpc_expect_ok(
        &client,
        "knowledge/delete",
        KnowledgeDeleteParams {
            doc_id: doc_id.clone(),
        },
    )
    .await;
    assert!(deleted.archived);

    let after_delete: KnowledgeListResult = rpc_expect_ok(
        &client,
        "knowledge/list",
        KnowledgeListParams {
            scope: Some(scope),
            kind: None,
            tag: None,
            status: None,
            include_archived: false,
            limit: Some(10),
        },
    )
    .await;
    assert_eq!(after_delete.documents.len(), 1);

    let still_readable: KnowledgeReadResult = rpc_expect_ok(
        &client,
        "knowledge/read",
        KnowledgeReadParams {
            doc_id,
            revision: None,
        },
    )
    .await;
    assert_eq!(
        still_readable.document.unwrap().status,
        roder_api::knowledge::KnowledgeStatus::Archived
    );
}
