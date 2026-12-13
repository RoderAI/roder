//! Standard data components. Native layouts and accessible cells share the
//! same data for a compact display without a browser or map tile service.
use super::number;
use crate::{Theme, document::list};
use gpui::{Role, prelude::*, *};
use serde_json::Value;
use std::collections::HashSet;

mod chart;

const MAX_ROWS: usize = 128;
const MAX_COLS: usize = 16;

pub(super) fn render(kind: &str, p: &Value, t: Theme, children: Vec<AnyElement>) -> AnyElement {
    match kind {
        "Table" => table(p, t, children),
        "TableSection" => div()
            .id("section")
            .role(Role::RowGroup)
            .flex()
            .flex_col()
            .when(p["header"] == true, |d| {
                d.bg(t.panel).font_weight(FontWeight::SEMIBOLD)
            })
            .children(children)
            .into_any_element(),
        "TableRow" => row(0, p["header"] == true, true, t)
            .when_some(p["label"].as_str(), |d, label| {
                d.child(cell(0, true, p, span(&p["labelColSpan"])).child(label.to_owned()))
            })
            .children(children)
            .into_any_element(),
        "TableCell" => cell(0, p["header"] == true, p, span(&p["colSpan"]))
            .when_some(p.get("text"), |d, value| d.child(display(value)))
            .children(children)
            .into_any_element(),
        "List" => items(p, t, children),
        "ListItem" => item(p, t, children).into_any_element(),
        "Map" => places(p, t),
        "Chart" => chart::render(p, t),
        _ => div().into_any_element(),
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::String(v) => v.chars().take(4096).collect(),
        Value::Number(_) | Value::Bool(_) => value.to_string(),
        _ => String::new(),
    }
}

fn span(value: &Value) -> f32 {
    value.as_u64().unwrap_or(1).clamp(1, MAX_COLS as u64) as f32
}

fn row(index: usize, header: bool, divider: bool, t: Theme) -> Stateful<Div> {
    div()
        .id(("row", index))
        .role(Role::Row)
        .flex()
        .flex_none()
        .w_full()
        .min_h(px(30.))
        .when(header, |d| d.bg(t.panel).font_weight(FontWeight::SEMIBOLD))
        .when(divider, |d| d.border_t_1().border_color(t.border))
}

fn cell(index: usize, header: bool, style: &Value, grow: f32) -> Stateful<Div> {
    div()
        .id(("cell", index))
        .role(if header {
            Role::ColumnHeader
        } else {
            Role::Cell
        })
        .min_w_0()
        .flex_1()
        .flex_grow(grow)
        .flex()
        .flex_col()
        .overflow_hidden()
        .px(px(10.))
        .py(px(6.))
        .when_some(style.get("padding"), |d, n| d.p(px(number(n, 6.).min(32.))))
        .when_some(style.get("width"), |d, n| {
            d.flex_none().w(px(number(n, 76.).max(42.)))
        })
        .when(header, |d| d.font_weight(FontWeight::SEMIBOLD))
        .when(style["align"] == "end", |d| d.text_align(TextAlign::Right))
        .when(style["align"] == "center", |d| {
            d.text_align(TextAlign::Center)
        })
        .when(style["vAlign"] == "center", |d| d.justify_center())
        .when(style["vAlign"] == "end", |d| d.justify_end())
}

// Short rows and missing headers leave empty cells in their original columns.
fn column(row: &Value, index: usize) -> &Value {
    row.get(index).unwrap_or(&Value::Null)
}

fn table(p: &Value, t: Theme, children: Vec<AnyElement>) -> AnyElement {
    let headers = list(&p["columns"]);
    let rows = list(&p["rows"]);
    if rows.iter().any(|r| !r.is_array()) {
        return div()
            .text_color(t.danger)
            .child("Expected an array of cells for each table row.")
            .into_any_element();
    }
    let width = rows
        .iter()
        .take(MAX_ROWS)
        .map(|r| list(r).len())
        .max()
        .unwrap_or(0)
        .max(headers.len())
        .min(MAX_COLS);
    let mut grid = div()
        .id("table")
        .role(Role::Table)
        .when_some(p["caption"].as_str(), |d, caption| {
            d.aria_label(caption.to_owned())
        })
        .flex()
        .flex_col()
        .w_full()
        .min_w_0()
        .rounded(px(8.))
        .border_1()
        .border_color(t.border)
        .overflow_hidden()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .text_size(px(12.5))
        .line_height(px(18.))
        .text_color(t.text)
        .font_features(FontFeatures(vec![("tnum".into(), 1)].into()));
    let sizes: Vec<_> = (0..width)
        .map(|i| {
            if p["columnSizing"] == "equal" {
                return 1.;
            }
            rows.iter()
                .take(MAX_ROWS)
                .map(|r| column(r, i))
                .chain([column(&p["columns"], i)])
                .filter_map(Value::as_str)
                .map(|s| s.chars().take(28).count())
                .max()
                .unwrap_or(0)
                .max(7) as f32
        })
        .collect();
    let mut cells = children.into_iter();
    let allowed = slots(p);
    for (i, values) in std::iter::once(&p["columns"])
        .chain(rows.iter().take(MAX_ROWS))
        .enumerate()
    {
        let heading = i == 0;
        if heading && headers.is_empty() {
            continue;
        }
        let mut line = row(
            i,
            heading,
            p["dividers"] != false && i > usize::from(headers.is_empty()),
            t,
        )
        .min_w(px(width as f32 * 76.));
        for (col, grow) in sizes.iter().enumerate() {
            let value = column(values, col);
            let mut content = cell(col, heading, column(&p["columns"], col), *grow);
            if inline_id(value, &allowed).is_some() {
                content = content.children(cells.next());
            } else {
                let text = display(value.get("label").unwrap_or(value));
                content = content.aria_label(text.clone()).child(text);
            }
            line = line.child(content);
        }
        grid = grid.child(line);
    }
    if rows.is_empty() {
        grid = if cells.len() == 0 {
            grid.child(
                div()
                    .p(px(10.))
                    .text_color(t.muted)
                    .child(p["emptyLabel"].as_str().unwrap_or("No rows").to_owned()),
            )
        } else {
            grid.children(cells)
        };
    }
    if rows.len() > MAX_ROWS
        || headers.len() > MAX_COLS
        || rows.iter().any(|r| list(r).len() > MAX_COLS)
    {
        grid = grid.child(div().p(px(8.)).text_color(t.muted).child("Table truncated"));
    }
    grid.into_any_element()
}

fn item(p: &Value, t: Theme, children: Vec<AnyElement>) -> Div {
    let label = display(p.get("label").unwrap_or(p));
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .flex_1()
        .gap(px(3.))
        .when(p["disabled"] == true, |d| d.opacity(0.55))
        .when(!label.is_empty() || p.get("value").is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().min_w_0().flex_1().child(label))
                    .when_some(
                        p.get("value").filter(|_| p.get("action").is_none()),
                        |d, v| {
                            d.child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text)
                                    .child(display(v)),
                            )
                        },
                    ),
            )
        })
        .when_some(p.get("description"), |d, v| {
            d.child(
                div()
                    .text_color(t.muted)
                    .text_size(px(12.))
                    .child(display(v)),
            )
        })
        .children(children)
}

fn items(p: &Value, t: Theme, children: Vec<AnyElement>) -> AnyElement {
    let horizontal = p["direction"] == "horizontal";
    let gap = number(&p["gap"], 8.).min(40.);
    let mut group = div()
        .id("list")
        .role(Role::List)
        .w_full()
        .min_w_0()
        .flex()
        .when(!horizontal, |d| d.flex_col())
        .when(horizontal, |d| d.overflow_x_scroll())
        .when(p["align"] == "center", |d| d.items_center())
        .when(p["align"] == "start", |d| d.items_start())
        .when(p["align"] == "end", |d| d.items_end())
        .gap(px(gap));
    let values = list(&p["items"]);
    let direct = values
        .iter()
        .take(MAX_ROWS)
        .map(|v| item(v, t, vec![]).into_any_element());
    for (i, content) in direct.chain(children).enumerate() {
        let marker = match p["marker"].as_str() {
            Some("none") => String::new(),
            Some("number") => format!(
                "{}.",
                p["start"].as_i64().unwrap_or(1).saturating_add(i as i64)
            ),
            Some("rich") => display(&p["items"][i]["marker"]),
            _ => "•".to_owned(),
        };
        group = group.child(
            div()
                .id(("item", i))
                .role(Role::ListItem)
                .flex()
                .min_w_0()
                .gap(px(7.))
                .when(horizontal, |d| d.min_w(px(150.)).flex_none())
                .when(!marker.is_empty(), |d| {
                    d.child(div().text_color(t.muted).child(marker))
                })
                .child(content),
        );
    }
    group
        .when(values.len() > MAX_ROWS, |d| {
            d.child(
                div()
                    .text_color(t.muted)
                    .child(format!("Showing {MAX_ROWS} of {} items", values.len())),
            )
        })
        .into_any_element()
}

fn places(p: &Value, t: Theme) -> AnyElement {
    let markers = list(&p["markers"]);
    let mut group = div()
        .id("places")
        .role(Role::List)
        .flex()
        .flex_col()
        .gap(px(8.));
    for (i, marker) in markers.iter().take(MAX_ROWS).enumerate() {
        let label = display(&marker["label"]);
        let selected = p["selected"] == label;
        group = group.child(
            div()
                .id(("place", i))
                .aria_label(label.clone())
                .role(Role::ListItem)
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .rounded_full()
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(if selected { t.accent } else { t.panel })
                        .text_color(if selected { t.on_accent } else { t.muted })
                        .text_size(px(11.))
                        .child((i + 1).to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .child(label),
                )
                .when_some(marker.get("category"), |d, c| {
                    d.child(div().text_color(t.muted).child(display(c)))
                })
                .when_some(
                    marker["lat"].as_f64().zip(marker["lng"].as_f64()),
                    |d, (a, b)| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(t.muted)
                                .child(format!("{a:.4}, {b:.4}")),
                        )
                    },
                ),
        );
    }
    group
        .when(markers.len() > MAX_ROWS, |d| {
            d.child(
                div()
                    .text_color(t.muted)
                    .child(format!("Showing {MAX_ROWS} of {} places", markers.len())),
            )
        })
        .into_any_element()
}

fn inline_id<'a>(cell: &'a Value, allowed: &HashSet<&str>) -> Option<&'a str> {
    let id = cell["componentId"].as_str()?;
    allowed.contains(id).then_some(id)
}

fn slots(p: &Value) -> HashSet<&str> {
    list(&p["cellComponents"])
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

pub(super) fn cell_ids(p: &Value) -> Vec<&str> {
    let allowed = slots(p);
    std::iter::once(&p["columns"])
        .chain(list(&p["rows"]).iter().take(MAX_ROWS))
        .flat_map(|row| list(row).iter().take(MAX_COLS))
        .filter_map(|value| inline_id(value, &allowed))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{cell_ids, column, display};

    #[test]
    fn ragged_rows_leave_missing_cells_blank() {
        let p = serde_json::json!({"rows": [["Task"], [], ["Progress", 0]]});
        assert_eq!(display(column(&p["columns"], 0)), "");
        assert_eq!(display(column(&p["rows"][0], 1)), "");
        assert_eq!(display(column(&p["rows"][1], 0)), "");
        assert_eq!(display(column(&p["rows"][2], 1)), "0");
    }

    #[test]
    fn table_references_are_whitelisted_and_ordered_by_cell() {
        let p = serde_json::json!({
            "columns":[{"componentId":"status"},"Task"],
            "rows":[[{"componentId":"badge"},"Fix"],[{"componentId":"unknown"},{"componentId":"status"}]],
            "cellComponents":["badge","status"]
        });
        assert_eq!(cell_ids(&p), ["status", "badge", "status"]);
    }
}
