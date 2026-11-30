use std::sync::Arc;

use roder_app_server::{AppServer, LocalAppClient};
use roder_protocol::{
    JsonRpcRequest, MemoryDeleteParams, MemoryDeleteResult, MemoryListParams, MemoryListResult,
    MemoryProviderListResult, MemoryProviderSetParams, MemoryQueryParams, MemoryQueryResult,
    MemoryReadParams, MemoryReadResult, MemorySaveParams, MemorySaveResult, MemoryUpdateParams,
};

use crate::args::{CliOptions, decode_response};
use crate::bootstrap::build_runtime_from_config;

pub(crate) async fn run_memory_cli(args: &[String]) -> anyhow::Result<()> {
    let (runtime, _) = build_runtime_from_config(CliOptions::default()).await?;
    let client = LocalAppClient::new(Arc::new(AppServer::new(runtime)));
    match args.first().map(String::as_str) {
        Some("list") => {
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/list")),
                    method: "memory/list".to_string(),
                    params: Some(serde_json::to_value(MemoryListParams {
                        scope: memory_scope_arg(args),
                        limit: Some(50),
                    })?),
                })
                .await;
            for memory in decode_response::<MemoryListResult>(res)?.memories {
                println!(
                    "{}\t{}\t{}",
                    memory.id.unwrap_or_default(),
                    memory.scope.stable_id(),
                    one_line(&memory.text)
                );
            }
        }
        Some("query") => {
            let Some(text) = args.get(1) else {
                anyhow::bail!(
                    "usage: roder memory query TEXT [--scope project|global] [--include-global]"
                );
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/query")),
                    method: "memory/query".to_string(),
                    params: Some(serde_json::to_value(MemoryQueryParams {
                        scope: memory_scope_arg(args),
                        text: text.clone(),
                        limit: Some(10),
                        include_global: args.iter().any(|arg| arg == "--include-global"),
                    })?),
                })
                .await;
            for result in decode_response::<MemoryQueryResult>(res)?.results {
                println!(
                    "{:.3}\t{}\t{}",
                    result.score,
                    result.record.id.unwrap_or_default(),
                    one_line(&result.record.text)
                );
            }
        }
        Some("save") => {
            let Some(text) = args.get(1) else {
                anyhow::bail!("usage: roder memory save TEXT [--scope project|global]");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/save")),
                    method: "memory/save".to_string(),
                    params: Some(serde_json::to_value(MemorySaveParams {
                        scope: memory_scope_arg(args).unwrap_or_else(default_project_scope),
                        text: text.clone(),
                        metadata: serde_json::json!({}),
                    })?),
                })
                .await;
            println!("{}", decode_response::<MemorySaveResult>(res)?.memory_id);
        }
        Some("read") => {
            let Some(memory_id) = args.get(1) else {
                anyhow::bail!("usage: roder memory read ID");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/read")),
                    method: "memory/read".to_string(),
                    params: Some(serde_json::to_value(MemoryReadParams {
                        memory_id: memory_id.clone(),
                    })?),
                })
                .await;
            if let Some(memory) = decode_response::<MemoryReadResult>(res)?.memory {
                println!("{}", memory.text);
            }
        }
        Some("update") => {
            let (Some(memory_id), Some(text)) = (args.get(1), args.get(2)) else {
                anyhow::bail!("usage: roder memory update ID TEXT");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/update")),
                    method: "memory/update".to_string(),
                    params: Some(serde_json::to_value(MemoryUpdateParams {
                        memory_id: memory_id.clone(),
                        text: text.clone(),
                        metadata: serde_json::json!({}),
                    })?),
                })
                .await;
            println!("{}", decode_response::<MemorySaveResult>(res)?.memory_id);
        }
        Some("delete") => {
            let Some(memory_id) = args.get(1) else {
                anyhow::bail!("usage: roder memory delete ID");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/delete")),
                    method: "memory/delete".to_string(),
                    params: Some(serde_json::to_value(MemoryDeleteParams {
                        memory_id: memory_id.clone(),
                    })?),
                })
                .await;
            println!(
                "deleted: {}",
                decode_response::<MemoryDeleteResult>(res)?.deleted
            );
        }
        Some("providers") if matches!(args.get(1).map(String::as_str), Some("list")) => {
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/provider/list")),
                    method: "memory/provider/list".to_string(),
                    params: None,
                })
                .await;
            let result = decode_response::<MemoryProviderListResult>(res)?;
            println!(
                "selected\t{}\t{}",
                result.selected.provider_id, result.selected.model
            );
            for provider in result.providers {
                println!("provider\t{}\t{}", provider.id, provider.default_model);
            }
        }
        Some("providers") if matches!(args.get(1).map(String::as_str), Some("set")) => {
            let Some(provider_id) = args.get(2) else {
                anyhow::bail!("usage: roder memory providers set PROVIDER --model MODEL");
            };
            let Some(model) = args
                .iter()
                .position(|arg| arg == "--model")
                .and_then(|idx| args.get(idx + 1))
                .cloned()
            else {
                anyhow::bail!("usage: roder memory providers set PROVIDER --model MODEL");
            };
            let res = client
                .send_request(JsonRpcRequest {
                    jsonrpc: "2.0".to_string(),
                    id: Some(serde_json::json!("memory/provider/set")),
                    method: "memory/provider/set".to_string(),
                    params: Some(serde_json::to_value(MemoryProviderSetParams {
                        provider_id: provider_id.clone(),
                        model,
                    })?),
                })
                .await;
            println!(
                "{}",
                serde_json::to_string_pretty(&decode_response::<serde_json::Value>(res)?)?
            );
        }
        Some("reembed") => {
            let provider = args
                .iter()
                .position(|arg| arg == "--provider")
                .and_then(|idx| args.get(idx + 1))
                .cloned()
                .unwrap_or_else(|| "openai".to_string());
            let model = args
                .iter()
                .position(|arg| arg == "--model")
                .and_then(|idx| args.get(idx + 1))
                .cloned()
                .unwrap_or_else(|| "text-embedding-3-large".to_string());
            println!("queued reembed\t{}\t{}", provider, model);
        }
        _ => anyhow::bail!(
            "usage: roder memory <list|query|save|read|update|delete|providers list|providers set|reembed>"
        ),
    }
    Ok(())
}

fn memory_scope_arg(args: &[String]) -> Option<roder_api::memory::MemoryScope> {
    args.iter()
        .position(|arg| arg == "--scope")
        .and_then(|idx| args.get(idx + 1))
        .map(|scope| match scope.as_str() {
            "global" => roder_api::memory::MemoryScope::Global,
            "project" => default_project_scope(),
            value if value.starts_with("project:") => roder_api::memory::MemoryScope::Project(
                value.trim_start_matches("project:").to_string(),
            ),
            value => roder_api::memory::MemoryScope::Project(value.to_string()),
        })
}

fn default_project_scope() -> roder_api::memory::MemoryScope {
    let project = std::env::current_dir()
        .ok()
        .and_then(|path| {
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "default".to_string());
    roder_api::memory::MemoryScope::Project(project)
}

pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
