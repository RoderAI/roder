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
