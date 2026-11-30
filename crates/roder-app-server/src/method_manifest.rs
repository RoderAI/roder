use std::collections::BTreeSet;

use roder_protocol::methods::app_server_method_specs;

#[test]
fn method_manifest_matches_handlers() {
    let handled = crate::handlers::default_router().registered_methods();
    let manifest = app_server_method_specs()
        .iter()
        .map(|spec| spec.method)
        .collect::<BTreeSet<_>>();

    let missing = handled.difference(&manifest).copied().collect::<Vec<_>>();
    assert!(
        missing.is_empty(),
        "methods missing from manifest: {missing:?}"
    );
}
