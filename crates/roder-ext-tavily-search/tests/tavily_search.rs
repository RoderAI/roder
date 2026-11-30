use roder_ext_tavily_search::client::TavilySearchConfig;
use roder_ext_tavily_search::{TavilySearchClient, TavilySearchTool};
use roder_web_search::testing::{MockResponse, MockSearchServer};
use roder_web_search::{Freshness, WebSearchRequest};
use serde_json::json;

#[tokio::test]
async fn basic_search_sends_default_depth_and_normalizes_results() {
    let server = MockSearchServer::start(vec![MockResponse::json(
        200,
        json!({
            "request_id": "req_basic",
            "answer": "Roder is a local agent runtime.",
            "results": [{
                "url": "https://example.com/roder",
                "title": "Roder",
                "content": "Roder result",
                "score": 0.95,
                "favicon": "https://example.com/favicon.ico",
                "images": ["https://example.com/roder.png"]
            }]
        }),
    )])
    .await;
    let client = test_client(&server);

    let response = client.search(WebSearchRequest::new("roder")).await.unwrap();
    let body = server.json_body(0).await;

    assert_eq!(server.requests().await.len(), 1);
    assert_eq!(body["query"], "roder");
    assert_eq!(body["search_depth"], "basic");
    assert_eq!(body["include_answer"], true);
    assert_eq!(body["include_raw_content"], false);
    assert_eq!(body["include_usage"], true);
    assert_eq!(response.provider, "tavily");
    assert_eq!(
        response.answer.as_deref(),
        Some("Roder is a local agent runtime.")
    );
    assert_eq!(response.results[0].url, "https://example.com/roder");
    assert_eq!(response.results[0].snippet.as_deref(), Some("Roder result"));
    assert_eq!(response.results[0].score, Some(0.95));
    assert_eq!(
        response.results[0].metadata["favicon"],
        "https://example.com/favicon.ico"
    );
    assert_eq!(
        response.results[0].metadata["images"],
        json!(["https://example.com/roder.png"])
    );
}

#[tokio::test]
async fn advanced_search_maps_filters_freshness_country_and_raw_content() {
    let server = MockSearchServer::start(vec![MockResponse::json(
        200,
        json!({
            "results": [{
                "url": "https://example.com/page",
                "title": "Page",
                "content": "Page result",
                "raw_content": "# Page"
            }]
        }),
    )])
    .await;
    let client = TavilySearchClient::new(
        TavilySearchConfig::new("secret-test-key")
            .with_base_url(server.base_url())
            .with_search_depth("advanced"),
    )
    .unwrap();
    let mut request = WebSearchRequest::new("page");
    request.max_results = 9;
    request.include_domains = vec!["https://www.Example.com/docs".to_string()];
    request.exclude_domains = vec!["Spam.test".to_string()];
    request.freshness = Some(Freshness::Month);
    request.country = Some("us".to_string());
    request.include_content = true;

    let response = client.search(request).await.unwrap();
    let body = server.json_body(0).await;

    assert_eq!(body["max_results"], 9);
    assert_eq!(body["search_depth"], "advanced");
    assert_eq!(body["time_range"], "month");
    assert_eq!(body["include_domains"], json!(["example.com"]));
    assert_eq!(body["exclude_domains"], json!(["spam.test"]));
    assert_eq!(body["country"], "US");
    assert_eq!(body["include_raw_content"], true);
    assert_eq!(response.results[0].content.as_deref(), Some("# Page"));
}

#[tokio::test]
async fn usage_and_request_id_are_available_in_tool_result_data() {
    let server = MockSearchServer::start(vec![MockResponse::json(
        200,
        json!({
            "request_id": "req_usage",
            "results": [{ "url": "https://example.com/tool", "title": "Tool" }],
            "usage": { "credits": 2, "search_depth": "basic" }
        }),
    )])
    .await;
    let tool = TavilySearchTool::new(
        TavilySearchConfig::new("secret-test-key").with_base_url(server.base_url()),
    )
    .unwrap();
    let call = roder_api::tools::ToolCall {
        id: "call-1".to_string(),
        name: "tavily_search".to_string(),
        arguments: json!({ "query": "tool" }),
        raw_arguments: r#"{"query":"tool"}"#.to_string(),
        thread_id: "thread-1".to_string(),
        turn_id: "turn-1".to_string(),
    };

    let result = roder_api::tools::ToolExecutor::execute(
        &tool,
        roder_api::tools::ToolExecutionContext::new(
            "thread-1",
            "turn-1",
            roder_api::policy_mode::PolicyMode::Default,
        ),
        call,
    )
    .await
    .unwrap();

    assert_eq!(result.name, "tavily_search");
    assert!(result.text.contains("https://example.com/tool"));
    assert_eq!(result.data["provider"], "tavily");
    assert_eq!(result.data["provider_request_id"], "req_usage");
    assert_eq!(result.data["usage"]["provider_metadata"]["credits"], 2);
    assert!(result.data.get("raw").is_none());
}

#[tokio::test]
async fn project_header_and_error_redaction_and_rate_limit_retry_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({ "results": [{ "url": "https://example.com/p" }] }),
        ),
        MockResponse::json(
            401,
            json!({ "error": { "message": "bad secret-test-key project-secret" } }),
        ),
        MockResponse::json_with_headers(
            429,
            json!({ "message": "slow down secret-test-key" }),
            &[("Retry-After", "0")],
        ),
        MockResponse::json(429, json!({ "message": "still limited project-secret" })),
    ])
    .await;
    let client = TavilySearchClient::new(
        TavilySearchConfig::new("secret-test-key")
            .with_project_id("project-secret")
            .with_base_url(server.base_url()),
    )
    .unwrap();

    client
        .search(WebSearchRequest::new("project"))
        .await
        .unwrap();
    assert!(
        server.requests().await[0]
            .headers
            .iter()
            .any(|(name, value)| {
                name.eq_ignore_ascii_case("x-project-id") && value == "project-secret"
            })
    );

    let auth_err = client
        .search(WebSearchRequest::new("auth"))
        .await
        .unwrap_err()
        .to_string();
    assert!(auth_err.contains("[redacted]"));
    assert!(!auth_err.contains("secret-test-key"));
    assert!(!auth_err.contains("project-secret"));

    let rate_err = client
        .search(WebSearchRequest::new("limits"))
        .await
        .unwrap_err()
        .to_string();
    assert!(rate_err.contains("429"));
    assert!(rate_err.contains("still limited"));
    assert!(!rate_err.contains("secret-test-key"));
    assert!(!rate_err.contains("project-secret"));
    assert_eq!(server.requests().await.len(), 4);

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
    assert_eq!(server.requests().await.len(), 4);
}

fn test_client(server: &MockSearchServer) -> TavilySearchClient {
    TavilySearchClient::new(
        TavilySearchConfig::new("secret-test-key").with_base_url(server.base_url()),
    )
    .unwrap()
}
