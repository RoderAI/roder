use super::*;

#[test]
fn bindings_are_scoped_and_never_reinterpret_the_model() {
    let data = json!({"rows":[{"a/b":{"~key":"✓"},"literal":{"@path":"/secret"}}],"secret":42});
    let fields = json!({
        "item":{"@path":"a~1b/~0key"},
        "root":{"@path":"/secret"},
        "missing":{"@path":"missing"},
        "literal":{"@path":"literal"},
        "number":{"@call":"@index","args":{"offset":1}}
    });
    assert_eq!(
        resolve(&fields, &data, "/rows/0"),
        json!({
            "item":"✓","root":42,"missing":null,"literal":{"@path":"/secret"},"number":1
        })
    );
    assert_eq!(pointer("/", "rows"), "/rows");
    assert_eq!(pointer("/rows/0", ""), "/rows/0");
    assert!(resolve(&json!({"@call":"@index"}), &data, "").is_null());
}

fn call(name: &str, args: Value) -> Value {
    resolve(&json!({"@call":name,"args":args}), &Value::Null, "")
}

#[test]
fn action_arguments_wait_for_a_click() {
    let action = json!({"functionCall":{"@call":"setData","args":{
        "path":"/copy","value":{"@path":"/input"}
    }}});
    let node = json!({"component":"Button", "onClick":action});
    assert_eq!(resolve(&node, &json!({"input":"initial"}), ""), node);
    assert_eq!(
        resolve(
            &json!({"context":{"event":{"@path":"/input"}}}),
            &json!({"input":"edited"}),
            ""
        ),
        json!({"context":{"event":"edited"}})
    );
    assert_eq!(
        resolve(
            &action["functionCall"]["args"],
            &json!({"input":"edited"}),
            ""
        ),
        json!({"path":"/copy","value":"edited"})
    );
}

#[test]
fn format_scoped_templates_and_nested_named_calls() {
    let data = json!({"price":1234.25,"items":[{"label":"🍉"}]});
    let template = json!({"@call":"formatString","args":{
        "value":r"${@index}. ${label} ${formatCurrency(value: calc(expression: '2 * amount', amount: /price), currency: 'EUR')} \${literal} ${'a }'}"
    }});
    assert_eq!(
        resolve(&template, &data, "/items/0"),
        "0. 🍉 €2,468.50 ${literal} a }"
    );
    assert_eq!(
        call(
            "formatNumber",
            json!({"value":1234.2,"grouping":false,"decimals":2})
        ),
        "1234.20"
    );
    assert_eq!(
        call("formatCurrency", json!({"value":-10,"currency":"USD"})),
        "-$10.00"
    );
    assert_eq!(
        call(
            "formatDate",
            json!({"value":"2024-04-05T16:08","format":"EEE, MMM d 'at' h:mm a"})
        ),
        "Fri, Apr 5 at 4:08 PM"
    );
    assert_eq!(
        call(
            "pluralize",
            json!({"value":0,"one":"one","zero":"empty","other":"many"})
        ),
        "empty"
    );
}

#[test]
fn checks_use_validation_codes_and_first_blocking_message() {
    let checks = json!([
        {"condition":{"@path":"/advice"},"message":"hint"},
        {"condition":{"@call":"length","args":{"value":"abc","min":4}},"message":"Too short"},
        {"condition":{"@call":"numeric","args":{"value":"12","max":3}}},
        {"condition":{"@call":"required","args":{"value":null}}},
        {"condition":{"@call":"email","args":{"value":"person@example.org"}}},
        {"condition":{"@call":"regex","args":{"value":"abc","pattern":"["}}}
    ]);
    let checks = resolve(
        &checks,
        &json!({"advice":{"valid":false,"severity":"warning"}}),
        "",
    );
    let notice = validation(&checks).unwrap();
    assert!(notice.blocking);
    assert_eq!(notice.message, "Too short");
    assert_eq!(checks[1]["condition"]["code"], "tooShort");
    assert_eq!(checks[2]["condition"]["code"], "tooLarge");
    assert_eq!(checks[3]["condition"]["code"], "required");
    assert_eq!(checks[4]["condition"]["valid"], true);
    assert_eq!(checks[5]["condition"]["code"], "pattern");
    let hint =
        validation(&json!([{"condition":{"valid":false,"severity":"info","message":"Hint"}}]))
            .unwrap();
    assert!(!hint.blocking);
    assert_eq!(hint.message, "Hint");
    assert_eq!(
        call(
            "and",
            json!({"values":[true,{"@call":"required","args":{"value":false}},{"@call":"not","args":{"value":false}}]})
        ),
        true
    );
    assert_eq!(
        call(
            "or",
            json!({"values":[false,{"@call":"email","args":{"value":"abc"}}]})
        ),
        false
    );
}

#[test]
fn calculations_use_precedence_and_short_circuiting() {
    assert_eq!(
        call(
            "calc",
            json!({"expression":"seats * 29 * (annual ? 0.8 : 1)","seats":"5","annual":true})
        ),
        116
    );
    assert_eq!(
        call("calc", json!({"expression":"-2 ^ 2 + 2 ^ 3 ^ 2"})),
        508
    );
    assert_eq!(
        call("calc", json!({"expression":"false && 1 / 0 > 2 || true"})),
        true
    );
    assert_eq!(
        call(
            "calc",
            json!({"expression":"round(ln(e) + max(1, 2, 4), 1)"})
        ),
        5
    );
    assert_eq!(
        call(
            "calc",
            json!({"expression":"x == '3' ? 'M' + x : missing", "x":3})
        ),
        "M3"
    );
    assert!(call("calc", json!({"expression":"1 / 0"})).is_null());
    assert!(call("calc", json!({"expression":"arbitrary.call()"})).is_null());
}

#[test]
fn computed_series_preserve_value_types() {
    let series = call(
        "series",
        json!({
            "count":2,"start":3,"variable":"n","rate":2,
            "item":{"label":"Month ${n}","cost":"${n*rate}","flags":["${n > 3}"]}
        }),
    );
    assert_eq!(
        series,
        json!([{"label":"Month 3","cost":6,"flags":[false]},{"label":"Month 4","cost":8,"flags":[true]}])
    );
}

#[test]
fn series_preserve_quoted_braces_and_escaped_quotes() {
    let item = r#"Label ${i == 1 ? 'it\'s }' : "say \"}\""} ${i}"#;
    assert_eq!(
        call("series", json!({"count":2,"item":item})),
        json!(["Label it's } 1", "Label say \"}\" 2"])
    );
    assert!(call("series", json!({"count":1,"item":"${'unfinished }"})).is_null());
}

#[test]
fn budget_limits_and_no_effects() {
    assert!(call("series", json!({"item":0,"count":1001})).is_null());
    assert!(call("series", json!({"item":"a".repeat(8000),"count":1000})).is_null());
    assert!(call("calc", json!({"expression":"!".repeat(2400)+"false"})).is_null());
    assert!(call("formatString", json!({"value":"${formatNumber(3)}"})).is_null());
    let value = json!({"@call":"formatString","args":{"value":{"@path":"/loop"}}});
    assert!(resolve(&value, &json!({"loop":"${formatString(value: /loop)}"}), "").is_null());
    for name in ["setData", "openUrl", "unknown"] {
        assert!(
            call(
                name,
                json!({"url":"https://example.org","path":"/x","value":1})
            )
            .is_null()
        );
    }
}
