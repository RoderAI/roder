use super::*;

#[tokio::test]
async fn test_app_server_e2e() {
    let engine = Arc::new(FakeInferenceEngine);
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.tool_contributor(roder_tools::echo_tool_contributor());
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut events = client.subscribe_events();

    let status: InitializeResult = request(&client, "initialize", None).await;
    assert_eq!(status.backend, roder_api::BACKEND_RODER);
    assert_eq!(status.provider, PROVIDER_MOCK);
    assert_eq!(status.model, "mock");

    let extensions: ExtensionsListResult = request(&client, "extensions/list", None).await;
    assert!(extensions.extensions.is_empty());

    let providers: ProvidersListResult = request(&client, "providers/list", None).await;
    assert_eq!(providers.active_backend, roder_api::BACKEND_RODER);
    assert_eq!(providers.providers.len(), 1);
    assert_eq!(providers.providers[0].id, PROVIDER_MOCK);

    let tools: ToolsListResult = request(&client, "tools/list", None).await;
    assert!(tools.tools.iter().any(|tool| tool.name == "echo"));

    let selected: ProviderSelectResult = rpc_expect_ok(
        &client,
        "providers/select",
        ProviderSelectParams {
            backend: None,
            provider: PROVIDER_MOCK.to_string(),
            model: Some("alternate-mock-model".to_string()),
            reasoning: Some("none".to_string()),
            thread_id: None,
        },
    )
    .await;
    assert_eq!(selected.backend, roder_api::BACKEND_RODER);
    assert_eq!(selected.provider, PROVIDER_MOCK);
    assert_eq!(selected.model, "alternate-mock-model");
    assert_eq!(selected.reasoning, "none");

    let status: InitializeResult = request(&client, "initialize", None).await;
    assert_eq!(status.provider, PROVIDER_MOCK);
    assert_eq!(status.model, "alternate-mock-model");

    let invalid_provider = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("providers/select-invalid")),
            method: "providers/select".to_string(),
            params: Some(
                serde_json::to_value(ProviderSelectParams {
                    backend: None,
                    provider: "missing-provider".to_string(),
                    model: Some("missing-model".to_string()),
                    reasoning: None,
                    thread_id: None,
                })
                .unwrap(),
            ),
        })
        .await;
    assert!(invalid_provider.result.is_none());
    let error = invalid_provider
        .error
        .expect("missing invalid provider error");
    assert_eq!(error.code, -32000);
    assert!(error.message.contains("missing-provider"));

    let thread_start = start_thread(&client).await;
    assert_eq!(thread_start.model_provider, PROVIDER_MOCK);
    assert_eq!(thread_start.model, "alternate-mock-model");
    assert!(!thread_start.thread.id.is_empty());

    let threads: ThreadListResult = rpc_expect_ok(
        &client,
        "thread/list",
        ThreadListParams {
            limit: None,
            cursor: None,
        },
    )
    .await;
    assert!(
        threads
            .data
            .iter()
            .any(|thread| thread.id == thread_start.thread.id)
    );
    assert!(threads.next_cursor.is_none());

    let _older_thread = start_thread(&client).await;
    // thread/list orders by creation time at second resolution; ties between
    // threads created in the same second break nondeterministically, so put
    // the two threads in different seconds.
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let newest_thread = start_thread(&client).await;
    let first_page: ThreadListResult = rpc_expect_ok(
        &client,
        "thread/list",
        ThreadListParams {
            limit: Some(1),
            cursor: None,
        },
    )
    .await;
    assert_eq!(first_page.data.len(), 1);
    assert_eq!(first_page.data[0].id, newest_thread.thread.id);
    let cursor = first_page
        .next_cursor
        .as_deref()
        .expect("limited first page should expose a next cursor");

    let second_page: ThreadListResult = rpc_expect_ok(
        &client,
        "thread/list",
        ThreadListParams {
            limit: Some(1),
            cursor: Some(cursor.to_string()),
        },
    )
    .await;
    assert_eq!(second_page.data.len(), 1);
    assert_ne!(second_page.data[0].id, newest_thread.thread.id);

    let started = start_turn(&client, &thread_start.thread.id, "Hello").await;
    assert!(!started.turn_id.is_empty());

    let mut kinds = Vec::new();
    for _ in 0..20 {
        let envelope = tokio::time::timeout(Duration::from_secs(2), events.recv())
            .await
            .unwrap()
            .unwrap();
        if envelope.thread_id.as_deref() == Some(&thread_start.thread.id) {
            kinds.push(envelope.kind);
        }
        if kinds.iter().any(|kind| kind == "turn.completed") {
            break;
        }
    }

    assert!(
        kinds.iter().any(|kind| kind == "turn.started"),
        "missing turn.started: {kinds:?}"
    );
    assert!(
        kinds.iter().any(|kind| kind == "inference.started"),
        "missing inference.started: {kinds:?}"
    );
    assert!(
        kinds.iter().any(|kind| kind == "inference.event_received"),
        "missing inference.event_received: {kinds:?}"
    );
    assert!(
        kinds.iter().any(|kind| kind == "turn.completed"),
        "missing turn.completed: {kinds:?}"
    );
}

#[tokio::test]
async fn internal_errors_include_structured_details() {
    let engine = Arc::new(FakeInferenceEngine);
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(engine);
    builder.thread_store_factory(Arc::new(FailingThreadStoreFactory));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);

    let response = client
        .send_request(JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(serde_json::json!("thread/list")),
            method: "thread/list".to_string(),
            params: Some(
                serde_json::to_value(ThreadListParams {
                    limit: None,
                    cursor: None,
                })
                .unwrap(),
            ),
        })
        .await;

    let error = response.error.expect("missing internal error");

    assert_eq!(error.code, -32000);
    assert!(error.message.contains("parse thread metadata"));
    assert!(
        error
            .data
            .as_ref()
            .and_then(|data| data.get("details"))
            .and_then(serde_json::Value::as_str)
            .is_some_and(|details| details.contains("metadata.json"))
    );
}

/// Minimal version-control provider: a review needs one to resolve its target,
/// and a stub keeps the test independent of the checkout's real git state.
#[derive(Debug)]
struct StubReviewVcs;

#[async_trait::async_trait]
impl roder_api::version_control::VcsProvider for StubReviewVcs {
    fn id(&self) -> String {
        "stub-review".to_string()
    }

    fn display_name(&self) -> String {
        "Stub Review VCS".to_string()
    }

    async fn detect(
        &self,
        workspace_root: &std::path::Path,
    ) -> Result<
        Option<roder_api::version_control::VcsDetectionClaim>,
        roder_api::version_control::VcsError,
    > {
        Ok(Some(roder_api::version_control::VcsDetectionClaim {
            workspace: roder_api::version_control::VcsWorkspace {
                root: workspace_root.to_path_buf(),
                id: Some("headsha".to_string()),
            },
            priority: 1,
            metadata: serde_json::Value::Null,
        }))
    }

    async fn status(
        &self,
        request: roder_api::version_control::VcsStatusRequest,
    ) -> Result<roder_api::version_control::VcsStatus, roder_api::version_control::VcsError> {
        Ok(roder_api::version_control::VcsStatus {
            provider: roder_api::version_control::VcsProviderIdentity {
                id: self.id(),
                display_name: self.display_name(),
            },
            workspace: roder_api::version_control::VcsWorkspace {
                root: request.workspace_root,
                id: Some("headsha".to_string()),
            },
            active_line: None,
            base: Some(roder_api::version_control::VcsBase {
                ref_name: Some("origin/main".to_string()),
                sha: Some("basesha".to_string()),
            }),
            capabilities: roder_api::version_control::VcsCapabilities::default(),
            changed_file_count: 0,
        })
    }

    async fn list_changes(
        &self,
        _request: roder_api::version_control::VcsListChangesRequest,
    ) -> Result<Vec<roder_api::version_control::VcsChangedFile>, roder_api::version_control::VcsError>
    {
        Ok(Vec::new())
    }

    async fn read_changed_content(
        &self,
        request: roder_api::version_control::VcsReadChangedContentRequest,
    ) -> Result<
        roder_api::version_control::VcsChangedContentPage,
        roder_api::version_control::VcsError,
    > {
        Ok(roder_api::version_control::VcsChangedContentPage {
            path: request.path,
            content: None,
            offset: 0,
            total_lines: 0,
            next_offset: None,
            binary: false,
        })
    }
}

#[tokio::test]
async fn review_start_streams_findings_and_publish_reports_no_publisher() {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    builder.version_control_provider(Arc::new(StubReviewVcs));
    let runtime = Arc::new(Runtime::new(builder.build().unwrap(), Default::default()).unwrap());
    let client = start_server_with(runtime);
    let mut notifications = client.subscribe_notifications();
    let thread = start_thread(&client).await.thread;

    let publishers: ReviewPublishersListResult =
        request(&client, "review/publishers/list", None).await;
    assert!(
        publishers.publishers.is_empty(),
        "no review publisher extension is installed in this registry"
    );

    let started: ReviewStartResult = rpc_expect_ok(
        &client,
        "review/start",
        ReviewStartParams {
            thread_id: thread.id.clone(),
            target: ReviewTarget::Custom {
                instructions: "FAKE_REVIEW_FINDINGS review the working diff".to_string(),
            },
            delivery: ReviewDelivery::Detached,
            publish: None,
        },
    )
    .await;
    assert_ne!(
        started.review_thread_id, thread.id,
        "a review runs on a detached child thread"
    );
    assert!(
        started.output.is_none(),
        "detached delivery returns before the findings exist"
    );

    let started_notification =
        wait_for_notification(&mut notifications, "review/started", Some(&thread.id)).await;
    assert_eq!(started_notification.params["reviewId"], started.review_id);
    assert_eq!(
        started_notification.params["reviewThreadId"],
        started.review_thread_id
    );

    let completed =
        wait_for_notification(&mut notifications, "review/completed", Some(&thread.id)).await;
    assert_eq!(completed.params["reviewId"], started.review_id);
    let output: ReviewOutput = serde_json::from_value(completed.params["output"].clone()).unwrap();
    assert_eq!(output.findings.len(), 1);
    assert_eq!(output.findings[0].priority, ReviewPriority::P1);
    assert_eq!(
        output.findings[0].code_location.line_range.end, 12,
        "the structured location must survive the parse ladder"
    );
    assert_eq!(
        output.overall_correctness.as_deref(),
        Some("patch is incorrect")
    );

    let missing_publisher = rpc_expect_err(
        &client,
        "review/publish",
        ReviewPublishParams {
            review_id: started.review_id.clone(),
            publisher_id: None,
            finding_indexes: None,
            destination: None,
            dry_run: true,
        },
    )
    .await;
    assert!(
        missing_publisher
            .message
            .contains("no review publisher is installed"),
        "unexpected error: {}",
        missing_publisher.message
    );

    let unknown_review = rpc_expect_err(
        &client,
        "review/publish",
        ReviewPublishParams {
            review_id: "review-that-never-ran".to_string(),
            publisher_id: None,
            finding_indexes: None,
            destination: None,
            dry_run: true,
        },
    )
    .await;
    assert_eq!(unknown_review.code, -32602);
    assert!(
        unknown_review
            .message
            .contains("is not in this session's history"),
        "unexpected error: {}",
        unknown_review.message
    );
}
