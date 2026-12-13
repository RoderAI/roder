use super::*;

fn create(id: &str) -> Value {
    json!({"version":"1.0","createSurface":{"surfaceId":id,"dataModel":{"name":"Original"}}})
}

fn patch(id: &str, path: &str, value: Value) -> Value {
    json!({"version":"1.0","updateDataModel":{"surfaceId":id,"path":path,"value":value}})
}

fn components(nodes: Value) -> Value {
    json!({"version":"1.0","updateComponents":{"surfaceId":"s","components":nodes}})
}

#[test]
fn multiple_surfaces_use_distinct_models_and_reject_partial_batches() {
    let mut doc = Document::default();
    assert!(doc.apply(&patch("s", "/x", json!(0))).is_err());
    doc.apply(&json!([create("s"), create("t")])).unwrap();
    assert!(
        doc.apply(&json!([
            patch("s", "/name", json!("rollback")),
            create("s")
        ]))
        .is_err()
    );
    assert_eq!(doc.surface("s").unwrap().data()["name"], "Original");
    doc.apply(&patch("s", "/name", json!("changed"))).unwrap();
    assert_eq!(doc.surface("t").unwrap().data()["name"], "Original");
    doc.apply(&json!({"version":"1.0","deleteSurface":{"surfaceId":"t"}}))
        .unwrap();
    assert_eq!(doc.surfaces().len(), 1);
    assert!(doc.surface("t").is_none());
}

#[test]
fn streamed_frames_are_committed_once_including_split_multiline_json() {
    let head = create("s").to_string();
    let tail = serde_json::to_string_pretty(&components(
        json!([{"id":"root","component":"Text","text":{"@path":"/name"}}]),
    ))
    .unwrap();
    let full = format!("{head}\n{tail}");
    let mut doc = Document::default();
    let n = doc.append_json(&full[..full.len() - 2], true).unwrap();
    assert_eq!(n, head.len());
    assert!(doc.surface("s").unwrap().component("root").is_none());
    assert_eq!(doc.append_json(&full[n..], false).unwrap(), full.len() - n);
    assert_eq!(
        doc.surface("s").unwrap().props("root", "").unwrap()["text"],
        "Original"
    );
    assert!(Document::from_json(&full[..full.len() - 1]).is_err());
}

#[test]
fn forward_references_are_valid_but_loops_and_unknown_widgets_are_not() {
    let mut doc = Document::default();
    doc.apply(&create("s")).unwrap();
    doc.apply(&components(
        json!([{"id":"root","component":"Card","child":"target"}]),
    ))
    .unwrap();
    for node in [
        json!({"id":"target","component":"Column","children":{"componentId":"root","path":"/rows"}}),
        json!({"id":"target","component":"Tabs","tabs":[{"title":"loop","child":"root"}]}),
        json!({"id":"target","component":"HtmlView","html":"<b>unsupported</b>"}),
        json!({"id":"target","component":"Button","action":{"name":"old"}}),
    ] {
        assert!(doc.apply(&components(json!([node]))).is_err());
    }
    assert!(doc.surface("s").unwrap().component("target").is_none());
    doc.apply(&components(
        json!([{"id":"target","component":"Text","text":"ok"}]),
    ))
    .unwrap();
    doc.apply(&components(
        json!([{"id":"target","component":"Text","text":"updated"}]),
    ))
    .unwrap();
    assert_eq!(doc.surface("s").unwrap().components.len(), 2);
}

#[test]
fn template_edits_and_event_context_follow_array_deletions() {
    let mut doc = Document::default();
    doc.apply(&json!([create("s"),patch("s","/rows",json!([{"title":"0"},{"title":"1"}])),
        components(json!([{"id":"root","component":"List","children":{"componentId":"field","path":"/rows"}},
        {"id":"field","component":"TextField","value":{"@path":"title"}}]))])).unwrap();
    doc.surface_mut("s")
        .unwrap()
        .edit("field", "/rows/1", "value", json!("mine"))
        .unwrap();
    doc.apply(&patch("s", "/rows/0", Value::Null)).unwrap();
    doc.apply(&patch("s", "/rows/0/title", json!("agent")))
        .unwrap();
    doc.apply(&patch("s", "/rows/0", json!({"title":"new","other":3})))
        .unwrap();
    let s = doc.surface("s").unwrap();
    assert!(s.touched("field", "/rows/0"));
    assert_eq!(s.data()["rows"], json!([{"title":"mine","other":3}]));
    let event=s.event("button","/rows/0",&json!({"name":"select","userMessage":{"@path":"title"},"context":{"title":{"@path":"title"},"index":{"@call":"@index"}}})).unwrap();
    assert_eq!(event.message["version"], "1.0");
    assert_eq!(event.message["action"]["userMessage"], "mine");
    assert_eq!(
        event.message["action"]["context"],
        json!({"title":"mine","index":0})
    );
    assert_eq!(event.message["action"]["sourceComponentId"], "button");
    assert!(event.data_model.is_none());
}

#[test]
fn pointers_support_escaped_keys_and_preserve_siblings() {
    let mut doc = Document::default();
    doc.apply(&json!([create("s"), patch("s", "/a~1b/~0", json!(7))]))
        .unwrap();
    assert_eq!(doc.surface("s").unwrap().data()["a/b"]["~"], 7);
    assert!(
        doc.apply(&patch("s", "/a~1b/~0/invalid", json!(1)))
            .is_err()
    );
    doc.apply(&patch("s", "/a~1b/~0", Value::Null)).unwrap();
    assert_eq!(
        doc.surface("s").unwrap().data(),
        &json!({"name":"Original","a/b":{}})
    );
}

#[test]
fn basic_button_uses_its_catalog_and_opted_in_model_snapshot() {
    let mut doc = Document::default();
    let button = json!({"id":"root","component":"Button","child":"title",
        "action":{"event":{"name":"apply","context":{"name":{"@path":"/name"}}}}});
    let controls = components(json!([button, {"id":"title","component":"Text","text":"Apply"}]));
    assert!(doc.apply(&json!([create("s"), controls])).is_err());
    let mut start = create("s");
    start["createSurface"]["catalogId"] = json!(wire::BASIC_CATALOG);
    start["createSurface"]["sendDataModel"] = json!(true);
    doc.apply(&json!([start, controls])).unwrap();
    let s = doc.surface_mut("s").unwrap();
    s.set_data("/name", json!("Updated")).unwrap();
    let event = &s.component("root").unwrap()["action"]["event"];
    let outgoing = s.event("root", "", event).unwrap();
    assert_eq!(
        outgoing.message["action"]["context"],
        json!({"name":"Updated"})
    );
    s.set_data("/name", Value::Null).unwrap();
    assert_eq!(outgoing.data_model.unwrap(), json!({"name":"Updated"}));
    assert_eq!(s.data(), &json!({}));
}

#[test]
fn local_edits_have_a_budget_and_respect_removed_properties() {
    let mut doc = Document::default();
    let input = json!({"id":"root","component":"TextField","value":"original"});
    doc.apply(&json!([create("s"), components(json!([input]))]))
        .unwrap();
    let s = doc.surface_mut("s").unwrap();
    s.edit("root", "", "value", json!("typed")).unwrap();
    assert!(
        s.edit("root", "", "value", json!("x".repeat(1024 * 1024)))
            .is_err()
    );
    assert_eq!(s.props("root", "").unwrap()["value"], "typed");
    doc.apply(&components(
        json!([{"id":"root","component":"TextField","label":"New"}]),
    ))
    .unwrap();
    assert!(
        doc.surface("s")
            .unwrap()
            .props("root", "")
            .unwrap()
            .get("value")
            .is_none()
    );
}
