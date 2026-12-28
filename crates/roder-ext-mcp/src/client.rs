use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use anyhow::Context;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::config::McpServerConfig;
use crate::oauth::OauthSession;
use crate::tool_pages::ToolPages;

pub const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

/// Tool metadata returned by `tools/list`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct McpToolDescriptor {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "inputSchema", default)]
    pub input_schema: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotations: Option<McpToolAnnotations>,
}

/// Server-provided hints, never an authorization or trust decision.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct McpToolAnnotations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

/// Result of one `tools/call`.
#[derive(Debug, Clone)]
pub struct McpToolOutcome {
    pub text: String,
    pub data: serde_json::Value,
    pub is_error: bool,
    /// The first image in the result, as a `data:` URL.
    pub image_url: Option<String>,
}

impl McpToolOutcome {
    /// Reads an MCP `CallToolResult`.
    pub(crate) fn from_result(result: &serde_json::Value) -> Self {
        let image_url = result["content"].as_array().and_then(|content| {
            content.iter().find_map(|item| {
                (item["type"] == "image").then_some(())?;
                let mime = item["mimeType"].as_str()?;
                let data = item["data"].as_str().filter(|data| !data.is_empty())?;
                Some(format!("data:{mime};base64,{data}"))
            })
        });
        Self {
            text: render_content_text(result),
            data: result["structuredContent"].clone(),
            is_error: result["isError"].as_bool().unwrap_or(false),
            image_url,
        }
    }
}

/// The server refused the request because it needs a (new) sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpAuthRequired {
    pub server: String,
    /// The server's `WWW-Authenticate` header, which can say where to sign in.
    pub challenge: Option<String>,
}

impl std::fmt::Display for McpAuthRequired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "MCP server {} needs a sign-in: the user can sign in from /mcp or with `roder mcp login {}`",
            self.server, self.server
        )
    }
}

impl std::error::Error for McpAuthRequired {}

/// Minimal MCP client over streamable HTTP (stateless-friendly).
///
/// Performs the `initialize` handshake lazily before the first request,
/// tracks the optional `Mcp-Session-Id` header, and accepts both
/// `application/json` and single-message `text/event-stream` responses.
#[derive(Debug, Clone)]
pub struct McpHttpClient {
    config: Arc<McpServerConfig>,
    http: reqwest::Client,
    next_id: Arc<AtomicI64>,
    session: Arc<Mutex<Option<Arc<InitializedSession>>>>,
    oauth: Option<Arc<OauthSession>>,
}

#[derive(Debug)]
struct InitializedSession {
    session_id: Option<String>,
}

impl McpHttpClient {
    pub fn new(config: McpServerConfig) -> anyhow::Result<Self> {
        let http = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .context("build MCP HTTP client")?;
        Ok(Self {
            config: Arc::new(config),
            http,
            next_id: Arc::new(AtomicI64::new(1)),
            session: Arc::new(Mutex::new(None)),
            oauth: None,
        })
    }

    /// Signs requests with the user's stored login for this server, unless the
    /// config already sets a credential.
    pub fn with_oauth(mut self, oauth: Arc<OauthSession>) -> Self {
        self.oauth = Some(oauth);
        self
    }

    pub(crate) fn oauth(&self) -> Option<&OauthSession> {
        self.oauth.as_deref()
    }

    pub fn config(&self) -> &McpServerConfig {
        &self.config
    }

    /// Returns a clone that authenticates with `token` instead of the
    /// configured/env credential. A fresh session is used so the `initialize`
    /// handshake runs under the override identity (the Vex MCP endpoint is
    /// stateless, so re-initializing per scoped call is cheap and correct).
    pub fn with_auth_token_override(&self, token: String) -> Self {
        let mut config = (*self.config).clone();
        config.auth_token = Some(token);
        config.auth_token_file = None;
        Self {
            config: Arc::new(config),
            http: self.http.clone(),
            next_id: Arc::new(AtomicI64::new(1)),
            session: Arc::new(Mutex::new(None)),
            oauth: None,
        }
    }

    pub async fn list_tools(&self) -> anyhow::Result<Vec<McpToolDescriptor>> {
        let mut pages = ToolPages::default();
        let mut params = serde_json::json!({});
        loop {
            let result = self
                .request("tools/list", params)
                .await
                .with_context(|| format!("tools/list against MCP server {}", self.config.name))?;
            match pages.add(result)? {
                Some(next) => params = next,
                None => break,
            }
        }
        Ok(pages
            .into_tools()
            .into_iter()
            .filter(|tool| self.config.tool_enabled(&tool.name))
            .collect())
    }

    pub async fn call_tool(
        &self,
        name: &str,
        arguments: serde_json::Value,
    ) -> anyhow::Result<McpToolOutcome> {
        let params = serde_json::json!({ "name": name, "arguments": arguments });
        let result = self.request("tools/call", params).await.with_context(|| {
            format!("tools/call {name} against MCP server {}", self.config.name)
        })?;

        Ok(McpToolOutcome::from_result(&result))
    }

    /// Release a stateful HTTP MCP session. Stateless and non-deletable servers need no cleanup.
    pub async fn shutdown(&self) -> anyhow::Result<()> {
        let mut session = self.session.lock().await;
        let Some(id) = session
            .as_ref()
            .and_then(|current| current.session_id.as_deref())
        else {
            return Ok(());
        };
        let mut request = self
            .http
            .delete(&self.config.url)
            .timeout(std::time::Duration::from_secs(3))
            .header("Mcp-Session-Id", id)
            .header("MCP-Protocol-Version", MCP_PROTOCOL_VERSION);
        if let Some(token) = self.token().await? {
            request = request.bearer_auth(token);
        }
        for (name, value) in &self.config.headers {
            request = request.header(name, value);
        }
        let response = request.send().await?;
        if response.status() != StatusCode::NOT_FOUND
            && response.status() != StatusCode::METHOD_NOT_ALLOWED
        {
            response.error_for_status()?;
        }
        *session = None;
        Ok(())
    }

    /// Sends one JSON-RPC request, running the `initialize` handshake first
    /// if this client has not initialized its session yet.
    async fn request(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value> {
        let session = self.ensure_initialized().await?;
        let body = self.rpc_body(method, params);
        let response = self.post(&body, session.session_id.as_deref()).await?;

        if response.status() == StatusCode::NOT_FOUND && session.session_id.is_some() {
            let mut current = self.session.lock().await;
            // The server can reuse an ID when it creates a fresh session.
            if current
                .as_ref()
                .is_some_and(|value| Arc::ptr_eq(value, &session))
            {
                *current = None;
            }
            // The caller owns any retry decision. A tool can have already acted.
            return Err(self.expired_session_error());
        }

        let response = self.check_status(response).await?;
        let message = parse_rpc_response(response).await?;
        rpc_result(message)
    }

    async fn ensure_initialized(&self) -> anyhow::Result<Arc<InitializedSession>> {
        let mut session = self.session.lock().await;
        if let Some(current) = session.as_ref() {
            return Ok(current.clone());
        }

        let params = serde_json::json!({
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "capabilities": {},
            "clientInfo": { "name": "roder-ext-mcp", "version": env!("CARGO_PKG_VERSION") }
        });
        let body = self.rpc_body("initialize", params);
        let response = self.check_status(self.post(&body, None).await?).await?;
        let session_id = header_string(&response, "mcp-session-id");
        let message = parse_rpc_response(response).await?;
        rpc_result(message)?;

        let initialized = serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        });
        // Some servers reject the notification. Preserve best-effort delivery
        // but never publish a session the server has already reported expired.
        let notified = self.post(&initialized, session_id.as_deref()).await;
        if session_id.is_some()
            && notified.is_ok_and(|response| response.status() == StatusCode::NOT_FOUND)
        {
            return Err(self.expired_session_error());
        }

        let initialized = Arc::new(InitializedSession { session_id });
        *session = Some(initialized.clone());
        Ok(initialized)
    }

    fn expired_session_error(&self) -> anyhow::Error {
        anyhow::anyhow!(
            "MCP server {} returned HTTP 404: session expired",
            self.config.name
        )
    }

    fn rpc_body(&self, method: &str, params: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": self.next_id.fetch_add(1, Ordering::Relaxed),
            "method": method,
            "params": params
        })
    }

    async fn post(
        &self,
        body: &serde_json::Value,
        session_id: Option<&str>,
    ) -> anyhow::Result<reqwest::Response> {
        let token = self.token().await?;
        let response = self.post_once(body, session_id, token.as_deref()).await?;
        // A 401 means the server did not act, so one retry is safe.
        if response.status() == StatusCode::UNAUTHORIZED
            && let (Some(oauth), Some(token)) = (self.active_oauth(), token)
            && let Some(renewed) = oauth.renew(&token).await?
        {
            let response = self.post_once(body, session_id, Some(&renewed)).await?;
            if response.status() == StatusCode::UNAUTHORIZED {
                oauth.mark_rejected();
            }
            return Ok(response);
        }
        Ok(response)
    }

    /// The stored login, when no configured credential takes its place.
    fn active_oauth(&self) -> Option<&OauthSession> {
        self.oauth()
            .filter(|_| self.config.resolve_auth_token().is_none())
    }

    async fn token(&self) -> anyhow::Result<Option<String>> {
        if let Some(token) = self.config.resolve_auth_token() {
            return Ok(Some(token));
        }
        match &self.oauth {
            Some(oauth) => oauth.access_token().await,
            None => Ok(None),
        }
    }

    async fn post_once(
        &self,
        body: &serde_json::Value,
        session_id: Option<&str>,
        token: Option<&str>,
    ) -> anyhow::Result<reqwest::Response> {
        let mut request = self
            .http
            .post(&self.config.url)
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", MCP_PROTOCOL_VERSION)
            .json(body);
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        if let Some(session_id) = session_id {
            request = request.header("Mcp-Session-Id", session_id);
        }
        for (key, value) in &self.config.headers {
            request = request.header(key, value);
        }

        request
            .send()
            .await
            .with_context(|| format!("POST {}", self.config.url))
    }

    async fn check_status(&self, response: reqwest::Response) -> anyhow::Result<reqwest::Response> {
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED && self.active_oauth().is_some() {
            return Err(McpAuthRequired {
                server: self.config.name.clone(),
                challenge: header_string(&response, "www-authenticate"),
            }
            .into());
        }
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            anyhow::bail!(
                "MCP server {} returned HTTP {status}: {}",
                self.config.name,
                truncate(&body, 500)
            );
        }
        Ok(response)
    }
}

fn header_string(response: &reqwest::Response, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// Parses an `application/json` or single-message `text/event-stream`
/// JSON-RPC response body.
async fn parse_rpc_response(response: reqwest::Response) -> anyhow::Result<serde_json::Value> {
    let content_type = header_string(&response, "content-type").unwrap_or_default();
    let body = response.text().await.context("read MCP response body")?;
    if content_type.contains("text/event-stream") {
        parse_sse_message(&body)
    } else {
        serde_json::from_str(&body)
            .with_context(|| format!("parse MCP JSON response: {}", truncate(&body, 200)))
    }
}

/// Extracts the last JSON-RPC response message from an SSE body.
fn parse_sse_message(body: &str) -> anyhow::Result<serde_json::Value> {
    let mut last_response = None;
    for event_block in body.split("\n\n") {
        let data = event_block
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(str::trim_start)
            .collect::<Vec<_>>()
            .join("\n");
        if data.is_empty() {
            continue;
        }
        if let Ok(message) = serde_json::from_str::<serde_json::Value>(&data)
            && (message.get("result").is_some() || message.get("error").is_some())
        {
            last_response = Some(message);
        }
    }
    last_response.ok_or_else(|| anyhow::anyhow!("no JSON-RPC response found in SSE stream"))
}

/// A JSON-RPC error reply: the server received the request and answered it
/// with an error, so it is alive and speaking the protocol. Every other way a
/// request can fail (the server exited, a write failed, no answer in time, an
/// answer that is not a response, an `error` that is not a JSON-RPC error
/// object with an integer `code` and a string `message`) is a different error,
/// so a caller that must tell "the server said no" from "the server is gone or
/// silent" downcasts the `anyhow::Error` of a request to this type. Context
/// added by callers does not hide it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct McpRpcError {
    pub code: i64,
    pub message: String,
}

impl std::fmt::Display for McpRpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MCP error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for McpRpcError {}

pub(crate) fn rpc_result(message: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    if let Some(error) = message.get("error") {
        let code = error.get("code").and_then(|code| code.as_i64());
        let text = error.get("message").and_then(|text| text.as_str());
        // Only a well-formed error object is the server declining the request.
        // Anything else under `error` keeps the wording but not the type.
        let (Some(code), Some(text)) = (code, text) else {
            anyhow::bail!(
                "MCP error {}: {}",
                code.unwrap_or(0),
                text.unwrap_or("unknown error")
            );
        };
        return Err(McpRpcError {
            code,
            message: text.to_string(),
        }
        .into());
    }
    message
        .get("result")
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("JSON-RPC response missing result"))
}

/// Joins the `content` text parts of a tool result for the model transcript.
pub(crate) fn render_content_text(result: &serde_json::Value) -> String {
    let Some(content) = result.get("content").and_then(|content| content.as_array()) else {
        return String::new();
    };
    content
        .iter()
        .filter_map(|item| match item.get("type").and_then(|t| t.as_str()) {
            Some("text") => item
                .get("text")
                .and_then(|text| text.as_str())
                .map(str::to_string),
            Some("image") => Some("[image]".to_string()),
            Some(other) => Some(format!("[unsupported MCP content type: {other}]")),
            None => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn truncate(text: &str, max: usize) -> String {
    if text.len() <= max {
        text.to_string()
    } else {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}…", &text[..end])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_descriptor_retains_read_only_annotations() {
        let descriptor: McpToolDescriptor = serde_json::from_value(serde_json::json!({
            "name": "list",
            "annotations": {
                "readOnlyHint": true,
                "destructiveHint": false,
                "idempotentHint": true,
                "openWorldHint": false
            }
        }))
        .unwrap();
        let annotations = descriptor.annotations.as_ref().unwrap();
        assert_eq!(annotations.read_only_hint, Some(true));
        assert_eq!(annotations.destructive_hint, Some(false));
        assert_eq!(annotations.idempotent_hint, Some(true));
        assert_eq!(annotations.open_world_hint, Some(false));
        assert_eq!(
            serde_json::from_value::<McpToolDescriptor>(serde_json::to_value(&descriptor).unwrap())
                .unwrap(),
            descriptor
        );
    }

    #[test]
    fn parses_sse_response_body() {
        let body =
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":true}}\n\n";
        let message = parse_sse_message(body).unwrap();
        assert_eq!(message["result"]["ok"], serde_json::json!(true));
    }

    #[test]
    fn renders_text_content() {
        let result = serde_json::json!({
            "content": [
                { "type": "text", "text": "hello" },
                { "type": "image", "data": "...", "mimeType": "image/png" }
            ]
        });
        assert_eq!(render_content_text(&result), "hello\n[image]");
    }

    #[test]
    fn rpc_error_is_surfaced() {
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": { "code": -32601, "message": "Method not found" }
        });
        let error = rpc_result(message).unwrap_err();
        assert!(error.to_string().contains("-32601"));
    }

    #[test]
    fn rpc_error_is_typed_and_keeps_its_text_under_added_context() {
        let message = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "error": { "code": -32602, "message": "Invalid params" }
        });
        let error = rpc_result(message)
            .context("tools/call browser_click")
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<McpRpcError>(),
            Some(&McpRpcError {
                code: -32602,
                message: "Invalid params".into()
            })
        );
        assert_eq!(
            format!("{error:#}"),
            "tools/call browser_click: MCP error -32602: Invalid params"
        );
    }

    #[test]
    fn an_error_that_is_not_a_json_rpc_error_object_is_not_an_rpc_error() {
        // A JSON-RPC error object has an integer `code` and a string
        // `message`. Anything else that sits under `error` is an unusable
        // reply, not the server declining the request.
        for error in [
            serde_json::json!(null),
            serde_json::json!({}),
            serde_json::json!("boom"),
            serde_json::json!({"code": "x", "message": 1}),
            serde_json::json!({"code": -32000}),
            serde_json::json!({"message": "no code"}),
            serde_json::json!({"code": -32000.5, "message": "not an integer"}),
        ] {
            let message = serde_json::json!({"jsonrpc": "2.0", "id": 1, "error": error});
            let failure = rpc_result(message).unwrap_err();
            assert!(
                failure.downcast_ref::<McpRpcError>().is_none(),
                "{error} was taken for a JSON-RPC error reply"
            );
            assert!(
                failure.to_string().starts_with("MCP error "),
                "{error}: {failure}"
            );
        }
        let text = rpc_result(serde_json::json!({"id": 1, "error": {"message": "no code"}}))
            .unwrap_err()
            .to_string();
        assert_eq!(text, "MCP error 0: no code");
        let text = rpc_result(serde_json::json!({"id": 1, "error": null}))
            .unwrap_err()
            .to_string();
        assert_eq!(text, "MCP error 0: unknown error");
    }

    #[test]
    fn a_result_and_other_failures_are_not_rpc_errors() {
        let ok = rpc_result(serde_json::json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
        assert!(ok.is_ok());
        let missing = rpc_result(serde_json::json!({"jsonrpc": "2.0", "id": 1})).unwrap_err();
        assert!(missing.downcast_ref::<McpRpcError>().is_none());
        let other = anyhow::anyhow!("MCP error -32601: looks like one, but is only text");
        assert!(other.downcast_ref::<McpRpcError>().is_none());
    }
}
