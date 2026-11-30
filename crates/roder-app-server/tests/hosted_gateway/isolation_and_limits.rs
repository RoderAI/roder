use super::*;

#[tokio::test(flavor = "multi_thread")]
async fn tenants_run_isolated_runtimes_with_isolated_stores_and_notifications() {
    let fixture = fixture("isolation", RateLimitConfig::default(), true).await;
    let mut tenant_a = connect(&fixture.url, "rk_test_tenant_a_writer")
        .await
        .unwrap();
    let mut tenant_b = connect(&fixture.url, "rk_test_tenant_b_writer")
        .await
        .unwrap();
    for socket in [&mut tenant_a, &mut tenant_b] {
        assert!(
            call(socket, "initialize", serde_json::json!({}))
                .await
                .error
                .is_none()
        );
    }

    let workspace = temp_dir("isolation-ws");
    let created = call(
        &mut tenant_a,
        "workspace/create",
        serde_json::json!({
            "name": null,
            "roots": [{ "path": workspace.display().to_string(), "name": null }],
            "defaultRootPath": workspace.display().to_string(),
        }),
    )
    .await;
    assert!(created.error.is_none(), "{:?}", created.error);
    let workspace_result = created.result.unwrap();
    let started = call(
        &mut tenant_a,
        "thread/start",
        serde_json::json!({
            "workspaceId": workspace_result["workspace"]["id"],
            "rootId": workspace_result["workspace"]["defaultRootId"],
            "model": "mock",
            "modelProvider": null,
            "reasoning": null,
        }),
    )
    .await;
    assert!(started.error.is_none(), "{:?}", started.error);
    let thread_id = started.result.unwrap()["thread"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // Tenant B's runtime has never seen the thread: list is empty and reads
    // fail — isolation by construction, not by request filtering.
    let listed = call(&mut tenant_b, "thread/list", serde_json::json!({})).await;
    let count = listed.result.unwrap()["data"].as_array().map(Vec::len);
    assert_eq!(count, Some(0), "tenant B must not list tenant A threads");
    // thread/read returns no data for B (its store has no such thread) and
    // archive fails outright.
    let read = call(
        &mut tenant_b,
        "thread/read",
        serde_json::json!({ "threadId": thread_id }),
    )
    .await;
    let leaked = read
        .result
        .as_ref()
        .and_then(|result| result.get("thread"))
        .is_some_and(|thread| !thread.is_null());
    assert!(
        read.error.is_some() || !leaked,
        "thread/read must not leak tenant A data: {:?}",
        read.result
    );
    // Archive on B's runtime is a no-op against B's empty store; tenant A's
    // thread stays fully readable afterwards.
    let _ = call(
        &mut tenant_b,
        "thread/archive",
        serde_json::json!({ "threadId": thread_id }),
    )
    .await;
    let still_there = call(
        &mut tenant_a,
        "thread/read",
        serde_json::json!({ "threadId": thread_id }),
    )
    .await;
    let thread = &still_there.result.expect("tenant A read")["thread"];
    assert_eq!(thread["id"].as_str(), Some(thread_id.as_str()));

    // A turn in tenant A's thread emits notifications to A but never to B.
    let turn = call(
        &mut tenant_a,
        "turn/start",
        serde_json::json!({
            "threadId": thread_id,
            "prompt": "hello",
            "mcpAuthToken": "turn-scoped-mcp-token"
        }),
    )
    .await;
    assert!(turn.error.is_none(), "{:?}", turn.error);
    assert_eq!(
        roder_api::mcp_auth::thread_token(&thread_id).as_deref(),
        Some("turn-scoped-mcp-token")
    );

    let mut a_saw_notification = false;
    for _ in 0..50 {
        match tokio::time::timeout(std::time::Duration::from_millis(200), tenant_a.next()).await {
            Ok(Some(Ok(Message::Text(text)))) => {
                let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                if value.get("method").is_some()
                    && value["params"]["threadId"].as_str() == Some(thread_id.as_str())
                {
                    a_saw_notification = true;
                    break;
                }
            }
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    assert!(
        a_saw_notification,
        "owner tenant must receive thread notifications"
    );

    // Tenant B's socket stays silent (its runtime emitted nothing).
    let quiet = tokio::time::timeout(std::time::Duration::from_millis(500), tenant_b.next()).await;
    assert!(
        quiet.is_err(),
        "tenant B must not receive tenant A notifications"
    );

    roder_api::mcp_auth::clear_thread_token(&thread_id);
    fixture.controller.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn gateway_dispatches_tenant_hooks_on_thread_start() {
    // Minimal always-200 hook target counting hits.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let hook_url = format!("http://{}/hook", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let task_hits = hits.clone();
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let mut buffer = [0u8; 8192];
            let _ = stream.read(&mut buffer).await;
            task_hits.fetch_add(1, Ordering::SeqCst);
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n")
                .await;
        }
    });

    let fixture = fixture("hooks-e2e", RateLimitConfig::default(), true).await;
    let mut socket = connect(&fixture.url, "rk_test_tenant_a_writer")
        .await
        .unwrap();
    assert!(
        call(&mut socket, "initialize", serde_json::json!({}))
            .await
            .error
            .is_none()
    );

    let created = call(
        &mut socket,
        "hosted/hooks/create",
        serde_json::json!({ "hook": {
            "id": "hook-e2e",
            "scope": "tenant",
            "eventKinds": ["thread."],
            "url": hook_url,
            "enabled": true,
            "createdAt": "1970-01-01T00:00:00Z",
            "updatedAt": "1970-01-01T00:00:00Z",
        }}),
    )
    .await;
    assert!(created.error.is_none(), "{:?}", created.error);
    let listed = call(&mut socket, "hosted/hooks/list", serde_json::json!({})).await;
    assert_eq!(
        listed.result.unwrap()["hooks"].as_array().map(Vec::len),
        Some(1)
    );

    let workspace = temp_dir("hooks-ws");
    let created = call(
        &mut socket,
        "workspace/create",
        serde_json::json!({
            "name": null,
            "roots": [{ "path": workspace.display().to_string(), "name": null }],
            "defaultRootPath": workspace.display().to_string(),
        }),
    )
    .await;
    let workspace_result = created.result.unwrap();
    let started = call(
        &mut socket,
        "thread/start",
        serde_json::json!({
            "workspaceId": workspace_result["workspace"]["id"],
            "rootId": workspace_result["workspace"]["defaultRootId"],
            "model": "mock",
            "modelProvider": null,
            "reasoning": null,
        }),
    )
    .await;
    assert!(started.error.is_none(), "{:?}", started.error);

    // The hook fires asynchronously; poll briefly.
    let mut delivered = false;
    for _ in 0..40 {
        if hits.load(Ordering::SeqCst) >= 1 {
            delivered = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(delivered, "thread/start must dispatch the tenant hook");

    fixture.controller.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn hosted_profile_denies_local_workspaces_by_default() {
    let fixture = fixture("no-local-ws", RateLimitConfig::default(), false).await;
    let mut socket = connect(&fixture.url, "rk_test_tenant_a_writer")
        .await
        .unwrap();

    let denied = call(
        &mut socket,
        "workspace/create",
        serde_json::json!({
            "name": null,
            "roots": [{ "path": "/etc", "name": null }],
            "defaultRootPath": "/etc",
        }),
    )
    .await;
    let error = denied.error.expect("workspace/create must be denied");
    assert!(
        error.message.contains("local_workspace_disabled"),
        "{}",
        error.message
    );

    let denied = call(
        &mut socket,
        "thread/start",
        serde_json::json!({ "workspaceId": "w", "cwd": "/etc" }),
    )
    .await;
    let error = denied.error.expect("thread/start with cwd must be denied");
    assert!(
        error.message.contains("local_workspace_disabled"),
        "{}",
        error.message
    );

    fixture.controller.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_tenant_runtimes_evict_without_touching_busy_ones() {
    let pool = tenant_pool_with_ttl("evict", true, std::time::Duration::from_millis(0));

    // A held lease (in-flight request / resident connection) blocks
    // eviction; a released one does not.
    let lease_a = pool.lease("tenant-a").await.unwrap();
    let lease_b = pool.lease("tenant-b").await.unwrap();
    drop(lease_b);
    assert_eq!(pool.len().await, 2);

    let evicted = pool.evict_idle().await;
    assert_eq!(evicted, vec!["tenant-b".to_string()]);
    assert_eq!(pool.len().await, 1);

    drop(lease_a);
    let evicted = pool.evict_idle().await;
    assert_eq!(evicted, vec!["tenant-a".to_string()]);
    assert!(pool.is_empty().await);

    // Per-tenant data directories are distinct (separate stores and
    // automation databases by construction).
    let lease_a = pool.lease("tenant-a").await.unwrap();
    let lease_b = pool.lease("tenant-b").await.unwrap();
    assert!(!Arc::ptr_eq(&lease_a.server, &lease_b.server));
    pool.shutdown(std::time::Duration::from_secs(1)).await;
    assert!(pool.is_empty().await);
}

#[tokio::test(flavor = "multi_thread")]
async fn gateway_periodically_evicts_idle_runtimes_and_stops_on_shutdown() {
    let pool = tenant_pool_with_ttl(
        "periodic-eviction",
        false,
        std::time::Duration::from_millis(20),
    );
    let controller = serve_hosted_gateway(
        pool.clone(),
        HostedGatewayOptions {
            lifecycle: None,
            listen: "127.0.0.1:0".to_string(),
            authenticator: Arc::new(HostedAuthenticator::default()),
            tenants: Arc::new(TenantRegistry::default()),
            audit: Arc::new(AuditLog::default()),
            limits: RateLimitConfig::default(),
            hooks: Arc::new(roder_app_server::hosted::HookStore::default()),
            hook_delivery: Arc::new(roder_app_server::hosted::HookDeliveryService::new(
                Default::default(),
            )),
            request_policy: Arc::new(AllowAllHostedRequestPolicy),
        },
    )
    .await
    .unwrap();

    let lease = pool.lease("tenant-idle").await.unwrap();
    assert!(
        !lease.server.runtime.allows_local_workspaces(),
        "the hosted profile must reach native workspace-tool enforcement"
    );
    drop(lease);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        while !pool.is_empty().await {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("gateway did not evict the idle tenant runtime");

    controller.stop().await.unwrap();
    let lease = pool.lease("tenant-after-shutdown").await.unwrap();
    drop(lease);
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert_eq!(
        pool.len().await,
        1,
        "the eviction loop must stop with the gateway"
    );
    pool.shutdown(std::time::Duration::ZERO).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rate_and_size_limits_fail_requests_deterministically() {
    let fixture = fixture(
        "limits",
        RateLimitConfig {
            burst: 3,
            per_second: 0.0001,
            max_request_bytes: 4096,
        },
        true,
    )
    .await;
    let mut socket = connect(&fixture.url, "rk_test_tenant_a_writer")
        .await
        .unwrap();

    let mut limited = false;
    for _ in 0..5 {
        let response = call(&mut socket, "hosted/whoami", serde_json::json!({})).await;
        if let Some(error) = response.error {
            assert!(error.message.contains("rate limit"), "{}", error.message);
            limited = true;
            break;
        }
    }
    assert!(limited, "burst of 3 must rate-limit the 4th request");

    // Oversized frames are rejected without parsing (the gateway answers
    // with a null-id error because it never reads the request id).
    let huge = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "big",
        "method": "hosted/whoami",
        "params": { "padding": "x".repeat(5000) },
    });
    socket
        .send(Message::Text(serde_json::to_string(&huge).unwrap().into()))
        .await
        .unwrap();
    let raw = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let Message::Text(text) = raw else {
        panic!("expected text response");
    };
    assert!(text.contains("too large"), "{text}");

    fixture.controller.stop().await.unwrap();
}
