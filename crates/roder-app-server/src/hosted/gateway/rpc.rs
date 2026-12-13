use roder_api::identity::{HostedRequestContext, HostedRole, HostedScope};
use roder_protocol::{JsonRpcError, JsonRpcRequest, JsonRpcResponse};
use time::OffsetDateTime;
use tokio_tungstenite::tungstenite::Message;

use crate::hosted::audit::{AuditLog, AuditRecord};
use crate::hosted::auth::{HostedAuthenticator, PrincipalSeed};
use crate::hosted::hooks::HookStore;
use crate::hosted::tenant::TenantRegistry;

use super::outbound::{OutboundMessage, OutboundQueue};

pub(super) fn denies_local_workspace(request: &JsonRpcRequest) -> bool {
    match request.method.as_str() {
        "workspace/create" | "thread/move" => true,
        "thread/start" => request
            .params
            .as_ref()
            .and_then(|params| params.get("cwd"))
            .is_some_and(|cwd| !cwd.is_null()),
        _ => false,
    }
}

pub(super) fn send_error(
    outbound: &OutboundQueue,
    id: serde_json::Value,
    code: i32,
    message: &str,
) {
    let response = JsonRpcResponse {
        jsonrpc: "2.0".to_string(),
        id: Some(id),
        result: None,
        error: Some(JsonRpcError {
            code,
            message: message.to_string(),
            data: None,
        }),
    };
    if let Ok(text) = serde_json::to_string(&response) {
        let _ = outbound.send(OutboundMessage::Control(Message::Text(text.into())));
    }
}

/// Lifecycle methods that fan out to tenant hooks.
pub(super) fn hook_event_kind(method: &str) -> Option<&'static str> {
    match method {
        "thread/start" | "thread/fork" | "thread/branch" => Some("thread.started"),
        "turn/start" => Some("turn.started"),
        _ => None,
    }
}

/// `hosted/*` administration handled in the gateway.
pub(super) fn handle_hosted_method(
    context: &HostedRequestContext,
    authenticator: &HostedAuthenticator,
    tenants: &TenantRegistry,
    audit: &AuditLog,
    hooks: &HookStore,
    request: JsonRpcRequest,
) -> JsonRpcResponse {
    let id = request.id.clone().unwrap_or(serde_json::Value::Null);
    let ok = |result: serde_json::Value| JsonRpcResponse {
        jsonrpc: "2.0".to_string(),
        id: Some(id.clone()),
        result: Some(result),
        error: None,
    };
    match request.method.as_str() {
        "hosted/whoami" => ok(serde_json::json!({
            "tenant": context.tenant,
            "principal": context.principal,
            "role": context.role,
            "scopes": context.scopes,
        })),
        "hosted/tenants/list" => ok(serde_json::json!({ "tenants": tenants.list() })),
        "hosted/service_accounts/create" => {
            let display_name = request
                .params
                .as_ref()
                .and_then(|params| params.get("displayName"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("service-account")
                .to_string();
            let key = authenticator.mint_service_account_key(
                PrincipalSeed {
                    tenant_id: context.tenant.tenant_id.clone(),
                    principal: roder_api::identity::PrincipalContext::ServiceAccount {
                        service_account_id: format!("sa-{}", uuid::Uuid::new_v4().simple()),
                        display_name: Some(display_name),
                    },
                    role: HostedRole::Member,
                    scopes: vec![HostedScope::Read, HostedScope::Write],
                },
                None,
            );
            audit.record(AuditRecord {
                kind: "service_account_created".to_string(),
                tenant_id: Some(context.tenant.tenant_id.clone()),
                principal_id: Some(context.principal.id().to_string()),
                credential_id: Some(format!("sa:{}", key.key_id)),
                method: Some(request.method.clone()),
                reason: None,
                timestamp: OffsetDateTime::now_utc(),
            });
            // The token is returned exactly once; only its hash is stored.
            ok(serde_json::json!({ "keyId": key.key_id, "token": key.token }))
        }
        "hosted/service_accounts/revoke" => {
            let key_id = request
                .params
                .as_ref()
                .and_then(|params| params.get("keyId"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let revoked = authenticator.revoke_service_account_key(&key_id);
            if revoked {
                audit.record(AuditRecord {
                    kind: "service_account_revoked".to_string(),
                    tenant_id: Some(context.tenant.tenant_id.clone()),
                    principal_id: Some(context.principal.id().to_string()),
                    credential_id: Some(format!("sa:{key_id}")),
                    method: Some(request.method.clone()),
                    reason: None,
                    timestamp: OffsetDateTime::now_utc(),
                });
            }
            ok(serde_json::json!({ "revoked": revoked }))
        }
        "hosted/audit/list" => {
            let records = audit.for_tenant(&context.tenant.tenant_id);
            ok(serde_json::json!({ "records": records }))
        }
        "hosted/hooks/create" => {
            let Some(definition) = request
                .params
                .as_ref()
                .and_then(|params| params.get("hook"))
                .cloned()
                .and_then(|hook| serde_json::from_value(hook).ok())
            else {
                return error_response(id, -32602, "params.hook must be a hook definition");
            };
            match hooks.create(&context.tenant.tenant_id, definition) {
                Ok(created) => {
                    audit.record(AuditRecord {
                        kind: "hook_change".to_string(),
                        tenant_id: Some(context.tenant.tenant_id.clone()),
                        principal_id: Some(context.principal.id().to_string()),
                        credential_id: context.credential_id.clone(),
                        method: Some(request.method.clone()),
                        reason: Some(format!("created {}", created.id)),
                        timestamp: OffsetDateTime::now_utc(),
                    });
                    ok(serde_json::json!({ "hook": created }))
                }
                Err(error) => error_response(id, -32602, &error.to_string()),
            }
        }
        "hosted/hooks/list" => ok(serde_json::json!({
            "hooks": hooks.list(&context.tenant.tenant_id),
        })),
        "hosted/hooks/delete" => {
            let hook_id = request
                .params
                .as_ref()
                .and_then(|params| params.get("hookId"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            let deleted = hooks.delete(&context.tenant.tenant_id, &hook_id);
            if deleted {
                audit.record(AuditRecord {
                    kind: "hook_change".to_string(),
                    tenant_id: Some(context.tenant.tenant_id.clone()),
                    principal_id: Some(context.principal.id().to_string()),
                    credential_id: context.credential_id.clone(),
                    method: Some(request.method.clone()),
                    reason: Some(format!("deleted {hook_id}")),
                    timestamp: OffsetDateTime::now_utc(),
                });
            }
            ok(serde_json::json!({ "deleted": deleted }))
        }
        other => error_response(
            id,
            -32601,
            &format!("hosted method {other} is not implemented yet"),
        ),
    }
}

fn error_response(id: serde_json::Value, code: i32, message: &str) -> JsonRpcResponse {
    JsonRpcResponse {
        jsonrpc: "2.0".to_string(),
        id: Some(id),
        result: None,
        error: Some(JsonRpcError {
            code,
            message: message.to_string(),
            data: None,
        }),
    }
}
