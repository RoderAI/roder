use std::sync::{Arc, Mutex};

use roder_api::identity::HostedRequestContext;
use time::OffsetDateTime;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode};

use crate::hosted::audit::AuditRecord;
use crate::hosted::connection_policy::redact_bearer;
use crate::hosted::owner_routing;
use crate::hosted::runtime_pool::HostedRuntimePool;
use crate::remote::REMOTE_PROTOCOL;

use super::GatewayState;

#[derive(Clone)]
pub(super) struct AuthenticatedConnection {
    pub(super) context: HostedRequestContext,
    pub(super) bearer_token: String,
    pub(super) forwarded: bool,
}

pub(super) async fn accept_authenticated_websocket(
    state: &GatewayState,
    stream: TcpStream,
) -> Option<(WebSocketStream<TcpStream>, AuthenticatedConnection)> {
    let authentication: Arc<Mutex<Option<AuthenticatedConnection>>> = Arc::default();
    let callback_authentication = authentication.clone();
    let callback_audit = state.audit.clone();
    let callback_authenticator = state.authenticator.clone();
    let callback_tenants = state.tenants.clone();
    #[allow(clippy::result_large_err)]
    let callback = move |request: &Request,
                         mut response: Response|
          -> Result<Response, ErrorResponse> {
        let deny = |reason: &str| {
            callback_audit.record(AuditRecord {
                kind: "auth_failed".to_string(),
                tenant_id: None,
                principal_id: None,
                credential_id: None,
                method: None,
                reason: Some(reason.to_string()),
                timestamp: OffsetDateTime::now_utc(),
            });
            let mut error = ErrorResponse::new(Some(reason.to_string()));
            *error.status_mut() = StatusCode::UNAUTHORIZED;
            error
        };
        if request
            .uri()
            .query()
            .is_some_and(|query| query.to_ascii_lowercase().contains("token"))
        {
            return Err(deny("credentials_in_query"));
        }
        let Some(bearer) = bearer_from_request(request) else {
            return Err(deny("missing_credential"));
        };
        if bearer.source == BearerSource::Subprotocol && !request_supports_remote_protocol(request)
        {
            return Err(deny("missing_remote_subprotocol"));
        }
        match callback_authenticator.authenticate(
            bearer.token,
            &callback_tenants,
            OffsetDateTime::now_utc(),
        ) {
            Ok(mut resolved) => {
                if request
                    .headers()
                    .contains_key(owner_routing::OWNER_HOP_HEADER)
                {
                    let expected = owner_routing::tenant_digest(&resolved.tenant.tenant_id);
                    if request
                        .headers()
                        .get(owner_routing::OWNER_TENANT_HEADER)
                        .and_then(|value| value.to_str().ok())
                        != Some(expected.as_str())
                    {
                        return Err(deny("owner_tenant_mismatch"));
                    }
                }
                resolved.credential_id = resolved
                    .credential_id
                    .map(|id| redact_bearer(&id, bearer.token));
                callback_audit.record(AuditRecord {
                    kind: "auth_ok".to_string(),
                    tenant_id: Some(resolved.tenant.tenant_id.clone()),
                    principal_id: Some(resolved.principal.id().to_string()),
                    credential_id: resolved.credential_id.clone(),
                    method: None,
                    reason: None,
                    timestamp: OffsetDateTime::now_utc(),
                });
                *callback_authentication.lock().unwrap() = Some(AuthenticatedConnection {
                    context: resolved,
                    bearer_token: bearer.token.to_string(),
                    forwarded: request
                        .headers()
                        .contains_key(owner_routing::OWNER_HOP_HEADER),
                });
                if request_supports_remote_protocol(request) {
                    response.headers_mut().insert(
                        "Sec-WebSocket-Protocol",
                        HeaderValue::from_static(REMOTE_PROTOCOL),
                    );
                }
                Ok(response)
            }
            Err(error) => Err(deny(&error.to_string().replace(' ', "_"))),
        }
    };

    let websocket = tokio_tungstenite::accept_hdr_async(stream, callback)
        .await
        .ok()?;
    let auth = authentication.lock().unwrap().clone()?;
    Some((websocket, auth))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BearerSource {
    Authorization,
    Subprotocol,
}

#[derive(Debug, Clone, Copy)]
struct BearerCredential<'a> {
    token: &'a str,
    source: BearerSource,
}

fn bearer_from_request(request: &Request) -> Option<BearerCredential<'_>> {
    request
        .headers()
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|token| !token.is_empty())
        .map(|token| BearerCredential {
            token,
            source: BearerSource::Authorization,
        })
        .or_else(|| {
            request
                .headers()
                .get("sec-websocket-protocol")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| {
                    value.split(',').map(str::trim).find_map(|part| {
                        part.strip_prefix("bearer.")
                            .filter(|token| !token.is_empty())
                            .map(|token| BearerCredential {
                                token,
                                source: BearerSource::Subprotocol,
                            })
                    })
                })
        })
}

fn request_supports_remote_protocol(request: &Request) -> bool {
    request
        .headers()
        .get("sec-websocket-protocol")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .map(str::trim)
                .any(|part| part == REMOTE_PROTOCOL)
        })
}

pub(super) async fn respond_to_health_probe(
    stream: &mut tokio::net::TcpStream,
    pool: &HostedRuntimePool,
) -> bool {
    let mut buffer = [0_u8; 512];
    let Ok(bytes_read) = stream.peek(&mut buffer).await else {
        return false;
    };
    if !is_health_probe(&buffer[..bytes_read]) {
        return false;
    }
    let response: &[u8] = if pool.is_draining() && buffer[..bytes_read].starts_with(b"GET /readyz ")
    {
        b"HTTP/1.1 503 Service Unavailable\r\ncontent-type: text/plain\r\ncontent-length: 9\r\nconnection: close\r\n\r\ndraining\n"
    } else {
        b"HTTP/1.1 200 OK\r\ncontent-type: text/plain\r\ncontent-length: 3\r\nconnection: close\r\n\r\nok\n"
    };
    let _ = stream.write_all(response).await;
    true
}

fn is_health_probe(buffer: &[u8]) -> bool {
    buffer.starts_with(b"GET /readyz HTTP/1.1\r\n")
        || buffer.starts_with(b"GET /readyz HTTP/1.0\r\n")
        || buffer.starts_with(b"GET /healthz HTTP/1.1\r\n")
        || buffer.starts_with(b"GET /healthz HTTP/1.0\r\n")
}
