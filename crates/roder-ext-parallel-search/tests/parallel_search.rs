use roder_ext_parallel_search::client::{ParallelSearchConfig, ParallelSearchOptions};
use roder_ext_parallel_search::{
    ParallelExtractRequest, ParallelExtractTool, ParallelSearchClient, ParallelSearchTool,
};
use roder_web_search::WebSearchRequest;
use roder_web_search::testing::{MockResponse, MockSearchServer};
use serde_json::json;

#[tokio::test]
async fn objective_queries_filters_usage_and_warnings_normalize() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({
                "search_id": "search_basic",
                "results": [{
                    "url": "https://example.com/roder",
                    "title": "Roder",
                    "excerpts": ["Parallel excerpt"],
                    "publish_date": "2026-05-15",
                    "score": 0.92
                }]
            }),
        ),
        MockResponse::json(
            200,
            json!({ "results": [{ "url": "https://example.com/query", "summary": "Query result" }] }),
        ),
        MockResponse::json(
            200,
            json!({
                "search_id": "search_usage",
                "results": [{ "url": "https://example.com/filtered", "excerpts": ["A", "B"] }],
                "warnings": [{ "type": "warning", "message": "partial corpus" }],
                "usage": [{ "name": "sku_search", "count": 2 }]
            }),
        ),
    ])
    .await;
    let client = test_client(&server);

    let r0 = client
        .search(
            WebSearchRequest::new("Roder web search extension design"),
            ParallelSearchOptions::default(),
        )
        .await
        .unwrap();
    let b0 = server.json_body(0).await;
    assert_eq!(b0["objective"], "Roder web search extension design");
    assert_eq!(b0["search_queries"].as_array().unwrap().len(), 3);
    assert_eq!(b0["mode"], "advanced");
    assert_eq!(b0["advanced_settings"]["max_results"], 5);
    assert!(b0.get("max_results").is_none());
    assert_eq!(r0.provider, "parallel");
    assert_eq!(r0.results[0].snippet.as_deref(), Some("Parallel excerpt"));

    client
        .search(
            WebSearchRequest::new("objective"),
            ParallelSearchOptions {
                search_queries: vec!["first query".to_string(), "second query".to_string()],
            },
        )
        .await
        .unwrap();
    assert_eq!(
        server.json_body(1).await["search_queries"],
        json!(["first query", "second query"])
    );

    let mut req = WebSearchRequest::new("filter me");
    req.max_results = 3;
    req.include_domains = vec!["example.com".to_string()];
    req.exclude_domains = vec!["spam.example".to_string()];
    req.country = Some("US".to_string());
    let r2 = client
        .search(req, ParallelSearchOptions::default())
        .await
        .unwrap();
    let b2 = server.json_body(2).await;
    assert_eq!(
        b2["advanced_settings"]["source_policy"]["include_domains"],
        json!(["example.com"])
    );
    assert_eq!(
        b2["advanced_settings"]["source_policy"]["exclude_domains"],
        json!(["spam.example"])
    );
    assert_eq!(b2["advanced_settings"]["location"], "us");
    assert_eq!(r2.results[0].snippet.as_deref(), Some("A\n\nB"));
    assert_eq!(r2.warnings, vec!["partial corpus".to_string()]);
    assert_eq!(r2.usage.as_ref().and_then(|u| u.requests), Some(2));
}

#[tokio::test]
async fn search_tool_errors_and_retry_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({
                "search_id": "search_tool",
                "results": [{ "url": "https://example.com/tool", "title": "Tool" }],
                "warnings": ["partial corpus"],
                "usage": { "requests": 1 }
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
        MockResponse::json(200, json!({ "results": [{ "title": "Missing URL" }] })),
    ])
    .await;

    let tool = ParallelSearchTool::new(
        ParallelSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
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
            name: "parallel_search".to_string(),
            arguments: json!({ "query": "tool" }),
            raw_arguments: r#"{"query":"tool"}"#.to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
        },
    )
    .await
    .unwrap();
    assert_eq!(result.name, "parallel_search");
    assert!(result.text.contains("Warnings:"));
    assert_eq!(result.data["provider_request_id"], "search_tool");

    let client = test_client(&server);
    let auth_err = client
        .search(
            WebSearchRequest::new("auth"),
            ParallelSearchOptions::default(),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(auth_err.contains("[redacted]") && !auth_err.contains("secret-test-key"));

    let rate_err = client
        .search(
            WebSearchRequest::new("limits"),
            ParallelSearchOptions::default(),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(
        rate_err.contains("429")
            && rate_err.contains("still limited")
            && !rate_err.contains("secret-test-key")
    );

    let bad_err = client
        .search(
            WebSearchRequest::new("bad"),
            ParallelSearchOptions::default(),
        )
        .await
        .unwrap_err()
        .to_string();
    assert!(bad_err.contains("usable results"));
    assert_eq!(server.requests().await.len(), 5);
}

#[tokio::test]
async fn extract_client_and_tool_and_validation_work() {
    let server = MockSearchServer::start(vec![
        MockResponse::json(
            200,
            json!({
                "extract_id": "extract_1",
                "session_id": "session_1",
                "results": [{
                    "url": "https://example.com/page",
                    "title": "Example",
                    "publish_date": "2026-01-02",
                    "excerpts": ["Focused excerpt"],
                    "full_content": "# Full page"
                }],
                "errors": [],
                "usage": [{ "name": "sku_extract_excerpts", "count": 1 }]
            }),
        ),
        MockResponse::json(
            200,
            json!({
                "extract_id": "extract_tool",
                "results": [{ "url": "https://example.com/tool", "title": "Tool Page", "excerpts": ["Tool excerpt"] }],
                "errors": [{ "url": "https://example.com/missing", "message": "not found" }]
            }),
        ),
    ])
    .await;

    let client = test_client(&server);
    let response = client
        .extract(ParallelExtractRequest {
            urls: vec!["https://example.com/page".to_string()],
            objective: Some("Summarize the page".to_string()),
            search_queries: vec!["example page".to_string()],
            max_chars_total: Some(1200),
            session_id: Some("session_prior".to_string()),
            full_content: true,
            max_chars_per_result: Some(400),
        })
        .await
        .unwrap();
    let b0 = server.json_body(0).await;
    assert_eq!(b0["urls"], json!(["https://example.com/page"]));
    assert_eq!(
        b0["advanced_settings"]["full_content"]["max_chars_per_result"],
        400
    );
    assert_eq!(response.extract_id.as_deref(), Some("extract_1"));
    assert_eq!(
        response.results[0].full_content.as_deref(),
        Some("# Full page")
    );

    let tool = ParallelExtractTool::new(
        ParallelSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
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
            id: "call-extract".to_string(),
            name: "parallel_extract".to_string(),
            arguments: json!({ "url": "https://example.com/tool", "query": "What is on the page?" }),
            raw_arguments: r#"{"url":"https://example.com/tool","query":"What is on the page?"}"#.to_string(),
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
        },
    )
    .await
    .unwrap();
    assert!(!result.is_error);
    assert!(result.text.contains("Tool excerpt") && result.text.contains("not found"));
    assert_eq!(result.data["provider_request_id"], "extract_tool");

    let empty_err = ParallelExtractRequest::from_tool_arguments(&json!({ "objective": "x" }))
        .unwrap_err()
        .to_string();
    assert!(empty_err.contains("at least one url"));
}

fn test_client(server: &MockSearchServer) -> ParallelSearchClient {
    ParallelSearchClient::new(
        ParallelSearchConfig::new("secret-test-key").with_base_url(server.base_url()),
    )
    .unwrap()
}
