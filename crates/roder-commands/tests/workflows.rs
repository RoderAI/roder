use roder_api::dynamic_workflows::WorkflowScriptSourceKind;
use roder_commands::{CommandSource, CommandsRegistry};
use roder_dynamic_workflows::parse_workflow_script;

fn registry(names: &[&str]) -> CommandsRegistry {
    let scripts = names.iter().map(|name| {
        let source = format!("/**\n---\nname: {name}\ndescription: Mine\n---\n*/");
        parse_workflow_script(&source, WorkflowScriptSourceKind::Workspace, None).unwrap()
    });
    CommandsRegistry::from_directories([])
        .unwrap()
        .with_workflows(scripts)
}

#[test]
fn saved_workflows_become_commands() {
    let registry = registry(&["audit"]);
    let audit = registry.get("audit").unwrap();
    assert_eq!(audit.source, CommandSource::Workspace);
    assert_eq!(audit.description.as_deref(), Some("Mine"));
    assert!(audit.body.contains("`workflow` tool"));
    assert!(registry.get("deep-research").unwrap().workflow.is_some());
}

#[test]
fn a_workflow_never_replaces_another_command() {
    let registry = registry(&["review", "deep-research"]);
    assert!(registry.get("review").unwrap().workflow.is_none());
    assert_eq!(
        registry.get("deep-research").unwrap().source,
        CommandSource::BuiltIn
    );
}
