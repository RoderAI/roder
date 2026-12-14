//! Exercise the actual agent tool path on a disposable Flash sandbox.
use super::*;
use roder_api::tools::{ToolCall, ToolExecutionContext, ToolExecutor};
use roder_ext_mcp::McpRemoteTool;

#[tokio::test]
#[ignore = "requires a disposable sandbox created in Flash and RODER_LIVE_COMPUTE_SANDBOX_ID"]
async fn round_trip() -> Result<()> {
    let id = std::env::var("RODER_LIVE_COMPUTE_SANDBOX_ID")?;
    let client = McpHttpClient::new(config().expect("ComputeSDK key required"))?;
    let descriptors = client.list_tools().await?;
    let invoke = async |name: &str, arguments: Value| -> Result<String> {
        let descriptor = descriptors
            .iter()
            .find(|d| d.name == name)
            .expect("missing sandbox tool");
        let tool = McpRemoteTool::new(client.clone(), descriptor.clone());
        let ctx = ToolExecutionContext::new(
            "compute-live",
            "turn",
            roder_api::policy_mode::PolicyMode::Bypass,
        );
        let result = tool
            .execute(
                ctx,
                ToolCall {
                    thread_id: "compute-live".into(),
                    turn_id: "turn".into(),
                    id: name.into(),
                    name: tool.spec().name,
                    raw_arguments: arguments.to_string(),
                    arguments,
                },
            )
            .await?;
        ensure!(!result.is_error, "{name} failed");
        Ok(result.text)
    };
    let details = invoke("get_sandbox", json!({"id":id})).await?;
    ensure!(
        details.contains("Roder Flash") && details.contains(&id),
        "Expected a Flash sandbox"
    );
    let path = format!("/tmp/roder-live-{}.txt", std::process::id());
    invoke(
        "write_file",
        json!({"id":id,"path":path,"content":"flash-round-trip"}),
    )
    .await?;
    let read = invoke("read_file", json!({"id":id,"path":path})).await?;
    ensure!(read.contains("flash-round-trip"), "Unexpected file content");
    let output = invoke(
        "run_command",
        json!({"id":id,"command":format!("tr a-z A-Z < {path}")}),
    )
    .await?;
    ensure!(
        output.contains("FLASH-ROUND-TRIP"),
        "Unexpected command output"
    );
    Ok(())
}
