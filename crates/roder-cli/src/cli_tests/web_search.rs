use std::sync::Arc;

use roder_app_server::AppServer;
use roder_protocol::JsonRpcRequest;
use serde_json::json;

#[tokio::test]
async fn settings_offer_only_the_search_providers_in_this_build() {
    let server = AppServer::new(Arc::new(roder_core::Runtime::fake().unwrap()));
    let request = |method: &str, params| JsonRpcRequest {
        jsonrpc: "2.0".into(),
        id: Some(json!(1)),
        method: method.into(),
        params,
    };
    let settings = server
        .handle_request(request("settings/get", None))
        .await
        .result
        .unwrap();
    let listed = settings["web_search"]["providers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|provider| provider["id"].as_str().unwrap())
        .collect::<Vec<_>>();

    let mut expected = Vec::new();
    for (id, built_in) in [
        (
            "firecrawl",
            cfg!(any(feature = "base", feature = "firecrawl-search")),
        ),
        ("tavily", true),
        (
            "perplexity",
            cfg!(any(feature = "base", feature = "perplexity-search")),
        ),
        (
            "parallel",
            cfg!(any(feature = "base", feature = "parallel-search")),
        ),
        ("synthetic", cfg!(feature = "synthetic-search")),
    ] {
        if built_in {
            expected.push(id);
            continue;
        }
        let error = server
            .handle_request(request(
                "settings/set_web_search",
                Some(json!({ "external_provider": id })),
            ))
            .await
            .error
            .unwrap();
        assert!(
            error.message.contains("not built into"),
            "{}",
            error.message
        );
    }
    assert_eq!(listed, expected);
}
