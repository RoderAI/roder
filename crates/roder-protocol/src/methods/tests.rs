use std::collections::BTreeSet;

use super::*;

#[test]
fn method_manifest_is_sorted_and_unique() {
    let methods = app_server_method_specs();
    let names = methods.iter().map(|spec| spec.method).collect::<Vec<_>>();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    assert_eq!(names, sorted);

    let unique = names.iter().copied().collect::<BTreeSet<_>>();
    assert_eq!(unique.len(), names.len());

    let raw_count =
        catalog_core::CORE_METHOD_SPECS.len() + catalog_features::FEATURE_METHOD_SPECS.len();
    assert_eq!(unique.len(), raw_count);
}

#[test]
fn method_manifest_covers_broad_app_server_surface() {
    let methods = app_server_method_specs()
        .iter()
        .map(|spec| spec.method)
        .collect::<BTreeSet<_>>();
    for required in [
        "providers/list",
        "settings/get",
        "thread/start",
        "turn/start",
        "thread/resolve_approval",
        "tools/call",
        "commands/list",
        "tasks/submit",
        "webwright/prepare",
        "team/member/message",
        "plan/review/comment",
        "hunk/rollback",
        "workflow/scan",
        "workflows/start",
        "marketplaces/search",
        "plugins/install",
        "packages/install",
        "packages/list",
        "media/list",
        "memory/query",
        "automations/list",
        "processes/list",
        "speech/providers/list",
        "speech/synthesis/providers/list",
        "speech/synthesize",
        "speech/transcribe",
        "vcs/status",
        "vcs/select",
        "workspace/files/children",
        "workspace/files/query",
        "workspace/files/read",
        "workspace/files/rebuild",
        "workspace/files/status",
    ] {
        assert!(methods.contains(required), "missing {required}");
    }
    assert!(!methods.contains("vcs/extras/list"));
}

#[test]
fn method_manifest_uses_canonical_vcs_type_names() {
    let manifest = app_server_method_manifest();
    let status = manifest
        .methods
        .iter()
        .find(|method| method.method == "vcs/status")
        .expect("vcs/status method");
    assert_eq!(status.params_type, "VcsWorkspaceParams");
    assert_eq!(status.result_type, "VcsStatus");

    let select = manifest
        .methods
        .iter()
        .find(|method| method.method == "vcs/select")
        .expect("vcs/select method");
    assert_eq!(select.params_type, "VcsSelectionParams");
    assert_eq!(select.result_type, "VcsOperationResult");
}

#[test]
fn method_manifest_records_subscription_notifications() {
    let methods = app_server_method_specs();
    let processes = methods
        .iter()
        .find(|spec| spec.method == "processes/subscribe")
        .expect("processes subscribe spec");
    assert_eq!(processes.notifications, ["processes/changed"]);

    let tasks = methods
        .iter()
        .find(|spec| spec.method == "tasks/subscribe")
        .expect("tasks subscribe spec");
    assert!(tasks.notifications.contains(&"task.started"));
    assert!(tasks.notifications.contains(&"task.completed"));

    let workflows_start = methods
        .iter()
        .find(|spec| spec.method == "workflows/start")
        .expect("workflows start spec");
    assert!(workflows_start.notifications.contains(&"workflows/started"));
    assert!(
        workflows_start
            .notifications
            .contains(&"workflows/approvalRequested")
    );

    let workspace_files_rebuild = methods
        .iter()
        .find(|spec| spec.method == "workspace/files/rebuild")
        .expect("workspace files rebuild spec");
    assert_eq!(
        workspace_files_rebuild.notifications,
        ["workspace/files/statusChanged"]
    );
}

#[test]
fn rpc_method_macro_builds_matching_spec() {
    crate::define_rpc_method! {
        struct ThreadStartMethod {
            name: "thread/start",
            group: "thread",
            effect: LocalState,
            idempotency: NonIdempotent,
            notifications: ["thread/started"],
            params: crate::ThreadStartParams,
            result: crate::ThreadStartResult,
        }
    }

    let spec = ThreadStartMethod::spec();
    assert_eq!(spec.method, "thread/start");
    assert_eq!(spec.params_type, "ThreadStartParams");
    assert_eq!(spec.result_type, "ThreadStartResult");
    assert_eq!(spec.notifications, ["thread/started"]);
}
