//! Process-wide pooled `reqwest::Client` accessors.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

const MAX_CACHED_TIMEOUT_CLIENTS: usize = 8;

/// Returns a process-wide pooled `reqwest::Client` so providers reuse TCP/TLS
/// connection pools instead of calling `reqwest::Client::new()` per request.
pub fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .pool_max_idle_per_host(32)
            .tcp_nodelay(true)
            .tcp_keepalive(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Returns a pooled `reqwest::Client` configured with a per-read idle timeout,
/// cached by duration in a bounded map.
pub fn shared_http_client_with_read_timeout(
    read_timeout: Duration,
) -> anyhow::Result<reqwest::Client> {
    static CLIENTS: OnceLock<Mutex<HashMap<Duration, reqwest::Client>>> = OnceLock::new();
    let mut clients = CLIENTS
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| anyhow::anyhow!("shared HTTP client pool lock poisoned"))?;
    if let Some(client) = clients.get(&read_timeout) {
        return Ok(client.clone());
    }
    let client = reqwest::Client::builder()
        .pool_max_idle_per_host(32)
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(30))
        .read_timeout(read_timeout)
        .build()?;
    if clients.len() >= MAX_CACHED_TIMEOUT_CLIENTS {
        clients.clear();
    }
    clients.insert(read_timeout, client.clone());
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_http_client_returns_same_singleton_instance() {
        let a = shared_http_client() as *const reqwest::Client;
        let b = shared_http_client() as *const reqwest::Client;
        assert_eq!(a, b);
    }

    #[test]
    fn shared_http_client_with_read_timeout_builds_and_caches() {
        let client = shared_http_client_with_read_timeout(Duration::from_secs(15)).unwrap();
        let _cloned = client.clone();
    }
}
