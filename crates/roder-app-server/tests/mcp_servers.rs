//! The `mcp/servers/*` methods against a real manager and no network.

use std::path::Path;
use std::sync::Arc;

use roder_api::extension::ExtensionRegistryBuilder;
use roder_app_server::AppServer;
use roder_core::fake_provider::FakeInferenceEngine;
use roder_core::{Runtime, RuntimeConfig};
use roder_ext_mcp::{McpManager, McpManagerConfig, McpManagerExtension};
use roder_protocol::{JsonRpcRequest, JsonRpcResponse};
use serde_json::{Value, json};

fn server(home: Option<&Path>) -> AppServer {
    let mut builder = ExtensionRegistryBuilder::new();
    builder.inference_engine(Arc::new(FakeInferenceEngine));
    if let Some(home) = home {
        let manager = McpManager::new(McpManagerConfig {
            config_dir: home.join("config"),
            auth_dir: home.join("auth"),
            workspace: None,
            built_in: Vec::new(),
        });
        builder.install(McpManagerExtension(manager)).unwrap();
    }
    let runtime = Runtime::new(builder.build().unwrap(), RuntimeConfig::default()).unwrap();
    AppServer::new(Arc::new(runtime))
}

async fn call(server: &AppServer, method: &str, params: Option<Value>) -> JsonRpcResponse {
    server
        .handle_request(JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(1)),
            method: method.into(),
            params,
        })
        .await
}

#[tokio::test]
async fn servers_can_be_added_switched_off_and_removed() {
    let home = tempfile::tempdir().unwrap();
    let server = server(Some(home.path()));
    let config = json!({ "command": "no-such-program", "env": { "API_KEY": "hunter2" } });
    let params = json!({ "name": "demo", "config": config });
    let added = call(&server, "mcp/servers/add", Some(params)).await;
    let added = added.result.unwrap();
    assert_eq!(added["servers"][0]["name"], "demo");
    assert_eq!(added["servers"][0]["source"], "user");
    assert_eq!(added["servers"][0]["variables"], json!(["API_KEY"]));
    assert!(!added.to_string().contains("hunter2"));

    let params = json!({ "name": "demo", "enabled": false });
    let off = call(&server, "mcp/servers/setEnabled", Some(params)).await;
    assert_eq!(off.result.unwrap()["servers"][0]["status"], "disabled");

    let params = json!({ "name": "demo" });
    let login = call(&server, "mcp/servers/login", Some(params.clone())).await;
    assert!(login.error.unwrap().message.contains("enable it"));

    let removed = call(&server, "mcp/servers/remove", Some(params.clone())).await;
    assert_eq!(removed.result.unwrap()["servers"], json!([]));
    let again = call(&server, "mcp/servers/remove", Some(params)).await;
    assert!(again.error.unwrap().message.contains("no MCP server"));
}

#[tokio::test]
async fn a_roder_with_fixed_servers_says_they_are_not_managed() {
    let response = call(&server(None), "mcp/servers/list", None).await;
    let error = response.error.unwrap().message;
    assert!(error.contains("does not manage MCP servers"), "{error}");
}
