use roder_ext_perplexity_search::client::PerplexitySearchConfig;
use roder_ext_perplexity_search::{PerplexitySearchClient, PerplexitySearchTool};
use roder_web_search::testing::{MockResponse, MockSearchServer};
use roder_web_search::{Freshness, WebSearchRequest};
use serde_json::json;

#[tokio::test]
async fn raw_search_sends_bearer_auth_and_normalizes_results() {
    let server = MockSearchServer::start(vec![MockResponse::json(
        200,
        json!({
            "request_id": "req_raw",
            "results": [{
                "url": "https://example.com/roder",
                "title": "Roder",
                "snippet": "Roder result",
                "date": "2026-05-14",
                "last_updated": "2026-05-15",
                "score": 0.95,
                "citations": ["https://example.com/source"]
            }],
            "usage": { "searches": 1, "input_tokens": 12, "output_tokens": 34 }
        }),
    )])
    .await;
    let client = test_client(&server);

    let response = client.search(WebSearchRequest::new("roder")).await.unwrap();
    let body = server.json_body(0).await;
    let requests = server.requests().await;

    assert_eq!(requests.len(), 1);
    assert!(requests[0].headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("authorization") && value == "Bearer secret-test-key"
    }));
    assert_eq!(body["query"], "roder");
    assert_eq!(body["max_results"], 5);
    assert_eq!(response.provider, "perplexity");
    assert_eq!(response.results[0].url, "https://example.com/roder");
    assert_eq!(response.results[0].snippet.as_deref(), Some("Roder result"));
    assert_eq!(
        response.results[0].published_at.as_deref(),
        Some("2026-05-14")
    );
    assert_eq!(response.results[0].metadata["last_updated"], "2026-05-15");
    assert_eq!(
        response.results[0].metadata["citations"],
        json!(["https://example.com/source"])
    );
    assert_eq!(response.usage.unwrap().output_tokens, Some(34));
}

#[tokio::test]
async fn domain_and_freshness_filters_and_mixed_validation_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({ "results": [{ "url": "https://example.com/page", "title": "Page" }] }),
        ),
        MockResponse::json(
            200,
            json!({ "results": [{ "url": "https://example.com/page", "title": "Page" }] }),
        ),
    ])
    .await;
    let client = test_client(&server);

    let mut include_req = WebSearchRequest::new("page");
    include_req.max_results = 9;
    include_req.include_domains = vec!["https://www.Example.com/docs".to_string()];
    include_req.freshness = Some(Freshness::Month);
    include_req.country = Some("us".to_string());
    client.search(include_req).await.unwrap();
    let body0 = server.json_body(0).await;
    assert_eq!(body0["max_results"], 9);
    assert_eq!(body0["search_domain_filter"], json!(["example.com"]));
    assert_eq!(body0["search_recency_filter"], "month");
    assert_eq!(body0["country"], "US");

    let mut exclude_req = WebSearchRequest::new("page");
    exclude_req.exclude_domains = vec!["Spam.test".to_string()];
    exclude_req.freshness = Some(Freshness::Day);
    client.search(exclude_req).await.unwrap();
    let body1 = server.json_body(1).await;
    assert_eq!(body1["search_domain_filter"], json!(["-spam.test"]));
    assert_eq!(body1["search_recency_filter"], "day");

    let mut mixed = WebSearchRequest::new("mixed");
    mixed.include_domains = vec!["example.com".to_string()];
    mixed.exclude_domains = vec!["spam.test".to_string()];
    assert!(
        client
            .search(mixed)
            .await
            .unwrap_err()
            .to_string()
            .contains("either include_domains or exclude_domains")
    );
    assert_eq!(server.requests().await.len(), 2);
}

#[tokio::test]
async fn tool_result_and_error_redaction_and_retry_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({
                "request_id": "req_usage",
                "results": [{ "url": "https://example.com/tool", "title": "Tool" }],
                "usage": { "searches": 2, "input_tokens": 20, "output_tokens": 40 }
            }),
        ),
        MockResponse::json(
            401,
            json!({ "error": { "message": "bad key secret-test-key" } }),
        ),
        MockResponse::json_with_headers(
            429,
            json!({ "message": "slow down secret-test-key" }),
            &[("Retry-After", "0")],
        ),
        MockResponse::json(429, json!({ "message": "still limited secret-test-key" })),
        MockResponse::json(200, json!({ "results": [{ "title": "Missing URL" }] })),
    ])
    .await;

    let tool = PerplexitySearchTool::new(
        PerplexitySearchConfig::new("secret-test-key").with_base_url(server.base_url()),
    )
    .unwrap();
    let result = roder_api::tools::ToolExecutor::execute(
        &tool,
        roder_api::tools::ToolExecutionContext::new(
            "thread-1",
            "turn-1",
            roder_api::policy_mode::PolicyMode::Default,
        ),
        roder_api::tools::ToolCall {
            id: "call-1".to_string(),
            name: "perplexity_search".to_string(),
            arguments: json!({ "query": "tool" }),
            raw_arguments: r#"{"query":"tool"}"#.to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
        },
    )
    .await
    .unwrap();
    assert_eq!(result.name, "perplexity_search");
    assert_eq!(result.data["provider"], "perplexity");
    assert_eq!(result.data["provider_request_id"], "req_usage");
    assert_eq!(result.data["usage"]["provider_metadata"]["searches"], 2);
    assert!(result.data.get("raw").is_none());

    let client = test_client(&server);
    let auth_err = client
        .search(WebSearchRequest::new("auth"))
        .await
        .unwrap_err()
        .to_string();
    assert!(auth_err.contains("[redacted]") && !auth_err.contains("secret-test-key"));

    let rate_err = client
        .search(WebSearchRequest::new("limits"))
        .await
        .unwrap_err()
        .to_string();
    assert!(
        rate_err.contains("429")
            && rate_err.contains("still limited")
            && !rate_err.contains("secret-test-key")
    );

    let bad_err = client
        .search(WebSearchRequest::new("bad"))
        .await
        .unwrap_err()
        .to_string();
    assert!(bad_err.contains("usable results"));
    assert_eq!(server.requests().await.len(), 5);
}

fn test_client(server: &MockSearchServer) -> PerplexitySearchClient {
    PerplexitySearchClient::new(
        PerplexitySearchConfig::new("secret-test-key").with_base_url(server.base_url()),
    )
    .unwrap()
}
