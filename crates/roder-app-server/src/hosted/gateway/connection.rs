use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::StreamExt;
use roder_api::identity::{AuthorizationDecision, HostedScope};
use roder_protocol::JsonRpcRequest;
use time::OffsetDateTime;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

use crate::hosted::HostedRequestPolicyDecision;
use crate::hosted::audit::AuditRecord;
use crate::hosted::authorization::authorize_method;
use crate::hosted::connection_policy::{redact_bearer, revalidate_connection};

use super::GatewayState;
use super::handshake::{accept_authenticated_websocket, respond_to_health_probe};
use super::outbound::{
    Disconnect, OutboundMessage, OutboundQueue, WRITE_TIMEOUT, disconnected, write_frames,
};
use super::rpc::{denies_local_workspace, handle_hosted_method, hook_event_kind, send_error};

pub(super) async fn serve_connection(state: Arc<GatewayState>, mut stream: TcpStream) {
    if crate::hosted::lifecycle_http::try_handle(&mut stream, state.lifecycle.as_ref()).await {
        return;
    }
    if respond_to_health_probe(&mut stream, &state.pool).await {
        return;
    }
    let Some((mut websocket, authentication)) =
        accept_authenticated_websocket(&state, stream).await
    else {
        return;
    };
    let GatewayState {
        pool,
        authenticator,
        tenants,
        audit,
        limiter,
        hooks,
        hook_delivery,
        request_policy,
        ..
    } = state.as_ref();

    let mut context = authentication.context;
    let bearer_token = authentication.bearer_token;

    context = match revalidate_connection(
        authenticator,
        tenants,
        request_policy.as_ref(),
        &context,
        &bearer_token,
    )
    .await
    {
        Ok(context) => context,
        Err(reason) => {
            audit.record(AuditRecord {
                kind: "auth_revalidation_failed".to_string(),
                tenant_id: Some(context.tenant.tenant_id.clone()),
                principal_id: Some(context.principal.id().to_string()),
                credential_id: context.credential_id.clone(),
                method: None,
                reason: Some(reason),
                timestamp: OffsetDateTime::now_utc(),
            });
            let _ = websocket.close(None).await;
            return;
        }
    };

    let Some((websocket, lease)) = super::relay::acquire_lease_or_relay(
        &state,
        websocket,
        &context,
        &bearer_token,
        authentication.forwarded,
    )
    .await
    else {
        return;
    };
    let app_server = lease.server.clone();
    let mut executor_connection =
        crate::hosted::executor_gateway::ExecutorConnection::new(app_server.clone());

    let (ws_write, mut ws_read) = websocket.split();
    let connection_authorized = Arc::new(AtomicBool::new(true));
    let writer_authorized = connection_authorized.clone();
    let (outbound_tx, outbound_rx, mut connection_disconnect) = OutboundQueue::new();
    let writer_server = app_server.clone();
    let mut writer_tasks = tokio::task::JoinSet::new();
    writer_tasks.spawn(write_frames(
        ws_write,
        outbound_rx,
        outbound_tx.disconnect_signal(),
        move || writer_server.runtime.ensure_execution_authority().is_ok(),
        move || writer_authorized.load(Ordering::Acquire),
    ));

    let mut notification_tasks = tokio::task::JoinSet::new();
    if context.has_scope(HostedScope::Read) {
        super::relay::spawn_notification_forwarder(
            &mut notification_tasks,
            &app_server,
            &outbound_tx,
            executor_connection.id.clone(),
        );
    }

    // Revalidate even when a client is completely idle. Otherwise an expired
    // or revoked socket could keep consuming tenant notifications forever by
    // never sending another request.
    let mut auth_revalidation = tokio::time::interval(
        request_policy
            .revalidation_interval()
            .clamp(Duration::from_secs(1), Duration::from_secs(60)),
    );
    auth_revalidation.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    auth_revalidation.tick().await;

    let mut relay_draining = false;
    'connection: loop {
        if app_server.runtime.ensure_execution_authority().is_err() {
            connection_authorized.store(false, Ordering::Release);
            let _ = outbound_tx.send(OutboundMessage::Control(Message::Close(None)));
            break;
        }
        let message = tokio::select! {
            biased;
            _ = disconnected(&mut connection_disconnect) => break 'connection,
            _ = auth_revalidation.tick() => {
                match revalidate_connection(
                    authenticator,
                    tenants,
                    request_policy.as_ref(),
                    &context,
                    &bearer_token,
                ).await {
                    Ok(revalidated) => context = revalidated,
                    Err(reason) => {
                        audit.record(AuditRecord {
                            kind: "auth_revalidation_failed".to_string(),
                            tenant_id: Some(context.tenant.tenant_id.clone()),
                            principal_id: Some(context.principal.id().to_string()),
                            credential_id: context.credential_id.clone(),
                            method: None,
                            reason: Some(reason.clone()),
                            timestamp: OffsetDateTime::now_utc(),
                        });
                        // Mark the connection invalid before aborting the
                        // producer. The writer drops any notification already
                        // queued ahead of the terminal error and close frame.
                        connection_authorized.store(false, Ordering::Release);
                        executor_connection.revoke("authorization_revoked").await;
                        notification_tasks.abort_all();
                        send_error(
                            &outbound_tx,
                            serde_json::Value::Null,
                            -32013,
                            &format!("authentication no longer valid: {reason}"),
                        );
                        let _ = outbound_tx
                            .send(OutboundMessage::Control(Message::Close(None)));
                        break 'connection;
                    }
                }
                if relay_draining {
                    // Registered once by the retiring relay; internal idle
                    // checks must not consume the user's request-rate budget.
                    let _ = pool.release_idle_tenant(&context.tenant.tenant_id).await;
                }
                continue;
            }
            message = ws_read.next() => match message {
                Some(Ok(message)) => message,
                _ => break 'connection,
            },
        };
        if app_server.runtime.ensure_execution_authority().is_err() {
            connection_authorized.store(false, Ordering::Release);
            let _ = outbound_tx.send(OutboundMessage::Control(Message::Close(None)));
            break;
        }
        let text = match message {
            Message::Text(text) => text.to_string(),
            Message::Close(_) => break 'connection,
            _ => continue,
        };
        if text.len() > limiter.max_request_bytes() {
            send_error(
                &outbound_tx,
                serde_json::Value::Null,
                -32600,
                "request too large",
            );
            continue;
        }
        let Ok(request) = serde_json::from_str::<JsonRpcRequest>(&text) else {
            send_error(&outbound_tx, serde_json::Value::Null, -32700, "parse error");
            continue;
        };
        let id = request.id.clone().unwrap_or(serde_json::Value::Null);
        let requested_method = request.method.clone();

        // A valid handshake does not grant an unbounded session: external
        // JWT/session verifiers, expiring service-account keys, and revoked
        // service-account keys are checked again before every dispatch.
        context = match revalidate_connection(
            authenticator,
            tenants,
            request_policy.as_ref(),
            &context,
            &bearer_token,
        )
        .await
        {
            Ok(revalidated) => revalidated,
            Err(reason) => {
                audit.record(AuditRecord {
                    kind: "auth_revalidation_failed".to_string(),
                    tenant_id: Some(context.tenant.tenant_id.clone()),
                    principal_id: Some(context.principal.id().to_string()),
                    credential_id: context.credential_id.clone(),
                    method: Some(requested_method),
                    reason: Some(reason.clone()),
                    timestamp: OffsetDateTime::now_utc(),
                });
                // Prevent queued tenant events from racing ahead of the
                // terminal auth error once this failure is known.
                connection_authorized.store(false, Ordering::Release);
                executor_connection.revoke("authorization_revoked").await;
                notification_tasks.abort_all();
                send_error(
                    &outbound_tx,
                    id,
                    -32013,
                    &format!("authentication no longer valid: {reason}"),
                );
                let _ = outbound_tx.send(OutboundMessage::Control(Message::Close(None)));
                break 'connection;
            }
        };

        if !limiter.check(
            &context.tenant.tenant_id,
            context.principal.id(),
            OffsetDateTime::now_utc(),
        ) {
            audit.record(AuditRecord {
                kind: "rate_limited".to_string(),
                tenant_id: Some(context.tenant.tenant_id.clone()),
                principal_id: Some(context.principal.id().to_string()),
                credential_id: context.credential_id.clone(),
                method: Some(request.method.clone()),
                reason: None,
                timestamp: OffsetDateTime::now_utc(),
            });
            send_error(&outbound_tx, id, -32011, "rate limit exceeded");
            continue;
        }

        let request = match request_policy.evaluate(&context, &bearer_token, request) {
            HostedRequestPolicyDecision::Allow(request) => request,
            HostedRequestPolicyDecision::Deny { reason } => {
                let safe_reason = redact_bearer(&reason, &bearer_token);
                audit.record(AuditRecord {
                    kind: "request_policy_denied".to_string(),
                    tenant_id: Some(context.tenant.tenant_id.clone()),
                    principal_id: Some(context.principal.id().to_string()),
                    credential_id: context.credential_id.clone(),
                    method: Some(requested_method),
                    reason: Some(safe_reason.clone()),
                    timestamp: OffsetDateTime::now_utc(),
                });
                send_error(
                    &outbound_tx,
                    id,
                    -32012,
                    &format!("forbidden: {safe_reason}"),
                );
                continue;
            }
        };

        if let AuthorizationDecision::Deny { reason } = authorize_method(&context, &request.method)
        {
            audit.record(AuditRecord {
                kind: "method_denied".to_string(),
                tenant_id: Some(context.tenant.tenant_id.clone()),
                principal_id: Some(context.principal.id().to_string()),
                credential_id: context.credential_id.clone(),
                method: Some(request.method.clone()),
                reason: Some(reason.clone()),
                timestamp: OffsetDateTime::now_utc(),
            });
            send_error(&outbound_tx, id, -32012, &format!("forbidden: {reason}"));
            continue;
        }

        // Hosted workspace policy: tenants must not execute against
        // arbitrary host paths unless the profile opted into local
        // workspaces (test/single-box profiles only).
        if !pool.profile().allow_local_workspaces && denies_local_workspace(&request) {
            audit.record(AuditRecord {
                kind: "method_denied".to_string(),
                tenant_id: Some(context.tenant.tenant_id.clone()),
                principal_id: Some(context.principal.id().to_string()),
                credential_id: context.credential_id.clone(),
                method: Some(request.method.clone()),
                reason: Some("local_workspace_disabled".to_string()),
                timestamp: OffsetDateTime::now_utc(),
            });
            send_error(
                &outbound_tx,
                id,
                -32012,
                "forbidden: local_workspace_disabled (hosted execution requires a configured \
                 runner destination)",
            );
            continue;
        }

        if request.method == "hosted/owner/drain" {
            if !authentication.forwarded {
                send_error(
                    &outbound_tx,
                    id,
                    -32012,
                    "owner drain requires an authenticated relay",
                );
            } else if let Some(draining) = request
                .params
                .as_ref()
                .and_then(|params| params.get("draining"))
                .and_then(serde_json::Value::as_bool)
            {
                relay_draining = draining;
                let response =
                    serde_json::json!({"jsonrpc":"2.0","id":id,"result":{"draining":draining}});
                let _ = outbound_tx.send(OutboundMessage::Control(Message::Text(
                    response.to_string().into(),
                )));
            } else {
                send_error(&outbound_tx, id, -32602, "draining must be a boolean");
            }
            continue;
        }

        let _request_admission = match pool
            .admit_request(&context.tenant.tenant_id, &request.method)
            .await
        {
            Ok(admission) => admission,
            Err(_) => {
                send_error(
                    &outbound_tx,
                    id,
                    -32015,
                    "hosted replica is draining; request was not dispatched",
                );
                continue;
            }
        };
        if outbound_tx.is_aborted() {
            break;
        }
        let binds_executor = request.method == "tools/bind_executor";
        let executor_id = executor_connection.id.clone();
        let dispatch = async {
            if let Some(response) =
                crate::hosted::executor_gateway::dispatch(&app_server, &executor_id, &request).await
            {
                response
            } else if request.method.starts_with("hosted/") {
                handle_hosted_method(&context, authenticator, tenants, audit, hooks, request)
            } else {
                let method = request.method.clone();
                let response = app_server.handle_request(request).await;
                // Dispatch matching tenant hooks for lifecycle events
                // (fire-and-forget; failures are bounded by the delivery
                // service and recorded as redacted delivery records).
                if response.error.is_none()
                    && let Some(event_kind) = hook_event_kind(&method)
                {
                    let thread_id = response
                        .result
                        .as_ref()
                        .and_then(|result| result.get("thread"))
                        .and_then(|thread| thread.get("id"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string);
                    let payload = serde_json::json!({
                        "kind": event_kind,
                        "tenantId": context.tenant.tenant_id,
                        "threadId": thread_id,
                    });
                    for hook in hooks.matching(&context.tenant.tenant_id, event_kind) {
                        let delivery = hook_delivery.clone();
                        let payload = payload.clone();
                        let kind = event_kind.to_string();
                        tokio::spawn(async move {
                            let _ = delivery.deliver(&hook, &kind, &payload).await;
                        });
                    }
                }
                response
            }
        };
        tokio::pin!(dispatch);
        let response = tokio::select! {
            biased;
            response = &mut dispatch => response,
            _ = disconnected(&mut connection_disconnect) => {
                // Release the socket before waiting for admitted work to finish.
                // Keep the request admission guard until dispatch completes.
                drop(ws_read);
                notification_tasks.shutdown().await;
                writer_tasks.shutdown().await;
                let reason = *connection_disconnect.borrow();
                if binds_executor {
                    // Revoke after the only dispatch that can create a binding.
                    (&mut dispatch).await;
                    disconnect_executor(&mut executor_connection, reason).await;
                } else {
                    tokio::join!(disconnect_executor(&mut executor_connection, reason), &mut dispatch);
                }
                return;
            }
        };
        if let Ok(text) = serde_json::to_string(&response) {
            let _ = outbound_tx.send(OutboundMessage::Control(Message::Text(text.into())));
        }
    }
    drop(ws_read);
    // Stop producing notifications before draining any terminal response.
    notification_tasks.shutdown().await;
    drop(outbound_tx);
    let disconnect_reason = *connection_disconnect.borrow();
    tokio::join!(
        disconnect_executor(&mut executor_connection, disconnect_reason),
        async {
            if tokio::time::timeout(WRITE_TIMEOUT, writer_tasks.join_next())
                .await
                .is_err()
            {
                writer_tasks.shutdown().await;
            }
        }
    );
    drop(lease);
}

async fn disconnect_executor(
    executor: &mut crate::hosted::executor_gateway::ExecutorConnection,
    reason: Option<Disconnect>,
) {
    match reason {
        Some(Disconnect::Overflow) => executor.disconnect_uncertain("outbound_backpressure").await,
        Some(Disconnect::NotificationLag) => {
            executor.disconnect_uncertain("notification_lag").await
        }
        _ => executor.close().await,
    }
}
