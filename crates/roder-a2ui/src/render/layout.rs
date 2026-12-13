use super::*;

fn visible_tabs(p: &Value) -> (&[Value], usize) {
    let tabs = list(&p["tabs"]);
    let tabs = &tabs[..tabs.len().min(64)];
    let selected = p["selectedIndex"].as_u64().unwrap_or(0);
    (
        tabs,
        selected.min(tabs.len().saturating_sub(1) as u64) as usize,
    )
}

impl Scene<'_> {
    pub(super) fn layout(&mut self, kind: &str, p: &Value, scope: &str) -> AnyElement {
        let t = self.theme;
        if kind == "Divider" {
            let rule = div().flex_none().bg(t.border);
            return if p["axis"] == "vertical" || p["orientation"] == "vertical" {
                rule.h_full().min_h(px(16.)).w(px(1.))
            } else {
                rule.h(px(1.)).w_full()
            }
            .into_any_element();
        }
        if kind == "Spacer" {
            return div().size(px(number(&p["size"], 8.))).into_any_element();
        }
        let horizontal = matches!(kind, "Row" | "Flow" | "Carousel");
        let scroll = kind == "Carousel" || (horizontal && p["scrollable"] == true);
        let card =
            kind == "Card" && !matches!(p["variant"].as_str(), Some("section" | "transparent"));
        let radius = number(&p["radius"], 12.).min(60.);
        let padding = number(&p["padding"], if card { 16. } else { 0. }).min(64.);
        let gap = number(&p["gap"], if horizontal { 8. } else { 12. }).min(64.);
        let row = if kind == "Grid" {
            div()
                .grid()
                .grid_cols(number(&p["columns"], 2.).clamp(1., 12.) as u16)
        } else if horizontal {
            div().flex().items_center()
        } else {
            div().flex().flex_col()
        };
        let mut row = row
            .min_w_0()
            .gap(px(gap))
            .p(px(padding))
            .when(card, |d| d.bg(t.panel).rounded(px(radius)))
            .when(p["border"].as_bool().unwrap_or(card), |d| {
                d.border_1().rounded(px(radius)).border_color(t.border)
            })
            .when(!scroll && (p["wrap"] == "wrap" || kind == "Flow"), |d| {
                d.flex_wrap()
            })
            .when(p["clip"] == true, |d| d.overflow_hidden())
            .when(p["variant"] == "elevated", |d| d.shadow_sm());
        row = match p["align"].as_str() {
            Some("start") => row.items_start(),
            Some("center") => row.items_center(),
            Some("end") => row.items_end(),
            Some("stretch") => row.items_stretch(),
            _ => row,
        };
        row = match p["justify"].as_str() {
            Some("spaceBetween") => row.justify_between(),
            Some("spaceEvenly") => row.justify_evenly(),
            Some("spaceAround") => row.justify_around(),
            Some("center") => row.justify_center(),
            Some("end") => row.justify_end(),
            _ => row,
        };
        let children = self.children(p, scope);
        if scroll {
            // Preserve each item's natural width so overflow can be scrolled.
            row.id("carousel")
                .overflow_x_scroll()
                .restrict_scroll_to_axis()
                .children(
                    children
                        .into_iter()
                        .map(|child| div().flex_none().child(child)),
                )
                .into_any_element()
        } else {
            row.children(children).into_any_element()
        }
    }

    pub(super) fn tabs(&mut self, p: &Value, target: Target, scope: &str) -> AnyElement {
        let t = self.theme;
        let (tabs, selected) = visible_tabs(p);
        let mut strip = div()
            .id("strip")
            .role(Role::TabList)
            .flex()
            .gap_1()
            .flex_wrap()
            .items_center();
        for (i, tab) in tabs.iter().enumerate() {
            let target = target.clone();
            let title = string(&tab["title"]);
            strip = strip.child(
                button(("tab", i), title.clone(), t, false, move |_, _, cx| {
                    target.edit("selectedIndex", json!(i), cx)
                })
                .role(Role::Tab)
                .aria_selected(i == selected)
                .px_2()
                .py_1()
                .text_color(t.muted)
                .when(i == selected, |d| {
                    d.text_color(t.text)
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(t.text.opacity(0.08))
                })
                .child(title),
            );
        }
        let panel = tabs
            .get(selected)
            .and_then(|tab| tab["child"].as_str())
            .map(|id| self.node(id, scope));
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(strip)
            .children(panel)
            .into_any_element()
    }

    pub(super) fn overlay(
        &mut self,
        kind: &str,
        p: &Value,
        target: Target,
        scope: &str,
    ) -> AnyElement {
        let t = self.theme;
        // Receiving a new message must never cover the host window.
        let open = p["open"] == true
            && (kind == "FlashcardFlip"
                || self
                    .surface
                    .touched(p["id"].as_str().unwrap_or_default(), scope));
        let toggle = target.clone();
        let trigger = button(
            "show",
            if open { "Close".into() } else { "Open".into() },
            t,
            false,
            move |_, _, cx| toggle.edit("open", json!(!open), cx),
        );
        if kind == "FlashcardFlip" {
            return trigger
                .w_full()
                .min_h(px(90.))
                .justify_center()
                .p_3()
                .bg(t.panel)
                .border_color(t.border)
                .child(string(if open { &p["back"] } else { &p["front"] }))
                .into_any_element();
        }
        let ids = list(&p["children"]);
        let slot = |key: &str, i: usize| p[key].as_str().or_else(|| ids.get(i)?.as_str());
        let mut trigger = trigger;
        if let Some(id) = slot("trigger", 0) {
            // Buttons in the trigger slot describe the look of the trigger.
            // The modal owns the click, not the nested button.
            if let Some(btn) = self
                .surface
                .props(id, scope)
                .filter(|v| v["component"] == "Button")
            {
                trigger = trigger
                    .px_3()
                    .py_1()
                    .bg(t.text.opacity(0.08))
                    .child(string(&btn["label"]))
                    .children(self.children(&btn, scope));
            } else {
                trigger = trigger.child(self.node(id, scope));
            }
        } else {
            trigger = trigger.child(p["title"].as_str().unwrap_or("Open").to_owned());
        }
        let body = div().child(trigger);
        if !open {
            return body.into_any_element();
        }
        let close = target.clone();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(string(&p["title"])),
            )
            .child(
                button("close", "Close".into(), t, false, move |_, _, cx| {
                    close.edit("open", json!(false), cx)
                })
                .justify_center()
                .size(px(25.))
                .child("×"),
            );
        // GPUI bounds deferred draw nesting. Show nested panels inline.
        let nested = std::mem::replace(&mut self.in_dialog, true);
        let content = slot("content", 1).map(|id| self.node(id, scope));
        self.in_dialog = nested;
        if nested {
            return body.children(content).into_any_element();
        }
        let size = self.window.viewport_size();
        let escape = target.clone();
        let popup = div()
            .id("dialog")
            .role(Role::Dialog)
            .occlude()
            .w(px(number(&p["maxWidth"], 420.)).min((size.width - px(32.)).max(px(100.))))
            .max_h((size.height - px(48.)).max(px(100.)))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .rounded(px(14.))
            .bg(t.panel)
            .p_4()
            .shadow_lg()
            .border_1()
            .border_color(t.border)
            .child(header)
            .children(content)
            .on_mouse_down_out(move |_: &MouseDownEvent, _, cx| {
                target.edit("open", json!(false), cx);
                cx.stop_propagation()
            });
        let backdrop = div()
            .w(size.width)
            .h(size.height)
            .bg(black().opacity(0.36))
            .occlude()
            .flex()
            .justify_center()
            .items_center()
            .child(popup);
        body.capture_key_down(move |e, w, cx| {
            if e.keystroke.key == "escape" {
                escape.edit("open", json!(false), cx);
                cx.stop_propagation();
                w.prevent_default();
            }
        })
        .child(deferred(
            anchored().position(point(px(0.), px(0.))).child(backdrop),
        ))
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::visible_tabs;
    use serde_json::json;

    #[test]
    fn panel_selection_stays_on_the_visible_tab_strip() {
        let p = json!({"tabs": (0..80).collect::<Vec<_>>(), "selectedIndex": 74});
        let (tabs, selected) = visible_tabs(&p);
        assert_eq!(tabs.len(), 64);
        assert_eq!(tabs[selected], 63);
        assert_eq!(visible_tabs(&json!({"tabs": [], "selectedIndex": 9})).1, 0);
    }
}
