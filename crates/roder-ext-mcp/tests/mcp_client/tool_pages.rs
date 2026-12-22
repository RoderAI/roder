use roder_ext_mcp::{McpHttpClient, McpServerConfig};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::{read_http_request, rpc_result, write_response};

fn page(params: &Value) -> Value {
    match params["cursor"].as_str() {
        None => json!({"tools": [{"name": "first"}], "nextCursor": "p2"}),
        Some("p2") => json!({"tools": [{"name": "second"}, {"name": "first"}], "nextCursor": "p3"}),
        Some("p3") => json!({"tools": [{"name": "third"}]}),
        other => panic!("unexpected cursor {other:?}"),
    }
}

#[tokio::test]
async fn http_client_reads_every_page_of_tools() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                while let Some((_, body)) = read_http_request(&mut stream).await {
                    let message: Value = serde_json::from_str(&body).unwrap();
                    let result = match message["method"].as_str() {
                        Some("tools/list") => page(&message["params"]),
                        _ => json!({}),
                    };
                    write_response(&mut stream, 200, &rpc_result(message["id"].clone(), result))
                        .await;
                }
            });
        }
    });

    let client = McpHttpClient::new(McpServerConfig::new("paged", url)).unwrap();
    let names: Vec<_> = client
        .list_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|tool| tool.name)
        .collect();
    assert_eq!(names, ["first", "second", "third"]);
}
