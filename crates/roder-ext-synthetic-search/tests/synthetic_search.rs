use roder_ext_synthetic_search::client::SyntheticSearchConfig;
use roder_ext_synthetic_search::{SyntheticSearchClient, SyntheticSearchTool};
use roder_web_search::WebSearchRequest;
use roder_web_search::testing::{MockResponse, MockSearchServer};
use serde_json::json;

#[tokio::test]
async fn basic_search_and_filters_and_max_text_length_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({
                "request_id": "req_basic",
                "results": [{
                    "url": "https://example.com/roder",
                    "title": "Roder",
                    "text": "Roder result",
                    "published": "2026-06-22",
                    "score": 0.95
                }]
            }),
        ),
        MockResponse::json(
            200,
            json!({ "results": [{ "url": "https://example.com/page" }] }),
        ),
        MockResponse::json(
            200,
            json!({ "results": [{ "url": "https://example.com/page" }] }),
        ),
    ])
    .await;
    let client = test_client(&server);

    let response = client.search(WebSearchRequest::new("roder")).await.unwrap();
    let body0 = server.json_body(0).await;
    let headers = &server.requests().await[0].headers;
    assert_eq!(body0["query"], "roder");
    assert_eq!(body0["max_results"], 5);
    assert_eq!(body0["max_tokens_per_page"], 1_000);
    assert!(headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("authorization") && value == "Bearer secret-test-key"
    }));
    assert_eq!(response.provider, "synthetic");
    assert_eq!(response.results[0].snippet.as_deref(), Some("Roder result"));
    assert_eq!(
        response.results[0].published_at.as_deref(),
        Some("2026-06-22")
    );

    let mut filtered = WebSearchRequest::new("advanced");
    filtered.include_domains = vec!["example.com".to_string()];
    filtered.exclude_domains = vec!["spam.test".to_string()];
    client.search(filtered).await.unwrap();
    let body1 = server.json_body(1).await;
    assert_eq!(body1["include_domains"], json!(["example.com"]));
    assert_eq!(body1["exclude_domains"], json!(["spam.test"]));

    let custom = SyntheticSearchClient::new(
        SyntheticSearchConfig::new("secret-test-key")
            .with_base_url(server.base_url())
            .with_max_text_length(5_000),
    )
    .unwrap();
    custom.search(WebSearchRequest::new("size")).await.unwrap();
    assert_eq!(server.json_body(2).await["max_tokens_per_page"], 5_000);
}

#[tokio::test]
async fn tool_result_errors_redaction_and_validation_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({
                "request_id": "req_usage",
                "results": [{ "url": "https://example.com/tool", "title": "Tool" }],
                "usage": { "tokens": 42 }
            }),
        ),
        MockResponse::json(
            401,
            json!({ "error": { "message": "bad secret-test-key" } }),
        ),
        MockResponse::json_with_headers(
            429,
            json!({ "message": "slow down secret-test-key" }),
            &[("Retry-After", "0")],
        ),
        MockResponse::json(429, json!({ "message": "still limited secret-test-key" })),
        MockResponse::json(200, json!({ "results": [] })),
    ])
    .await;

    let tool = SyntheticSearchTool::new(
        SyntheticSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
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
            name: "synthetic_search".to_string(),
            arguments: json!({ "query": "tool" }),
            raw_arguments: r#"{"query":"tool"}"#.to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
        },
    )
    .await
    .unwrap();
    assert_eq!(result.name, "synthetic_search");
    assert_eq!(result.data["provider"], "synthetic");
    assert_eq!(result.data["provider_request_id"], "req_usage");
    assert_eq!(result.data["usage"]["provider_metadata"]["tokens"], 42);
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

    let empty_err = client
        .search(WebSearchRequest::new("nothing"))
        .await
        .unwrap_err()
        .to_string();
    assert!(empty_err.contains("did not contain any usable results"));
    assert_eq!(server.requests().await.len(), 5);

    let mut invalid = WebSearchRequest::new(" ");
    invalid.max_results = 21;
    assert!(
        client
            .search(invalid)
            .await
            .unwrap_err()
            .to_string()
            .contains("query is required")
    );
    assert_eq!(server.requests().await.len(), 5);

    assert!(
        SyntheticSearchClient::new(SyntheticSearchConfig::new(""))
            .unwrap_err()
            .to_string()
            .contains("Synthetic API key is required")
    );
}

fn test_client(server: &MockSearchServer) -> SyntheticSearchClient {
    SyntheticSearchClient::new(
        SyntheticSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
    )
    .unwrap()
}
