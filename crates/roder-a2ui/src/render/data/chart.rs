use super::*;
use serde_json::json;

fn series<'a>(p: &'a Value, data: &'a [Value], x: &str) -> Vec<(&'a str, &'a str)> {
    let mut keys = Vec::new();
    for spec in list(&p["series"]) {
        if let Some(key) = spec.as_str().or_else(|| spec["key"].as_str()) {
            keys.push((key, spec["label"].as_str().unwrap_or(key)));
        }
        if keys.len() >= MAX_COLS - 1 {
            break;
        }
    }
    if keys.is_empty() {
        for row in data {
            for (name, v) in row.as_object().into_iter().flatten() {
                if v.is_number() && name != x && !keys.iter().any(|(k, _)| *k == name) {
                    keys.push((name.as_str(), name.as_str()));
                    if keys.len() >= MAX_COLS - 1 {
                        return keys;
                    }
                }
            }
        }
    }
    keys
}

fn measure(p: &Value, v: &Value) -> String {
    let Some(mut n) = v.as_f64() else {
        return display(v);
    };
    let percent = p["format"] == "percent";
    if percent {
        n *= 100.;
        if !n.is_finite() {
            return display(v);
        }
    }
    let currency = p["format"] == "currency";
    let code = p["currency"]
        .as_str()
        .filter(|s| s.len() == 3)
        .unwrap_or("USD");
    let name = if currency {
        "formatCurrency"
    } else {
        "formatNumber"
    };
    let call = json!({"@call":name,"args":{"value":n,"currency":code}});
    let mut formatted = display(&crate::binding::resolve(&call, &Value::Null, ""));
    if percent {
        formatted.push('%');
    }
    formatted
}

pub(super) fn render(p: &Value, t: Theme) -> AnyElement {
    let rows = list(&p["data"]);
    let data = &rows[..rows.len().min(MAX_ROWS)];
    let mut plot = div()
        .id("chart")
        .role(Role::Figure)
        .flex()
        .flex_col()
        .w_full()
        .gap(px(8.))
        .when_some(p.get("title"), |d, v| {
            d.aria_label(display(v))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(display(v)))
        });
    let x = p["xKey"]
        .as_str()
        .or_else(|| {
            data.first()?
                .as_object()?
                .iter()
                .find(|(_, v)| v.is_string())
                .map(|(k, _)| k.as_str())
        })
        .unwrap_or("");
    let keys = series(p, data, x);
    if keys.is_empty() || data.is_empty() {
        return plot
            .child(div().text_color(t.muted).child("No data"))
            .into_any_element();
    }
    if rows.len() > MAX_ROWS {
        plot = plot.child(
            div()
                .text_size(px(12.))
                .text_color(t.muted)
                .child(format!("Showing {MAX_ROWS} of {} points", rows.len())),
        );
    }
    if p["chartType"].as_str().is_some_and(|kind| kind != "bar")
        || p["stacked"] == true
        || data.len() * keys.len() > 48
    {
        let headings = std::iter::once(if x.is_empty() { "#" } else { x })
            .chain(keys.iter().map(|(_, name)| *name))
            .collect::<Vec<_>>();
        let values = data
            .iter()
            .enumerate()
            .map(|(i, row)| {
                std::iter::once(if x.is_empty() {
                    (i + 1).to_string()
                } else {
                    display(&row[x])
                })
                .chain(keys.iter().map(|(key, _)| measure(p, &row[*key])))
                .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        return plot
            .child(table(&json!({"columns":headings,"rows":values}), t, vec![]))
            .into_any_element();
    }
    let (mut low, mut high) = (0f64, 0f64);
    for row in data {
        for (key, _) in &keys {
            if let Some(value) = row[*key].as_f64() {
                low = low.min(value);
                high = high.max(value);
            }
        }
    }
    let min = p["yAxis"]["min"].as_f64().unwrap_or(low);
    let max = p["yAxis"]["max"].as_f64().unwrap_or(high);
    let scale = |v: f64| {
        if max > min && (max - min).is_finite() {
            ((v - min) / (max - min)).clamp(0., 1.) as f32
        } else {
            0.
        }
    };
    let origin = scale(0.);
    let radius = number(&p["barRadius"], 3.).min(6.);
    for (i, row) in data.iter().enumerate() {
        for (j, (key, label)) in keys.iter().enumerate() {
            let Some(n) = row[*key].as_f64() else {
                continue;
            };
            let category = if x.is_empty() {
                (i + 1).to_string()
            } else {
                display(&row[x])
            };
            let caption = if keys.len() == 1 {
                category
            } else {
                format!(
                    "{category} · {}",
                    label.chars().take(80).collect::<String>()
                )
            };
            let end = scale(n);
            let color = t.accent.opacity(1. - (j % 4) as f32 * 0.15);
            let value = measure(p, &row[*key]);
            plot = plot.child(
                div()
                    .id(("bar", i * MAX_COLS + j))
                    .role(Role::Group)
                    .aria_label(format!(
                        "{caption}, {} {value}",
                        label.chars().take(80).collect::<String>()
                    ))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .w(relative(0.28))
                            .min_w_0()
                            .truncate()
                            .text_color(t.muted)
                            .child(caption),
                    )
                    .child(
                        div()
                            .flex_1()
                            .relative()
                            .h(px(10.))
                            .rounded(px(radius))
                            .bg(t.text.opacity(0.07))
                            .child(
                                div()
                                    .absolute()
                                    .h_full()
                                    .left(relative(origin.min(end)))
                                    .w(relative((end - origin).abs()))
                                    .rounded(px(radius))
                                    .bg(color),
                            ),
                    )
                    .child(
                        div()
                            .w(relative(0.22))
                            .truncate()
                            .text_align(TextAlign::Right)
                            .child(value),
                    ),
            );
        }
    }
    plot.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Value, json, list, measure, series};
    #[test]
    fn infer_fields_across_rows_without_treating_the_category_as_a_measure() {
        let data = json!([{"year":2024,"total":2},{"year":2025,"count":5,"note":"estimated"}]);
        assert_eq!(
            series(&Value::Null, list(&data), "year"),
            [("total", "total"), ("count", "count")]
        );
        let p = json!({"series":[{"key":"total","label":"Total cost"}]});
        assert_eq!(series(&p, list(&data), "year"), [("total", "Total cost")]);
        assert_eq!(measure(&json!({"format":"percent"}), &json!(0.29)), "29%");
        assert_eq!(
            measure(&json!({"format":"currency","currency":"GBP"}), &json!(4)),
            "£4.00"
        );
    }
}
