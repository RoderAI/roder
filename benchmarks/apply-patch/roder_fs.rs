use std::io::{self, Read};
use std::sync::Arc;

use roder_api::policy_mode::PolicyMode;
use roder_tools::{
    BuiltinCodingToolsContributor, LocalWorkspaceHandle, ToolCall, ToolContributor,
    ToolExecutionContext, ToolPathScope, ToolRegistry,
};
use serde_json::json;

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    let mut patch = String::new();
    io::stdin().read_to_string(&mut patch)?;
    let root = std::env::current_dir()?;
    if std::env::args().nth(1).as_deref() == Some("--fs-only") {
        let outcome = roder_edit_core::patch::apply_codex_patch_to_workspace(&root, &patch)?;
        println!("{}", outcome.summary);
        return Ok(());
    }

    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new_with_path_scope(&root, ToolPathScope::Workspace)?
        .contribute(&mut registry)?;
    let tool = registry.get("apply_patch").expect("built-in apply_patch");
    let context = ToolExecutionContext::new("benchmark", "benchmark", PolicyMode::Default)
        .with_workspace_handle(Arc::new(LocalWorkspaceHandle::new(root)));
    let call = ToolCall {
        id: "benchmark".into(),
        name: "apply_patch".into(),
        arguments: json!({"patch": patch}),
        raw_arguments: String::new(),
        thread_id: context.thread_id.clone(),
        turn_id: context.turn_id.clone(),
    };
    let result = tool.execute(context, call).await?;
    if result.is_error {
        anyhow::bail!("{}", result.text);
    }
    // The tool has already constructed its structured result. Do not add
    // serialization or transport overhead that a local tool call lacks.
    println!("{}", result.text);
    Ok(())
}
