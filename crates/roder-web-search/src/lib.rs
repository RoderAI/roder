pub mod http;
pub mod parse;
pub mod provider;
pub mod render;
pub mod testing;
pub mod types;

pub use http::{
    HttpErrorBody, HttpRequestConfig, RedactedHttpError, RetryAfter, WebSearchHttpClient,
    decode_json_error, redact_sensitive_headers,
};
pub use parse::{
    bearer_headers, default_request_id, extract_error_message, freshness_name,
    joined_string_array_items, metadata_without_fields, non_empty, number_field, number_to_u32,
    redact_secrets, string_array_field, string_field, usage_from_raw, warnings_from_raw,
};
pub use provider::{
    HttpSearchClient, HttpSearchContributor, HttpSearchExtension, HttpSearchProvider,
    HttpSearchTool, format_search_tool_result,
};
pub use render::{RenderOptions, render_web_search_response};
pub use roder_http_kit::HttpAuth;
pub use types::{
    Freshness, ResponseFormat, WebSearchProviderConfig, WebSearchProviderKind, WebSearchRequest,
    WebSearchResponse, WebSearchResult, WebSearchUsage, canonical_web_search_schema,
};
