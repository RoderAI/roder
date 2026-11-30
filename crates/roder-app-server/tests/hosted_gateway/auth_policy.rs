use super::*;

struct RewriteAndDenyPolicy;

impl HostedRequestPolicy for RewriteAndDenyPolicy {
    fn evaluate(
        &self,
        context: &HostedRequestContext,
        bearer_token: &str,
        mut request: JsonRpcRequest,
    ) -> HostedRequestPolicyDecision {
        assert_eq!(context.tenant.tenant_id, "tenant-a");
        assert_eq!(bearer_token, "rk_test_tenant_a_writer");
        match request.method.as_str() {
            "client/whoami" => {
                request.method = "hosted/whoami".to_string();
                HostedRequestPolicyDecision::allow(request)
            }
            "thread/list" => HostedRequestPolicyDecision::deny(format!(
                "policy_blocked credential={bearer_token}"
            )),
            _ => HostedRequestPolicyDecision::allow(request),
        }
    }
}

struct ExpiringExternalVerifier {
    valid: AtomicBool,
    checks: AtomicUsize,
}

impl ExpiringExternalVerifier {
    fn new() -> Self {
        Self {
            valid: AtomicBool::new(true),
            checks: AtomicUsize::new(0),
        }
    }
}

impl ExternalBearerVerifier for ExpiringExternalVerifier {
    fn verify_bearer(
        &self,
        token: &str,
        now: time::OffsetDateTime,
    ) -> Result<Option<HostedRequestContext>, HostedAuthError> {
        if token != "external-expiring-token" {
            return Ok(None);
        }
        self.checks.fetch_add(1, Ordering::SeqCst);
        if !self.valid.load(Ordering::SeqCst) {
            return Err(HostedAuthError::Expired);
        }
        Ok(Some(HostedRequestContext {
            tenant: TenantContext {
                tenant_id: "external-tenant".to_string(),
                display_name: None,
            },
            principal: PrincipalContext::User {
                user_id: "external-user".to_string(),
                display_name: None,
            },
            role: HostedRole::Member,
            scopes: vec![HostedScope::Read, HostedScope::Write],
            credential_id: Some("external:session-1".to_string()),
            authenticated_at: now,
        }))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn gateway_authenticates_and_serves_whoami_and_service_accounts() {
    let fixture = fixture("whoami", RateLimitConfig::default(), true).await;

    // Bad token: handshake fails before any dispatch.
    assert!(connect(&fixture.url, "rk_test_wrong").await.is_err());
    // Query-string credentials are rejected outright.
    let query_url = format!("{}/?token=rk_test_tenant_a_writer", fixture.url);
    let request = query_url.into_client_request().unwrap();
    assert!(tokio_tungstenite::connect_async(request).await.is_err());

    let mut socket = connect(&fixture.url, "rk_test_tenant_a_writer")
        .await
        .unwrap();
    let response = call(&mut socket, "initialize", serde_json::json!({})).await;
    assert!(response.error.is_none());

    let whoami = call(&mut socket, "hosted/whoami", serde_json::json!({})).await;
    let result = whoami.result.unwrap();
    assert_eq!(result["tenant"]["tenantId"], "tenant-a");
    assert_eq!(result["principal"]["user_id"], "user-tenant-a");

    // Service-account lifecycle: mint, use, revoke.
    let minted = call(
        &mut socket,
        "hosted/service_accounts/create",
        serde_json::json!({ "displayName": "ci" }),
    )
    .await;
    let token = minted.result.as_ref().unwrap()["token"]
        .as_str()
        .unwrap()
        .to_string();
    let key_id = minted.result.as_ref().unwrap()["keyId"]
        .as_str()
        .unwrap()
        .to_string();

    let mut sa_socket = connect(&fixture.url, &token).await.unwrap();
    let sa_whoami = call(&mut sa_socket, "hosted/whoami", serde_json::json!({})).await;
    assert_eq!(sa_whoami.result.unwrap()["tenant"]["tenantId"], "tenant-a");

    let revoked = call(
        &mut socket,
        "hosted/service_accounts/revoke",
        serde_json::json!({ "keyId": key_id }),
    )
    .await;
    assert_eq!(revoked.result.unwrap()["revoked"], true);

    // Revocation applies to the already-open service-account socket before
    // another request can reach the tenant runtime.
    let denied_existing = call(&mut sa_socket, "hosted/whoami", serde_json::json!({})).await;
    let error = denied_existing
        .error
        .expect("revoked socket must be denied");
    assert_eq!(error.code, -32013);
    assert!(error.message.contains("credential_revoked"));
    assert!(connect(&fixture.url, &token).await.is_err());

    // Audit shows the lifecycle without leaking secrets.
    let audit = call(&mut socket, "hosted/audit/list", serde_json::json!({})).await;
    let records = serde_json::to_string(&audit.result.unwrap()).unwrap();
    assert!(records.contains("service_account_created"));
    assert!(records.contains("service_account_revoked"));
    assert!(
        !records.contains(&token),
        "audit must never contain raw tokens"
    );

    let _ = fixture.authenticator;
    fixture.controller.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_external_bearers_are_revalidated_and_closed_without_notification_leaks() {
    let authenticator = Arc::new(HostedAuthenticator::default());
    let verifier = Arc::new(ExpiringExternalVerifier::new());
    authenticator.register_external_bearer_verifier(verifier.clone());
    let audit = Arc::new(AuditLog::default());
    let controller = serve_hosted_gateway(
        tenant_pool("external-revalidation", true),
        HostedGatewayOptions {
            lifecycle: None,
            listen: "127.0.0.1:0".to_string(),
            authenticator,
            tenants: Arc::new(TenantRegistry::default()),
            audit: audit.clone(),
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
    let url = format!("ws://{}", controller.listen_addr);

    let mut socket = connect(&url, "external-expiring-token").await.unwrap();
    assert!(verifier.checks.load(Ordering::SeqCst) >= 1);
    assert!(
        call(&mut socket, "initialize", serde_json::json!({}))
            .await
            .error
            .is_none()
    );
    let dispatch_checks = verifier.checks.load(Ordering::SeqCst);

    verifier.valid.store(false, Ordering::SeqCst);
    // Send nothing else. The gateway's independent auth timer must terminate
    // this passive socket, and no tenant notification may drain after the
    // credential has been rejected.
    let saw_terminal_auth_error = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let mut saw_terminal_auth_error = false;
        loop {
            match socket.next().await {
                Some(Ok(Message::Text(text))) => {
                    assert!(!text.contains("external-expiring-token"));
                    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
                    assert!(
                        value.get("method").is_none(),
                        "notifications must stop once auth is invalid: {value}"
                    );
                    let response: JsonRpcResponse = serde_json::from_value(value).unwrap();
                    let error = response
                        .error
                        .expect("terminal frame must be an auth error");
                    assert_eq!(error.code, -32013);
                    assert!(error.message.contains("credential_expired"));
                    saw_terminal_auth_error = true;
                }
                Some(Ok(Message::Close(_))) | None => return saw_terminal_auth_error,
                Some(Ok(_)) => {}
                Some(Err(error)) => panic!("unexpected socket error before close: {error}"),
            }
        }
    })
    .await
    .expect("idle expired socket was not closed by the auth timer");
    assert!(saw_terminal_auth_error);
    assert!(verifier.checks.load(Ordering::SeqCst) > dispatch_checks);

    let records = serde_json::to_string(&audit.for_tenant("external-tenant")).unwrap();
    assert!(records.contains("auth_revalidation_failed"));
    assert!(records.contains("credential_expired"));
    assert!(!records.contains("external-expiring-token"));

    controller.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_subprotocol_auth_requires_and_echoes_remote_protocol() {
    let fixture = fixture("browser-auth", RateLimitConfig::default(), true).await;
    let mut request = fixture.url.as_str().into_client_request().unwrap();
    request.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        "roder.remote.v1, bearer.rk_test_tenant_a_writer"
            .parse()
            .unwrap(),
    );
    let (mut socket, response) = tokio_tungstenite::connect_async(request).await.unwrap();
    assert_eq!(
        response
            .headers()
            .get("Sec-WebSocket-Protocol")
            .and_then(|value| value.to_str().ok()),
        Some("roder.remote.v1")
    );
    assert!(
        call(&mut socket, "initialize", serde_json::json!({}))
            .await
            .error
            .is_none()
    );
    socket.close(None).await.unwrap();

    let mut missing_protocol = fixture.url.as_str().into_client_request().unwrap();
    missing_protocol.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        "bearer.rk_test_tenant_a_writer".parse().unwrap(),
    );
    assert!(
        tokio_tungstenite::connect_async(missing_protocol)
            .await
            .is_err()
    );

    fixture.controller.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn hosted_health_endpoints_do_not_require_auth() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let fixture = fixture("health", RateLimitConfig::default(), true).await;
    for draining in [false, true, false] {
        if draining {
            fixture.pool.begin_owner_drain().await;
        } else {
            fixture.pool.resume_owner_admission().await;
        }
        for path in ["/readyz", "/healthz"] {
            let mut stream = tokio::net::TcpStream::connect(fixture.controller.listen_addr)
                .await
                .unwrap();
            stream
                .write_all(format!("GET {path} HTTP/1.1\r\nHost: roder\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut buffer = [0_u8; 512];
            let bytes_read = stream.read(&mut buffer).await.unwrap();
            let response = String::from_utf8_lossy(&buffer[..bytes_read]);

            if draining && path == "/readyz" {
                assert!(response.starts_with("HTTP/1.1 503"));
            } else {
                assert!(response.starts_with("HTTP/1.1 200 OK"));
                assert!(response.ends_with("\r\n\r\nok\n"));
            }
        }
    }
    fixture.controller.stop().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn request_policy_can_rewrite_or_deny_without_leaking_bearer() {
    let fixture = fixture_with_policy(
        "request-policy",
        RateLimitConfig::default(),
        true,
        Arc::new(RewriteAndDenyPolicy),
    )
    .await;
    let mut socket = connect(&fixture.url, "rk_test_tenant_a_writer")
        .await
        .unwrap();
    assert!(
        call(&mut socket, "initialize", serde_json::json!({}))
            .await
            .error
            .is_none()
    );

    let rewritten = call(&mut socket, "client/whoami", serde_json::json!({})).await;
    assert_eq!(rewritten.result.unwrap()["tenant"]["tenantId"], "tenant-a");

    let denied = call(&mut socket, "thread/list", serde_json::json!({})).await;
    let error = denied.error.unwrap();
    assert_eq!(error.code, -32012);
    assert!(error.message.contains("policy_blocked"));
    assert!(!error.message.contains("rk_test_tenant_a_writer"));

    let audit = serde_json::to_string(&fixture.audit.for_tenant("tenant-a")).unwrap();
    assert!(audit.contains("request_policy_denied"));
    assert!(!audit.contains("rk_test_tenant_a_writer"));

    fixture.controller.stop().await.unwrap();
}
