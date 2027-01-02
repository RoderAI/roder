//! Saved workflows as slash commands.

use roder_api::dynamic_workflows::{WorkflowScript, WorkflowScriptSourceKind};

use crate::spec::{CommandInclude, CommandSource, CommandSpec};

/// `None` for a script that was never saved, which has no command.
pub fn workflow_command(script: WorkflowScript) -> Option<CommandSpec> {
    let source = match script.source.kind {
        WorkflowScriptSourceKind::BuiltIn => CommandSource::BuiltIn,
        WorkflowScriptSourceKind::User => CommandSource::User,
        WorkflowScriptSourceKind::Workspace => CommandSource::Workspace,
        WorkflowScriptSourceKind::Generated => return None,
    };
    let name = script.name.clone();
    Some(CommandSpec {
        description: Some(script.description.clone()),
        argument_hint: Some("[text or JSON]".to_string()),
        allowed_tools: Vec::new(),
        model: None,
        agent: None,
        include: CommandInclude::default(),
        feature_skill_bindings: Vec::new(),
        // Clients that cannot start a workflow themselves send this instead.
        body: format!(
            "Run the saved workflow `{name}` with the `workflow` tool. Pass the text below as its \
             `arguments`, unchanged.\n\n{{{{arguments}}}}"
        ),
        path: script.source.path.as_ref().map(Into::into),
        workflow: Some(script),
        source,
        name,
    })
}
