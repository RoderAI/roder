use roder_ext_firecrawl_search::client::FirecrawlSearchConfig;
use roder_ext_firecrawl_search::{FirecrawlSearchClient, FirecrawlSearchTool};
use roder_web_search::WebSearchRequest;
use roder_web_search::testing::{MockResponse, MockSearchServer};
use serde_json::json;

#[tokio::test]
async fn search_content_and_domain_filters_normalize_results() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({
                "success": true,
                "data": [{
                    "url": "https://example.com/roder",
                    "title": "Roder",
                    "description": "Roder result",
                    "score": 0.95
                }],
                "images": [{ "imageUrl": "https://example.com/img.png", "caption": "Img" }],
                "creditsUsed": 1,
                "warnings": ["partial"]
            }),
        ),
        MockResponse::json(
            200,
            json!({
                "success": true,
                "data": [{
                    "url": "https://example.com/page",
                    "title": "Page",
                    "markdown": "# Page"
                }]
            }),
        ),
        MockResponse::json(
            200,
            json!({ "success": true, "data": [{ "url": "https://example.com/one" }] }),
        ),
    ])
    .await;
    let client = test_client(&server);

    let r0 = client.search(WebSearchRequest::new("roder")).await.unwrap();
    assert_eq!(r0.provider, "firecrawl");
    assert_eq!(r0.results.len(), 2);
    assert_eq!(r0.results[0].snippet.as_deref(), Some("Roder result"));
    assert_eq!(r0.usage.unwrap().requests, Some(1));
    assert_eq!(r0.warnings, vec!["partial"]);

    let mut with_content = WebSearchRequest::new("page");
    with_content.include_content = true;
    let r1 = client.search(with_content).await.unwrap();
    assert_eq!(
        server.json_body(1).await["scrapeOptions"]["formats"],
        json!(["markdown"])
    );
    assert_eq!(r1.results[0].content.as_deref(), Some("# Page"));

    let mut filtered = WebSearchRequest::new("domains");
    filtered.include_domains = vec!["https://www.Example.com/path".to_string()];
    filtered.exclude_domains = vec!["Spam.test".to_string()];
    client.search(filtered).await.unwrap();
    let body2 = server.json_body(2).await;
    assert_eq!(body2["includeDomains"], json!(["example.com"]));
    assert_eq!(body2["excludeDomains"], json!(["spam.test"]));
}

#[tokio::test]
async fn tool_errors_redaction_and_retry_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({ "success": true, "data": [{ "url": "https://example.com/tool", "title": "Tool" }] }),
        ),
        MockResponse::json(
            401,
            json!({ "error": { "message": "bad key secret-test-key" } }),
        ),
        MockResponse::json_with_headers(
            429,
            json!({ "message": "slow down" }),
            &[("Retry-After", "0")],
        ),
        MockResponse::json(429, json!({ "message": "still limited" })),
        MockResponse::json(
            200,
            json!({ "success": true, "data": [{ "title": "Missing URL" }] }),
        ),
    ])
    .await;

    let tool = FirecrawlSearchTool::new(
        FirecrawlSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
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
            name: "firecrawl_search".to_string(),
            arguments: json!({ "query": "tool" }),
            raw_arguments: r#"{"query":"tool"}"#.to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
        },
    )
    .await
    .unwrap();
    assert_eq!(result.name, "firecrawl_search");
    assert_eq!(result.data["provider"], "firecrawl");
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

#[tokio::test]
#[ignore = "requires RODER_LIVE_WEB_SEARCH=1 and FIRECRAWL_API_KEY"]
async fn live_firecrawl_smoke_returns_a_url() {
    if std::env::var("RODER_LIVE_WEB_SEARCH").ok().as_deref() != Some("1") {
        return;
    }
    let Ok(api_key) = std::env::var("FIRECRAWL_API_KEY") else {
        return;
    };
    let base_url = std::env::var("FIRECRAWL_BASE_URL")
        .unwrap_or_else(|_| "https://api.firecrawl.dev".to_string());
    let client =
        FirecrawlSearchClient::new(FirecrawlSearchConfig::new(api_key).with_base_url(base_url))
            .unwrap();
    let mut request = WebSearchRequest::new("Roder web search Rust");
    request.max_results = 1;
    let response = client.search(request).await.unwrap();
    assert!(response.results.iter().any(|r| r.url.starts_with("http")));
}

fn test_client(server: &MockSearchServer) -> FirecrawlSearchClient {
    FirecrawlSearchClient::new(
        FirecrawlSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
    )
    .unwrap()
}
