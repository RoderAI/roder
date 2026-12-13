use super::*;
use serde_json::json;

fn create() -> Value {
    json!({"version":"1.0","createSurface":{"surfaceId":"s"}})
}

#[test]
fn create_can_bundle_schema_and_initial_data() {
    let nodes = json!([
        {"component":"List","id":"root","children":{"componentId":"row","path":"/items"}},
        {"component":"Text","id":"row","text":{"@path":"name"},
         "metadata":{"extensions":{"test":{"path":"/literal"}}}}
    ]);
    let model = json!({"items":[{"name":"North"}],"raw":{"path":"literal"}});
    let mut input = create();
    input["createSurface"]["catalogId"] = BASIC_CATALOG.into();
    input["createSurface"]["sendDataModel"] = true.into();
    input["createSurface"]["components"] = nodes.clone();
    input["createSurface"]["dataModel"] = model.clone();
    let ops = decode(&input).unwrap();
    assert!(matches!(&ops[..], [
        Operation::Create {id, catalog, send_data_model:true},
        Operation::Components {id: cid, components},
        Operation::Data {id: did, path, value:Some(data)}
    ] if id == "s" && cid == id && did == id && catalog == BASIC_CATALOG &&
        path == "/" && data == &model && nodes.as_array().unwrap() == components));
}

#[test]
fn render_ui_and_a2ui_activity_envelopes_are_equivalent() {
    let batch = json!([create(),{"version":"1.0","deleteSurface":{"surfaceId":"s"}}]);
    let args = json!({"target":"chat","operations":batch});
    let activity = json!({"a2ui_operations":batch});
    for input in [
        batch.clone(),
        json!({"messages":batch}),
        json!({"type":"function","function":{"name":"render_ui","arguments":args.to_string()}}),
        json!({"type":"TOOL_CALL_RESULT","content":activity.to_string()}),
        json!({"type":"ACTIVITY_SNAPSHOT","activityType":"a2ui-surface","content":activity}),
        json!({"type":"ACTIVITY_SNAPSHOT","activityType":"generative-ui-surface","content":args}),
    ] {
        assert!(matches!(&decode(&input).unwrap()[..],[
            Operation::Create{catalog,send_data_model:false,..},Operation::Delete{id}
        ] if catalog == STANDARD_CATALOG && id == "s"));
    }
}

#[test]
fn delta_preserves_escaped_pointers_and_null_deletes() {
    let op = json!({"version":"v1.0","updateDataModel":{"surfaceId":"s","path":"/one~1two/~0","value":null}});
    let mut envelope = json!({
        "type":"ACTIVITY_DELTA","activityType":"generative-ui-surface",
        "patch":[{"op":"add","path":"/operations/-","value":op},
                 {"op":"replace","path":"/status","value":"ready"}]
    });
    assert!(matches!(&decode(&envelope).unwrap()[..], [
        Operation::Data { id, path, value:None }
    ] if id == "s" && path == "/one~1two/~0"));
    envelope["patch"][0]["op"] = "replace".into();
    assert!(decode(&envelope).is_err());
}

#[test]
fn requires_v1_and_rejects_mixed_payloads() {
    for input in [
        json!({"version":"v0.9","createSurface":{"surfaceId":"s"}}),
        json!({"createSurface":{"surfaceId":"s"}}),
        json!({"operations":[create()],"a2uiSourceVersion":"0.9"}),
        json!({"version":"1.0","createSurface":{"surfaceId":"s","catalogId":"https://a2ui.org/specification/v0_9/basic_catalog.json"}}),
        json!({"name":"render_a2ui","arguments":{"operations":[create()]}}),
        json!({"version":"1.0","updateDataModel":{"surfaceId":"s","path":"/x"}}),
        json!({"version":"1.0","callRendererFunction":{"functionCallId":"c","callFunction":{"@call":"openUrl"}}}),
        json!({"version":"1.0","createSurface":{"surfaceId":"s"},"deleteSurface":{"surfaceId":"s"}}),
        json!([create(),{"version":"0.9","deleteSurface":{"surfaceId":"s"}}]),
    ] {
        assert!(decode(&input).is_err(), "unexpectedly accepted {input}");
    }
}

#[test]
fn rejects_ambiguous_nodes_and_bindings() {
    let mut input = create();
    for nodes in [
        json!([]),
        json!([{"id":"a","component":"Text"},{"id":"a","component":"Icon"}]),
        json!([{"id":"root","component":"Surface"}]),
        json!([{"id":"root","component":"Button","onClick":{"event":{"name":"save"},"functionCall":{"@call":"setData"}}}]),
        json!([{"id":"root","component":"Button","action":{"event":{"name":"save"},"functionCall":null}}]),
        json!([{"id":"root","component":"Text","text":{"path":"/x"}}]),
        json!([{"id":"root","component":"Text","text":{"call":"formatString","args":{}}}]),
        json!([{"id":"root","component":"Text","text":{"@path":"/x~2"}}]),
        json!([{"id":"root","component":"Text","text":{"@path":"/x","@call":"email"}}]),
        json!([{"id":"root","component":"Text","text":{"@call":"formatString","catalogId":"unregistered"}}]),
    ] {
        input["createSurface"]["components"] = nodes;
        assert!(decode(&input).is_err(), "unexpectedly accepted {input}");
    }
}

#[test]
fn oversized_or_deep_frames_fail_before_cloning() {
    let mut input = create();
    input["createSurface"]["dataModel"] = json!({"x":"a".repeat(2 * 1024 * 1024)});
    assert!(decode(&input).is_err());
    let mut deep = Value::Null;
    for _ in 0..50 {
        deep = Value::Array(vec![deep]);
    }
    input["createSurface"]["dataModel"]["x"] = deep;
    assert!(decode(&input).is_err());
}
