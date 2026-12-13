//! Native controls. Bound values are owned by the surface. Only transient
//! interaction state (selection, focus, popup visibility) belongs to the window.
mod date;
mod editor;
mod slider;

use crate::{Theme, render::button};
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, Context, CursorStyle, Div, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Point, ScrollHandle, SharedString, StyledText,
    TextLayout, UTF16Selection, UnderlineStyle, Window, accesskit::Role, canvas, div, fill, point,
    prelude::*, px, size, transparent_black, uniform_list,
};
use serde_json::Value;
use std::{collections::HashSet, rc::Rc};

type Change = Rc<dyn Fn(&str, Value, &mut Window, &mut App)>;

struct Input<'a> {
    id: SharedString,
    props: &'a Value,
    theme: Theme,
    change: Change,
}

pub(crate) fn render(
    kind: &str,
    id: SharedString,
    props: &Value,
    theme: Theme,
    change: Change,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let input = Input {
        id: id.clone(),
        props,
        theme,
        change,
    };
    let label = input.label();
    let inline = matches!(kind, "CheckBox" | "Radio" | "Slider");
    let control = match kind {
        "CheckBox" | "Radio" => input.toggle(kind == "Radio"),
        "ChoicePicker" | "RadioGroup" | "Select" | "SegmentedControl" => {
            input.choices(kind, window, cx)
        }
        "Slider" => input.slider(window, cx),
        "DateTimeInput" => input.date(window, cx),
        _ => input.editor(kind, window, cx),
    };
    div()
        .id(id)
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(5.))
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(theme.text)
        .when(!inline && !label.is_empty(), |d| {
            d.child(div().font_weight(FontWeight::MEDIUM).child(label))
        })
        .when(
            input.disabled() && matches!(kind, "TextField" | "TextArea" | "Slider"),
            |d| d.opacity(0.53),
        )
        .child(control)
        .into_any_element()
}

fn tab(event: &KeyDownEvent, w: &mut Window, cx: &mut App) {
    if event.keystroke.key == "tab" {
        if event.keystroke.modifiers.shift {
            w.focus_prev(cx)
        } else {
            w.focus_next(cx)
        }
        cx.stop_propagation();
        w.prevent_default();
    }
}

fn indicator(theme: Theme, checked: bool, round: bool, radio: bool) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .size(px(16.))
        .border_1()
        .rounded(px(if round { 8. } else { 4. }))
        .border_color(if checked { theme.accent } else { theme.muted })
        .bg(if checked { theme.accent } else { theme.bg })
        .text_color(theme.on_accent)
        .when(checked && radio, |d| {
            d.child(div().size(px(6.)).rounded_full().bg(theme.on_accent))
        })
        .when(checked && !radio, |d| d.child("✓"))
}

fn option_label(option: &Value) -> String {
    option["label"]
        .as_str()
        .or_else(|| option["value"].as_str())
        .or_else(|| option.as_str())
        .unwrap_or_default()
        .to_owned()
}

fn option_value(option: &Value) -> &Value {
    option.get("value").unwrap_or(option)
}

fn choose(current: &Value, choice: &Value, picker: bool, multi: bool) -> Value {
    if !picker {
        return choice.clone();
    }
    if !multi {
        return Value::Array(vec![choice.clone()]);
    }
    let mut selected = current.as_array().cloned().unwrap_or_default();
    if selected.contains(choice) {
        selected.retain(|v| v != choice)
    } else {
        selected.push(choice.clone())
    }
    Value::Array(selected)
}

impl Input<'_> {
    fn label(&self) -> String {
        let mut label = self.props["label"].as_str().unwrap_or_default().to_owned();
        if !label.is_empty() && self.props["required"] == true {
            label.push_str(" *")
        }
        label
    }
    fn accessible(&self) -> String {
        self.props["accessibility"]["label"]
            .as_str()
            .or_else(|| {
                ["label", "name", "placeholder"]
                    .into_iter()
                    .find_map(|k| self.props[k].as_str())
            })
            .unwrap_or("Input")
            .to_owned()
    }
    fn disabled(&self) -> bool {
        self.props["disabled"] == true
    }
    fn toggle(&self, radio: bool) -> AnyElement {
        let p = self.props;
        let checked = p["value"].as_bool().unwrap_or(false);
        let change = self.change.clone();
        button(
            "toggle",
            self.accessible(),
            self.theme,
            self.disabled(),
            move |_, w, cx| change("value", Value::Bool(radio || !checked), w, cx),
        )
        .min_h(px(27.))
        .gap(px(7.))
        .role(if radio {
            Role::RadioButton
        } else {
            Role::CheckBox
        })
        .aria_toggled(checked.into())
        .child(indicator(
            self.theme,
            checked,
            radio || p["shape"] == "round",
            radio,
        ))
        .child(
            div()
                .min_w_0()
                .when(checked && p["lineThrough"] == true, |d| d.line_through())
                .child(self.label()),
        )
        .into_any_element()
    }

    // This editor belongs to the picker. The search query never goes into
    // the data model or the context of an action emitted to the agent.
    fn filter(&self, window: &mut Window, cx: &mut App) -> (AnyElement, String) {
        let state = window.use_keyed_state(self.id.clone(), cx, |_, _| String::new());
        let query = state.read(cx).clone();
        let props = serde_json::json!({
            "label":format!("Filter {}",self.accessible()),
            "placeholder":"Filter options…","value":query,"disabled":self.disabled()
        });
        let input = Input {
            id: format!("option-filter-{}", self.id).into(),
            theme: self.theme,
            props: &props,
            change: Rc::new(move |_, value, _, cx| {
                state.update(cx, |s, cx| {
                    *s = value.as_str().unwrap_or_default().to_owned();
                    cx.notify();
                })
            }),
        };
        (input.editor("TextField", window, cx), query.to_lowercase())
    }

    fn choices(&self, kind: &str, window: &mut Window, cx: &mut App) -> AnyElement {
        let p = self.props;
        let t = self.theme;
        let is_select = kind == "Select";
        let picker = kind == "ChoicePicker";
        let multi = picker && p["variant"] == "multipleSelection";
        let chips =
            p["displayStyle"] == "chips" || p["variant"] == "pills" || kind == "SegmentedControl";
        let options = p["options"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let current = Rc::new(p["value"].clone());
        let checked: HashSet<_> = current
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let selected = |option: &Value| {
            if picker {
                option_value(option)
                    .as_str()
                    .is_some_and(|v| checked.contains(v))
            } else {
                current.as_ref() == option_value(option)
            }
        };
        let mut root = div().min_w_0().flex().flex_col().gap(px(3.));
        let mut popup = None;
        if is_select {
            let open = window.use_keyed_state(self.id.clone(), cx, |_, _| false);
            let expanded = *open.read(cx) && !self.disabled();
            let active = options.iter().find(|o| selected(o));
            let name = active
                .map(option_label)
                .unwrap_or_else(|| p["placeholder"].as_str().unwrap_or("Select…").to_owned());
            let toggle = open.clone();
            root = root.child(
                button(
                    "select",
                    self.accessible(),
                    t,
                    self.disabled(),
                    move |_, _, cx| {
                        toggle.update(cx, |o, cx| {
                            *o = !*o;
                            cx.notify()
                        })
                    },
                )
                .aria_value(name.clone())
                .aria_expanded(expanded)
                .bg(t.bg)
                .border_color(t.border)
                .px(px(9.))
                .min_h(px(32.))
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .when(active.is_none(), |d| d.text_color(t.muted))
                        .child(name),
                )
                .child(if expanded { "⌃" } else { "⌄" }),
            );
            if !expanded {
                return root.into_any_element();
            }
            popup = Some(open);
        }
        // Filtering keeps every item reachable without allocating a GPUI
        // element per row of a potentially very large agent-supplied array.
        const VISIBLE: usize = 192;
        let query = if options.len() > VISIBLE || p["searchable"] == true || p["filterable"] == true
        {
            let (filter, query) = self.filter(window, cx);
            root = root.child(filter);
            query
        } else {
            String::new()
        };
        let mut choices = div()
            .id("choices")
            .flex()
            .min_w_0()
            .gap(px(4.))
            .when(chips || p["direction"] == "row", |d| d.flex_wrap())
            .when(!chips && p["direction"] != "row", |d| {
                d.flex_col().max_h(px(224.)).overflow_y_scroll()
            });
        if is_select && p["clearable"] == true {
            let change = self.change.clone();
            let label = p["clearLabel"].as_str().unwrap_or("Clear").to_owned();
            let close = popup.clone();
            choices = choices.child(
                button("clear", label.clone(), t, false, move |_, w, cx| {
                    if let Some(open) = &close {
                        open.update(cx, |o, cx| {
                            *o = false;
                            cx.notify()
                        })
                    }
                    change("value", Value::String(String::new()), w, cx);
                })
                .px(px(8.))
                .text_color(t.muted)
                .child(label),
            );
        }
        let mut shown = 0;
        for (index, option) in options.iter().enumerate() {
            let checked = selected(option);
            let label = option_label(option);
            if !query.is_empty() && !label.to_lowercase().contains(&query) {
                continue;
            }
            if shown >= VISIBLE {
                choices = choices.child(
                    div()
                        .text_color(t.muted)
                        .child("Filter to show more options"),
                );
                break;
            }
            shown += 1;
            let disabled = self.disabled() || option["disabled"] == true;
            let change = self.change.clone();
            let pick = option_value(option).clone();
            let value = current.clone();
            let close = popup.clone();
            let choice = button(
                ("option", index),
                label.clone(),
                t,
                disabled,
                move |_, w, cx| {
                    if let Some(open) = &close {
                        open.update(cx, |o, cx| {
                            *o = false;
                            cx.notify()
                        })
                    }
                    change("value", choose(&value, &pick, picker, multi), w, cx)
                },
            )
            .min_h(px(27.))
            .gap(px(7.))
            .role(if multi {
                Role::CheckBox
            } else {
                Role::RadioButton
            })
            .aria_toggled(checked.into())
            .flex_none()
            .max_w_full()
            .when(chips || is_select || p["variant"] == "cards", |d| {
                d.px(px(9.))
                    .py(px(4.))
                    .when(!is_select, |d| d.border_color(t.border))
                    .when(checked, |d| {
                        d.bg(t.accent.opacity(0.15))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
            })
            .when(!chips && !is_select, |d| {
                d.child(indicator(t, checked, !multi, !multi))
            })
            .child(div().min_w_0().truncate().child(label))
            .when(checked && is_select, |d| d.child("✓"));
            choices = choices.child(choice);
        }
        if shown == 0 {
            choices = choices.child(div().text_color(t.muted).child("No matching options"));
        }
        if let Some(close) = popup {
            root = root.on_key_down(move |e, w, cx| {
                if e.keystroke.key == "escape" {
                    close.update(cx, |o, cx| {
                        *o = false;
                        cx.notify()
                    });
                    w.prevent_default();
                    cx.stop_propagation();
                }
            });
        }
        root.child(choices).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn picker_preserves_array_for_one_or_multiple_choices() {
        assert_eq!(
            choose(&json!(["a"]), &json!("b"), true, false),
            json!(["b"])
        );
        assert_eq!(
            choose(&json!(["a"]), &json!("b"), true, true),
            json!(["a", "b"])
        );
        assert_eq!(
            choose(&json!(["a", "b"]), &json!("a"), true, true),
            json!(["b"])
        );
        assert_eq!(choose(&json!("a"), &json!("b"), false, false), json!("b"));
    }
}
