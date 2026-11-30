//! Hosted multi-tenant WebSocket gateway.
//!
//! Every connection authenticates with a bearer credential in the
//! `Authorization` header or browser-compatible WebSocket subprotocol at
//! handshake time (query-string credentials are always rejected) and resolves
//! to a `HostedRequestContext` before any JSON-RPC dispatch. The credential is
//! revalidated before every parsed request so expiry, revocation, and external
//! verifier decisions take effect on already-open sockets. Per request the
//! gateway then enforces, in order: frame size, rate limit, deployment policy,
//! method authorization, and hosted workspace policy; only then does the
//! tenant's app-server see the request.

mod connection;
mod handshake;
mod outbound;
mod relay;
mod rpc;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::sync::oneshot;

use super::HostedRequestPolicy;
use super::audit::AuditLog;
use super::auth::HostedAuthenticator;
use super::hook_delivery::HookDeliveryService;
use super::hooks::HookStore;
use super::rate_limit::{RateLimitConfig, RateLimiter};
use super::runtime_pool::HostedRuntimePool;
use super::tenant::TenantRegistry;

pub struct HostedGatewayOptions {
    pub listen: String,
    pub lifecycle: Option<Arc<dyn super::HostedLifecycleHandler>>,
    pub authenticator: Arc<HostedAuthenticator>,
    pub tenants: Arc<TenantRegistry>,
    pub audit: Arc<AuditLog>,
    pub limits: RateLimitConfig,
    pub hooks: Arc<HookStore>,
    pub hook_delivery: Arc<HookDeliveryService>,
    pub request_policy: Arc<dyn HostedRequestPolicy>,
}

pub(super) struct GatewayState {
    pub(super) lifecycle: Option<Arc<dyn super::HostedLifecycleHandler>>,
    pub(super) pool: Arc<HostedRuntimePool>,
    pub(super) authenticator: Arc<HostedAuthenticator>,
    pub(super) tenants: Arc<TenantRegistry>,
    pub(super) audit: Arc<AuditLog>,
    pub(super) limiter: Arc<RateLimiter>,
    pub(super) hooks: Arc<HookStore>,
    pub(super) hook_delivery: Arc<HookDeliveryService>,
    pub(super) request_policy: Arc<dyn HostedRequestPolicy>,
}

pub struct HostedGatewayController {
    pub listen_addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl HostedGatewayController {
    pub async fn stop(mut self) -> anyhow::Result<()> {
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        self.task.await??;
        Ok(())
    }
}

pub async fn serve_hosted_gateway(
    pool: Arc<HostedRuntimePool>,
    options: HostedGatewayOptions,
) -> anyhow::Result<HostedGatewayController> {
    let listener = TcpListener::bind(&options.listen).await?;
    let listen_addr = listener.local_addr()?;
    let state = Arc::new(GatewayState {
        lifecycle: options.lifecycle,
        pool: pool.clone(),
        authenticator: options.authenticator,
        tenants: options.tenants,
        audit: options.audit,
        limiter: Arc::new(RateLimiter::new(options.limits)),
        hooks: options.hooks,
        hook_delivery: options.hook_delivery,
        request_policy: options.request_policy,
    });
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();

    let task = tokio::spawn(async move {
        let mut connections = tokio::task::JoinSet::new();
        let mut idle_eviction =
            tokio::time::interval(idle_eviction_interval(pool.profile().idle_ttl));
        idle_eviction.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        idle_eviction.tick().await;
        loop {
            let accepted = tokio::select! {
                biased;
                _ = &mut shutdown_rx => break,
                _ = idle_eviction.tick() => {
                    pool.evict_idle().await;
                    continue;
                }
                accepted = listener.accept() => accepted,
            };
            let Ok((stream, _peer)) = accepted else {
                break;
            };
            let state = state.clone();
            connections.spawn(async move {
                connection::serve_connection(state, stream).await;
            });
        }
        connections.abort_all();
        while connections.join_next().await.is_some() {}
        pool.drain_on_shutdown().await
    });

    Ok(HostedGatewayController {
        listen_addr,
        shutdown: Some(shutdown_tx),
        task,
    })
}

const MIN_IDLE_EVICTION_INTERVAL: Duration = Duration::from_millis(50);
const MAX_IDLE_EVICTION_INTERVAL: Duration = Duration::from_secs(60);

/// Scans often enough to make the configured TTL meaningful while bounding
/// both zero-TTL spin loops and work done by long-lived hosted gateways.
fn idle_eviction_interval(idle_ttl: Duration) -> Duration {
    (idle_ttl / 2).clamp(MIN_IDLE_EVICTION_INTERVAL, MAX_IDLE_EVICTION_INTERVAL)
}
