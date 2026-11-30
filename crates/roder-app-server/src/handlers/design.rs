use crate::router::RpcRouter;

pub(crate) fn register(router: &mut RpcRouter) {
    router
        .typed("design/get_editor_state", |s, p| {
            Box::pin(s.handle_design_get_editor_state(p))
        })
        .typed("design/read", |s, p| Box::pin(s.handle_design_read(p)))
        .typed("design/batch_get", |s, p| {
            Box::pin(s.handle_design_batch_get(p))
        })
        .typed("design/get_variables", |s, p| {
            Box::pin(s.handle_design_get_variables(p))
        })
        .typed("design/set_variables", |s, p| {
            Box::pin(s.handle_design_set_variables(p))
        })
        .typed("design/set_selection", |s, p| {
            Box::pin(s.handle_design_set_selection(p))
        })
        .typed("design/snapshot_layout", |s, p| {
            Box::pin(s.handle_design_snapshot_layout(p))
        })
        .typed("design/get_guidelines", |s, p| {
            Box::pin(s.handle_design_get_guidelines(p))
        })
        .typed("design/spawn_agents", |s, p| {
            Box::pin(s.handle_design_spawn_agents(p))
        })
        .typed("design/export_nodes", |s, p| {
            Box::pin(s.handle_design_export_nodes(p))
        })
        .typed("design/get_screenshot", |s, p| {
            Box::pin(s.handle_design_get_screenshot(p))
        })
        .typed("design/patch", |s, p| Box::pin(s.handle_design_patch(p)));
}
