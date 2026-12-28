//! Finding the authorization server of an MCP server (RFC 9728, RFC 8414).

use anyhow::Context;
use reqwest::Url;
use serde::Deserialize;
use serde::de::DeserializeOwned;

pub(super) struct AuthServer {
    /// What the token is for: sent with every authorization and token request.
    pub resource: String,
    pub issuer: Option<String>,
    pub authorization_endpoint: Url,
    pub token_endpoint: Url,
    pub registration_endpoint: Option<Url>,
    pub token_auth_methods: Vec<String>,
    pub scope: Option<String>,
}

#[derive(Deserialize)]
struct ResourceMetadata {
    resource: String,
    #[serde(default)]
    authorization_servers: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

#[derive(Deserialize)]
struct ServerMetadata {
    issuer: Option<String>,
    authorization_endpoint: String,
    token_endpoint: String,
    registration_endpoint: Option<String>,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Vec<String>,
    #[serde(default)]
    code_challenge_methods_supported: Vec<String>,
    #[serde(default)]
    scopes_supported: Vec<String>,
}

pub(super) async fn discover(
    http: &reqwest::Client,
    server: &Url,
    challenge: Option<&str>,
) -> anyhow::Result<AuthServer> {
    let local = is_loopback(server);
    check_endpoint(server, local)?;
    let metadata = resource_metadata(http, server, challenge, local).await?;
    let issuer = match metadata
        .as_ref()
        .and_then(|metadata| metadata.authorization_servers.first())
    {
        Some(issuer) => Url::parse(issuer).context("invalid authorization server address")?,
        // Servers from before RFC 9728 are their own authorization server.
        None => server.join("/")?,
    };
    check_endpoint(&issuer, local)?;
    let found = server_metadata(http, &issuer).await?.ok_or_else(|| {
        anyhow::anyhow!(
            "the server does not say how to sign in. If it takes an API key or token, set it in \
             \"headers\" on the server entry"
        )
    })?;
    let pkce = &found.code_challenge_methods_supported;
    anyhow::ensure!(
        pkce.is_empty() || pkce.iter().any(|method| method == "S256"),
        "the authorization server does not support PKCE with S256"
    );
    let endpoint = |url: &str| -> anyhow::Result<Url> {
        let url = Url::parse(url).context("invalid authorization server endpoint")?;
        check_endpoint(&url, local)?;
        Ok(url)
    };

    let mut scopes: Vec<String> = challenge
        .and_then(|challenge| challenge_param(challenge, "scope"))
        .map(|scope| scope.split_whitespace().map(str::to_string).collect())
        .or_else(|| {
            metadata
                .as_ref()
                .map(|metadata| metadata.scopes_supported.clone())
        })
        .unwrap_or_default();
    // Without it, some servers issue no refresh token and the login expires.
    let offline = "offline_access";
    if !scopes.is_empty()
        && found.scopes_supported.iter().any(|scope| scope == offline)
        && !scopes.iter().any(|scope| scope == offline)
    {
        scopes.push(offline.to_string());
    }
    Ok(AuthServer {
        resource: metadata.map_or_else(|| server.to_string(), |metadata| metadata.resource),
        issuer: found.issuer,
        authorization_endpoint: endpoint(&found.authorization_endpoint)?,
        token_endpoint: endpoint(&found.token_endpoint)?,
        registration_endpoint: found
            .registration_endpoint
            .as_deref()
            .map(endpoint)
            .transpose()?,
        token_auth_methods: found.token_endpoint_auth_methods_supported,
        scope: (!scopes.is_empty()).then(|| scopes.join(" ")),
    })
}

async fn resource_metadata(
    http: &reqwest::Client,
    server: &Url,
    challenge: Option<&str>,
    local: bool,
) -> anyhow::Result<Option<ResourceMetadata>> {
    let mut candidates = Vec::new();
    if let Some(url) =
        challenge.and_then(|challenge| challenge_param(challenge, "resource_metadata"))
    {
        let url = Url::parse(&url).context("invalid resource_metadata address")?;
        check_endpoint(&url, local)?;
        candidates.push(url);
    }
    candidates.extend(well_known(server, "oauth-protected-resource")?);
    for url in candidates {
        let Some(metadata) = fetch::<ResourceMetadata>(http, url).await? else {
            continue;
        };
        // Metadata for another service must not redirect this login there.
        let same_server = Url::parse(&metadata.resource)
            .is_ok_and(|resource| resource.origin() == server.origin());
        anyhow::ensure!(
            same_server,
            "the server's sign-in details are for a different address: {}",
            metadata.resource
        );
        return Ok(Some(metadata));
    }
    Ok(None)
}

async fn server_metadata(
    http: &reqwest::Client,
    issuer: &Url,
) -> anyhow::Result<Option<ServerMetadata>> {
    let mut candidates = well_known(issuer, "oauth-authorization-server")?;
    candidates.extend(well_known(issuer, "openid-configuration")?);
    let base = issuer.as_str().trim_end_matches('/');
    candidates.push(Url::parse(&format!(
        "{base}/.well-known/openid-configuration"
    ))?);
    for url in candidates {
        if let Some(metadata) = fetch(http, url).await? {
            return Ok(Some(metadata));
        }
    }
    Ok(None)
}

/// The well-known document for `url`: first with its path appended, then at
/// the root of its host.
fn well_known(url: &Url, document: &str) -> anyhow::Result<Vec<Url>> {
    let root = format!("/.well-known/{document}");
    let mut found = Vec::new();
    let suffix = url.path().trim_end_matches('/');
    if !suffix.is_empty() {
        found.push(url.join(&format!("{root}{suffix}"))?);
    }
    found.push(url.join(&root)?);
    Ok(found)
}

/// `None` when the document is not there or is not what was asked for: servers
/// often answer unknown addresses with a web page.
async fn fetch<T: DeserializeOwned>(http: &reqwest::Client, url: Url) -> anyhow::Result<Option<T>> {
    let response = http
        .get(url.clone())
        .header("Accept", "application/json")
        .send()
        .await
        .with_context(|| format!("GET {url}"))?;
    if !response.status().is_success() {
        return Ok(None);
    }
    let body = response.bytes().await?;
    Ok(serde_json::from_slice(&body).ok())
}

fn is_loopback(url: &Url) -> bool {
    match url.host_str() {
        Some("localhost") => true,
        Some(host) => host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback()),
        None => false,
    }
}

/// Tokens only travel over HTTPS. A server on this machine may also use plain
/// HTTP on this machine.
fn check_endpoint(url: &Url, local: bool) -> anyhow::Result<()> {
    anyhow::ensure!(
        url.scheme() == "https" || (local && url.scheme() == "http" && is_loopback(url)),
        "sign-in needs an https address, not {url}"
    );
    Ok(())
}

/// One `name="value"` parameter of a `WWW-Authenticate` header.
fn challenge_param(challenge: &str, name: &str) -> Option<String> {
    let mut rest = challenge;
    while let Some(at) = rest.find(name) {
        let boundary = rest[..at]
            .chars()
            .next_back()
            .is_none_or(|c| " ,".contains(c));
        let after = &rest[at + name.len()..];
        if boundary && let Some(value) = after.trim_start().strip_prefix('=') {
            let value = value.trim_start();
            return Some(match value.strip_prefix('"') {
                Some(quoted) => quoted.split('"').next()?.to_string(),
                None => value.split([',', ' ']).next()?.to_string(),
            });
        }
        rest = after;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_parameters_match_whole_names() {
        let challenge = r#"Bearer error="invalid_token", error_scope="no", resource_metadata="https://a.example/meta", scope="read write""#;
        let read = |name| challenge_param(challenge, name);
        assert_eq!(
            read("resource_metadata").as_deref(),
            Some("https://a.example/meta")
        );
        assert_eq!(read("scope").as_deref(), Some("read write"));
        assert_eq!(read("realm"), None);
    }

    #[test]
    fn plain_http_is_only_for_servers_on_this_machine() {
        let check = |url: &str, local| check_endpoint(&Url::parse(url).unwrap(), local).is_ok();
        assert!(check("https://a.example/token", false));
        assert!(check("http://127.0.0.1:9/token", true));
        assert!(check("http://[::1]:9/token", true));
        assert!(!check("http://127.0.0.1:9/token", false));
        assert!(!check("http://a.example/token", true));
        assert!(!check("http://localhost.evil.example/token", true));
        assert!(!check("file:///etc/passwd", true));
    }

    #[test]
    fn well_known_documents_try_the_path_before_the_root() {
        let urls = well_known(
            &Url::parse("https://a.example/team/mcp").unwrap(),
            "oauth-protected-resource",
        )
        .unwrap();
        let urls: Vec<_> = urls.iter().map(Url::as_str).collect();
        assert_eq!(
            urls,
            [
                "https://a.example/.well-known/oauth-protected-resource/team/mcp",
                "https://a.example/.well-known/oauth-protected-resource",
            ]
        );
    }
}
