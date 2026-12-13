use super::*;

#[test]
fn snapshots_do_not_move_local_edits_to_other_rows() {
    let mut model = Model::default();
    let rows = json!([{"title":"first"}, {"title":"second"}]);
    model.patch("/rows", Some(rows)).unwrap();
    model.edit("/rows/1/title", json!("mine")).unwrap();
    let edited = model.data["rows"].clone();
    for snapshot in [
        json!({"status":"ready"}),
        json!({"status":"ready","rows":[]}),
        json!({"status":"ready","rows":[{"title":"second"},{"title":"first"}]}),
    ] {
        model.patch("/", Some(snapshot)).unwrap();
        assert_eq!(model.data["rows"], edited);
        assert_eq!(model.data["status"], "ready");
    }
    model.patch("/rows", Some(json!([]))).unwrap();
    assert_eq!(model.data["rows"], edited);
    model.patch("/rows/0/title", Some(json!("new"))).unwrap();
    model
        .patch("/rows/1", Some(json!({"title":"old","done":true})))
        .unwrap();
    assert_eq!(
        model.data["rows"],
        json!([{"title":"new"},{"title":"mine","done":true}])
    );
}

#[test]
fn cleared_properties_stay_removed_during_agent_updates() {
    let mut model = Model::default();
    model.patch("/message", Some(json!("before"))).unwrap();
    model.set_data("/message", Value::Null).unwrap();
    assert!(model.data.get("message").is_none());
    model.patch("/message", Some(json!("after"))).unwrap();
    assert!(model.data.get("message").is_none());
    model
        .patch("/", Some(json!({"message":"after","other":3})))
        .unwrap();
    assert_eq!(model.data, json!({"other":3}));
    model.set_data("/message", json!("mine")).unwrap();
    assert_eq!(model.data["message"], "mine");
}

#[test]
fn local_array_deletions_rebase_edits_and_allow_updates_to_shifted_rows() {
    let mut model = Model::default();
    model
        .patch("/rows", Some(json!(["first", "second"])))
        .unwrap();
    model.set_data("/rows/-", json!("mine")).unwrap();
    model.patch("/rows/2", Some(json!("other"))).unwrap();
    let removal = model.set_data("/rows/0", Value::Null).unwrap().unwrap();
    assert_eq!(removal.rebase("/rows/0".into()), None);
    assert_eq!(removal.rebase("/rows/1".into()), Some("/rows/0".into()));
    model.patch("/rows/0", Some(json!("new"))).unwrap();
    model.patch("/rows/1", Some(json!("other"))).unwrap();
    assert_eq!(model.data["rows"], json!(["new", "mine"]));
}

#[test]
fn incompatible_parent_updates_keep_edits_and_accept_other_changes() {
    let mut model = Model::default();
    model.edit("/order/customer/name", json!("mine")).unwrap();
    model.patch("/order/customer", Some(json!(42))).unwrap();
    assert_eq!(model.data["order"]["customer"]["name"], "mine");
    model
        .patch(
            "/",
            Some(json!({"order":{"customer":[],"total":9},"status":"ready"})),
        )
        .unwrap();
    assert_eq!(
        model.data,
        json!({"order":{"customer":{"name":"mine"},"total":9},"status":"ready"})
    );
}

#[test]
fn deleting_a_row_keeps_the_list_through_snapshots_without_locking_survivors() {
    let mut model = Model::default();
    let original = json!(["first", "second"]);
    model.patch("/rows", Some(original.clone())).unwrap();
    model.set_data("/rows/0", Value::Null).unwrap();
    model.patch("/rows", Some(original.clone())).unwrap();
    assert_eq!(model.data["rows"], json!(["second"]));
    model.patch("/rows/0", Some(json!("updated"))).unwrap();
    model
        .patch("/", Some(json!({"rows":original, "status":"ready"})))
        .unwrap();
    assert_eq!(model.data, json!({"rows":["updated"],"status":"ready"}));
}

#[test]
fn list_deletions_follow_parent_rows_when_indices_change() {
    let mut model = Model::default();
    model
        .patch("/rows", Some(json!([{}, {"tags":["old"]}])))
        .unwrap();
    model.set_data("/rows/1/tags/0", Value::Null).unwrap();
    model.patch("/rows/0", None).unwrap();
    model
        .patch("/rows/0", Some(json!({"tags":["old"], "id":2})))
        .unwrap();
    assert_eq!(model.data["rows"], json!([{"tags":[], "id":2}]));
}
