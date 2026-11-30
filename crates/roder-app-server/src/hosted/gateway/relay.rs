use std::sync::Arc;

use roder_api::identity::{HostedRequestContext, HostedScope};
use time::OffsetDateTime;
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use crate::AppServer;
use crate::hosted::audit::AuditRecord;
use crate::hosted::runtime_pool::TenantLease;

use super::GatewayState;
use super::outbound::{Disconnect, OutboundMessage, OutboundQueue};

pub(super) async fn acquire_lease_or_relay(
    state: &GatewayState,
    mut websocket: WebSocketStream<TcpStream>,
    context: &HostedRequestContext,
    bearer_token: &str,
    forwarded: bool,
) -> Option<(WebSocketStream<TcpStream>, TenantLease)> {
    match state.pool.lease(&context.tenant.tenant_id).await {
        Ok(lease) => Some((websocket, lease)),
        Err(error) => {
            if let Some(route) =
                error.downcast_ref::<crate::hosted::owner_routing::HostedRuntimeRedirect>()
            {
                let reason = if forwarded {
                    let _ = websocket.close(None).await;
                    Some("owner_route_hop_limit")
                } else if route.tenant_id != context.tenant.tenant_id {
                    let _ = websocket.close(None).await;
                    Some("owner_route_tenant_mismatch")
                } else {
                    match state.pool.admit_owner_relay().await {
                        Ok(_relay) => crate::hosted::owner_routing::relay_to_owner(
                            websocket,
                            route.endpoint,
                            bearer_token,
                            &context.tenant.tenant_id,
                            state.pool.clone(),
                            context.has_scope(HostedScope::Write),
                        )
                        .await
                        .err()
                        .map(|_| "owner_connection_unavailable"),
                        Err(_) => {
                            let _ = websocket.close(None).await;
                            Some("owner_relay_draining")
                        }
                    }
                };
                if let Some(reason) = reason {
                    state.audit.record(AuditRecord {
                        kind: "owner_routing_failed".to_string(),
                        tenant_id: Some(context.tenant.tenant_id.clone()),
                        principal_id: Some(context.principal.id().to_string()),
                        credential_id: context.credential_id.clone(),
                        method: None,
                        reason: Some(reason.to_string()),
                        timestamp: OffsetDateTime::now_utc(),
                    });
                }
                return None;
            }
            let _ = websocket.close(None).await;
            state.audit.record(AuditRecord {
                kind: "runtime_unavailable".to_string(),
                tenant_id: Some(context.tenant.tenant_id.clone()),
                principal_id: Some(context.principal.id().to_string()),
                credential_id: context.credential_id.clone(),
                method: None,
                reason: Some(format!("tenant runtime failed to start: {error}")),
                timestamp: OffsetDateTime::now_utc(),
            });
            None
        }
    }
}

pub(super) fn spawn_notification_forwarder(
    notification_tasks: &mut JoinSet<()>,
    app_server: &Arc<AppServer>,
    outbound_tx: &OutboundQueue,
    executor_id: String,
) {
    let mut notifications = app_server.subscribe_notifications();
    let notification_tx = outbound_tx.clone();
    let executor_server = app_server.clone();
    notification_tasks.spawn(async move {
        loop {
            let notification = match notifications.recv().await {
                Ok(notification) => notification,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    notification_tx.abort(Disconnect::NotificationLag);
                    break;
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            };
            let notification = match executor_server
                .external_tool_executors
                .observe(&executor_id, notification)
                .await
            {
                crate::hosted::external_tools::Delivery::Send(notification) => notification,
                crate::hosted::external_tools::Delivery::Suppress => continue,
                crate::hosted::external_tools::Delivery::Reject(request) => {
                    crate::hosted::executor_gateway::reject_execution(
                        &executor_server,
                        &request,
                        "executor_unavailable",
                    )
                    .await;
                    continue;
                }
            };
            let Ok(text) = serde_json::to_string(&notification) else {
                continue;
            };
            if !notification_tx.send(OutboundMessage::Notification(Message::Text(text.into()))) {
                break;
            }
        }
    });
}
