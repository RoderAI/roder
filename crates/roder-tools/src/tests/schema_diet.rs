//! The advertised schemas are part of every request's static prefix, so these tests pin the
//! facts that must stay shared and the size the file, search, goal and discovery tools may use.

use serde_json::Value;

use super::test_workspace;
use crate::schema_text::{PAGE_OFFSET, PATH_FORMS};
use crate::*;

fn registry() -> (ToolRegistry, std::path::PathBuf) {
    let root = test_workspace("schema-diet");
    let mut registry = ToolRegistry::default();
    BuiltinCodingToolsContributor::new(root.clone())
        .unwrap()
        .contribute(&mut registry)
        .unwrap();
    (registry, root)
}

fn description<'a>(spec: &'a ToolSpec, pointer: &str) -> &'a str {
    spec.parameters
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("{} has no {pointer}", spec.name))
}

fn has_key(value: &Value, key: &str) -> bool {
    match value {
        Value::Object(map) => map
            .iter()
            .any(|(name, value)| name == key || has_key(value, key)),
        Value::Array(items) => items.iter().any(|item| has_key(item, key)),
        _ => false,
    }
}

#[test]
fn schemas_carry_no_internal_metadata() {
    let (registry, root) = registry();
    for spec in registry.specs() {
        assert!(!has_key(&spec.parameters, "x-roder"), "{}", spec.name);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn repeated_parameter_facts_use_one_wording() {
    let (registry, root) = registry();
    let spec = |name: &str| registry.get(name).unwrap().spec();

    let formats = ["grep", "glob", "list_files", "read_file"].map(|name| {
        description(&spec(name), "/properties/response_format/description").to_string()
    });
    assert!(formats.iter().all(|format| format == &formats[0]));
    assert!(formats[0].contains("240"), "{}", formats[0]);

    for name in ["read_file", "list_files", "view_image"] {
        assert_eq!(
            description(&spec(name), "/properties/path/description"),
            PATH_FORMS
        );
    }
    assert!(description(&spec("grep"), "/properties/path/description").ends_with(PATH_FORMS));
    for name in ["grep", "glob", "list_files"] {
        assert_eq!(
            description(&spec(name), "/properties/offset/description"),
            PAGE_OFFSET
        );
    }
    // Path forms live on the parameter only, not repeated in the tool description.
    for name in ["grep", "read_file", "list_files", "view_image"] {
        assert!(!spec(name).description.contains("workspace://"), "{name}");
    }
    let _ = std::fs::remove_dir_all(root);
}

/// Name, description and compact parameter JSON: 8,155 characters before the schema diet,
/// 5,269 after.
#[test]
fn trimmed_tool_schemas_stay_within_budget() {
    let (registry, root) = registry();
    let names = [
        "grep",
        "glob",
        "read_file",
        "list_files",
        "view_image",
        "get_goal",
        "create_goal",
        "update_goal",
        "discovery.list",
        "discovery.search",
        "discovery.read",
        "media_attach",
    ];
    let chars: usize = names
        .iter()
        .map(|name| {
            let spec = registry.get(name).unwrap().spec();
            spec.name.len()
                + spec.description.len()
                + serde_json::to_string(&spec.parameters).unwrap().len()
        })
        .sum();
    assert!(chars <= 5_600, "trimmed tool schemas: {chars} chars");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn goal_tools_keep_their_parameters_and_status_semantics() {
    let (registry, root) = registry();
    let update = registry.get("update_goal").unwrap().spec();
    assert_eq!(
        update.parameters.pointer("/properties/status/enum"),
        Some(&serde_json::json!(["complete", "blocked", "paused"]))
    );
    assert!(update.description.contains("three consecutive goal turns"));
    let create = registry.get("create_goal").unwrap().spec();
    assert!(create.parameters.pointer("/properties/objective").is_some());
    assert_eq!(
        create
            .parameters
            .pointer("/properties/token_budget/minimum"),
        Some(&serde_json::json!(1))
    );
    let _ = std::fs::remove_dir_all(root);
}
