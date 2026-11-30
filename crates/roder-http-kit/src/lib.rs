//! Shared pooled HTTP client, auth, `Retry-After`, retry, and SSE helpers for
//! Roder provider and search extensions.

pub mod auth;
pub mod client;
pub mod retry;
pub mod transport;

pub use auth::HttpAuth;
pub use client::{shared_http_client, shared_http_client_with_read_timeout};
pub use retry::{RetryAfter, extract_request_id};
pub use roder_api::sse::SseFrame;
pub use transport::{
    HttpRequestOptions, RetriedResponse, SseStreamResponse, post_json, post_sse, send_with_retry,
};

#[cfg(test)]
mod transport_tests;
