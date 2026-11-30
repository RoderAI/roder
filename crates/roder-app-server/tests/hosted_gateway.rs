//! Hosted gateway e2e over loopback WebSocket (phase 72, Tasks 2–3): auth
//! before dispatch, query-token rejection, hosted/whoami + service-account
//! lifecycle, per-tenant runtime isolation (stores and notifications),
//! hosted workspace policy, idle eviction, and rate limits. Fully offline
//! with the fake inference engine.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use futures::{SinkExt, StreamExt};
use roder_api::extension::ExtensionRegistryBuilder;
use roder_api::identity::{
    HostedRequestContext, HostedRole, HostedScope, PrincipalContext, TenantContext,
};
use roder_app_server::AppServer;
use roder_app_server::hosted::auth::PrincipalSeed;
use roder_app_server::hosted::{
    AllowAllHostedRequestPolicy, AuditLog, ExternalBearerVerifier, HostedAuthError,
    HostedAuthenticator, HostedGatewayOptions, HostedRequestPolicy, HostedRequestPolicyDecision,
    HostedRuntimePool, HostedRuntimeProfile, RateLimitConfig, TenantRegistry, serve_hosted_gateway,
};
use roder_core::fake_provider::FakeInferenceEngine;
use roder_core::{Runtime, RuntimeConfig};
use roder_ext_jsonl_thread_store::store::JsonlThreadStoreFactory;
use roder_protocol::{JsonRpcRequest, JsonRpcResponse};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

fn temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("roder-hosted-{label}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Per-tenant app-server factory: every tenant gets its own runtime with a
/// private JSONL thread store under its data directory.
fn tenant_pool(label: &str, allow_local_workspaces: bool) -> Arc<HostedRuntimePool> {
    tenant_pool_with_ttl(
        label,
        allow_local_workspaces,
        std::time::Duration::from_secs(3600),
    )
}

fn tenant_pool_with_ttl(
    label: &str,
    allow_local_workspaces: bool,
    idle_ttl: std::time::Duration,
) -> Arc<HostedRuntimePool> {
    Arc::new(HostedRuntimePool::new(
        HostedRuntimeProfile {
            data_root: temp_dir(label),
            allow_local_workspaces,
            idle_ttl,
        },
        Arc::new(|_tenant_id, data_dir| {
            Box::pin(async move {
                let mut builder = ExtensionRegistryBuilder::new();
                builder.inference_engine(Arc::new(FakeInferenceEngine));
                builder.thread_store_factory(Arc::new(JsonlThreadStoreFactory {
                    base_path: data_dir.join("threads"),
                }));
                let runtime = Arc::new(Runtime::new(
                    builder.build().unwrap(),
                    RuntimeConfig::default(),
                )?);
                Ok(Arc::new(AppServer::new(runtime)))
            })
        }),
    ))
}

struct Fixture {
    pool: Arc<HostedRuntimePool>,
    controller: roder_app_server::hosted::HostedGatewayController,
    authenticator: Arc<HostedAuthenticator>,
    audit: Arc<AuditLog>,
    url: String,
}

async fn fixture(label: &str, limits: RateLimitConfig, allow_local_workspaces: bool) -> Fixture {
    fixture_with_policy(
        label,
        limits,
        allow_local_workspaces,
        Arc::new(AllowAllHostedRequestPolicy),
    )
    .await
}

async fn fixture_with_policy(
    label: &str,
    limits: RateLimitConfig,
    allow_local_workspaces: bool,
    request_policy: Arc<dyn HostedRequestPolicy>,
) -> Fixture {
    fixture_with_pool(
        tenant_pool(label, allow_local_workspaces),
        limits,
        request_policy,
    )
    .await
}

async fn fixture_with_pool(
    pool: Arc<HostedRuntimePool>,
    limits: RateLimitConfig,
    request_policy: Arc<dyn HostedRequestPolicy>,
) -> Fixture {
    let authenticator = Arc::new(HostedAuthenticator::default());
    let tenants = Arc::new(TenantRegistry::default());
    let audit = Arc::new(AuditLog::default());
    for tenant in ["tenant-a", "tenant-b"] {
        tenants.insert(TenantContext {
            tenant_id: tenant.to_string(),
            display_name: None,
        });
        authenticator
            .register_static_key(
                &format!("rk_test_{}_writer", tenant.replace('-', "_")),
                PrincipalSeed {
                    tenant_id: tenant.to_string(),
                    principal: PrincipalContext::User {
                        user_id: format!("user-{tenant}"),
                        display_name: None,
                    },
                    role: HostedRole::TenantAdmin,
                    scopes: vec![HostedScope::Read, HostedScope::Write, HostedScope::Admin],
                },
            )
            .unwrap();
    }
    let controller = serve_hosted_gateway(
        pool.clone(),
        HostedGatewayOptions {
            lifecycle: None,
            listen: "127.0.0.1:0".to_string(),
            authenticator: authenticator.clone(),
            tenants,
            audit: audit.clone(),
            limits,
            hooks: Arc::new(roder_app_server::hosted::HookStore::default()),
            hook_delivery: Arc::new(roder_app_server::hosted::HookDeliveryService::new(
                Default::default(),
            )),
            request_policy,
        },
    )
    .await
    .unwrap();
    let url = format!("ws://{}", controller.listen_addr);
    Fixture {
        pool,
        controller,
        authenticator,
        audit,
        url,
    }
}

async fn connect(url: &str, token: &str) -> anyhow::Result<Socket> {
    let mut request = url.into_client_request()?;
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {token}").parse()?);
    let (socket, _) = tokio_tungstenite::connect_async(request).await?;
    Ok(socket)
}

async fn call(socket: &mut Socket, method: &str, params: serde_json::Value) -> JsonRpcResponse {
    let request = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(serde_json::json!(method)),
        method: method.to_string(),
        params: Some(params),
    };
    socket
        .send(Message::Text(
            serde_json::to_string(&request).unwrap().into(),
        ))
        .await
        .unwrap();
    loop {
        let message = tokio::time::timeout(std::time::Duration::from_secs(10), socket.next())
            .await
            .expect("response timeout")
            .expect("socket closed")
            .unwrap();
        if let Message::Text(text) = message {
            let value: serde_json::Value = serde_json::from_str(&text).unwrap();
            // Skip interleaved notifications.
            if value.get("id").is_some_and(|id| !id.is_null()) {
                return serde_json::from_value(value).unwrap();
            }
        }
    }
}

#[path = "hosted_gateway/auth_policy.rs"]
mod auth_policy;

#[path = "hosted_gateway/isolation_and_limits.rs"]
mod isolation_and_limits;

#[path = "hosted_gateway/executor.rs"]
mod hosted_executor;

#[path = "hosted_gateway/ownership.rs"]
mod hosted_ownership;

#[path = "hosted_gateway/routing.rs"]
mod hosted_routing;

#[path = "hosted_gateway/connection_policy.rs"]
mod connection_policy;

#[path = "hosted_gateway/process_loss.rs"]
mod process_loss;

#[path = "hosted_gateway/backpressure.rs"]
mod backpressure;
