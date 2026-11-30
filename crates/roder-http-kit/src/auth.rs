//! Shared HTTP authentication representation with secret extraction for error
//! scrubbing.

/// Authentication strategy attached to outgoing HTTP requests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum HttpAuth {
    #[default]
    None,
    Bearer(String),
    Header {
        name: String,
        value: String,
    },
    Query {
        name: String,
        value: String,
    },
}

impl HttpAuth {
    pub fn bearer(token: impl Into<String>) -> Self {
        Self::Bearer(token.into())
    }

    pub fn header(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self::Header {
            name: name.into(),
            value: value.into(),
        }
    }

    pub fn query(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self::Query {
            name: name.into(),
            value: value.into(),
        }
    }

    /// Apply this authentication strategy to a `reqwest::RequestBuilder`.
    pub fn apply(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self {
            Self::None => builder,
            Self::Bearer(token) => builder.bearer_auth(token),
            Self::Header { name, value } => builder.header(name, value),
            Self::Query { name, value } => builder.query(&[(name.as_str(), value.as_str())]),
        }
    }

    /// Return the non-empty secret value carried by this auth strategy so error
    /// formatting can scrub it from provider response bodies.
    pub fn secret(&self) -> Option<&str> {
        let raw = match self {
            Self::None => return None,
            Self::Bearer(token) => token.as_str(),
            Self::Header { value, .. } => value.as_str(),
            Self::Query { value, .. } => value.as_str(),
        };
        if raw.is_empty() { None } else { Some(raw) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared_http_client;

    #[test]
    fn http_auth_applies_headers_query_and_exposes_secret() {
        let client = shared_http_client();

        assert_eq!(HttpAuth::None.secret(), None);
        assert_eq!(HttpAuth::bearer("").secret(), None);

        let bearer = HttpAuth::bearer("sk-test-123");
        assert_eq!(bearer.secret(), Some("sk-test-123"));
        let req = bearer
            .apply(client.get("https://example.com"))
            .build()
            .unwrap();
        assert_eq!(
            req.headers().get(reqwest::header::AUTHORIZATION).unwrap(),
            "Bearer sk-test-123"
        );

        let header = HttpAuth::header("x-api-key", "key-456");
        assert_eq!(header.secret(), Some("key-456"));
        let req = header
            .apply(client.get("https://example.com"))
            .build()
            .unwrap();
        assert_eq!(req.headers().get("x-api-key").unwrap(), "key-456");

        let query = HttpAuth::query("key", "q-789");
        assert_eq!(query.secret(), Some("q-789"));
        let req = query
            .apply(client.get("https://example.com/v1"))
            .build()
            .unwrap();
        assert_eq!(req.url().query(), Some("key=q-789"));
    }
}
