use super::*;
use anyhow::{Context as _, ensure};
use url::Url;

pub(super) fn web_url(value: &str) -> Option<String> {
    let url = Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.into())
}

pub(super) fn disabled(props: &Value) -> bool {
    props["disabled"] == true
        || props["loading"] == true
        || binding::validation(&props["checks"]).is_some_and(|notice| notice.blocking)
}

pub(crate) fn button(
    id: impl Into<ElementId>,
    label: String,
    t: Theme,
    disabled: bool,
    click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .min_w_0()
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(7.))
        .border_1()
        .border_color(transparent_black())
        .when(disabled, |d| d.opacity(0.5).aria_description("Unavailable"))
        .when(!disabled, |d| {
            d.cursor_pointer()
                .focusable()
                .tab_stop(true)
                .focus_visible(move |s| s.border_color(t.text))
                .hover(|s| s.opacity(0.84))
                .active(move |s| s.opacity(0.74))
                .on_key_down(|e, w, cx| {
                    if e.keystroke.key == "tab" {
                        if e.keystroke.modifiers.shift {
                            w.focus_prev(cx)
                        } else {
                            w.focus_next(cx)
                        }
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                })
                .on_click(move |e, w, cx| {
                    cx.stop_propagation();
                    click(e, w, cx)
                })
        })
}

#[derive(Clone)]
pub(super) struct Target {
    view: WeakEntity<SurfaceView>,
    surface: String,
    id: String,
    scope: String,
}

impl Target {
    pub(super) fn new(scene: &Scene<'_>, id: &str, scope: &str) -> Self {
        Self {
            view: scene.view.clone(),
            surface: scene.surface.id().to_owned(),
            id: id.to_owned(),
            scope: scope.to_owned(),
        }
    }
    fn update(
        &self,
        cx: &mut App,
        run: impl FnOnce(&mut Surface, &mut Context<SurfaceView>) -> Result<()>,
    ) {
        let _ = self.view.update(cx, |view, cx| {
            view.feedback = view
                .document
                .surface_mut(&self.surface)
                .and_then(|surface| run(surface, cx))
                .err()
                .map(|e| e.to_string());
            cx.notify();
        });
    }
    pub(super) fn edit(&self, key: &str, value: Value, cx: &mut App) {
        self.update(cx, |s, _| s.edit(&self.id, &self.scope, key, value))
    }

    pub(super) fn activate(&self, cx: &mut App) {
        self.update(cx, |s, cx| {
            let raw = s.component(&self.id).context("Missing action source")?;
            let props = s.props(&self.id, &self.scope).context("Missing props")?;
            ensure!(!disabled(&props), "Please check the form");
            let handler = raw
                .get("onClick")
                .or_else(|| raw.get("onSubmit"))
                .or_else(|| raw.get("action"));
            if let Some(event) = handler.and_then(|h| h.get("event")) {
                cx.emit(s.event(&self.id, &self.scope, event)?);
            } else if let Some(call) = handler.and_then(|h| h.get("functionCall")) {
                let args = binding::resolve(&call["args"], s.data(), &self.scope);
                match call["@call"].as_str() {
                    Some("setData") => {
                        let path = args["path"].as_str().context("Missing setData path")?;
                        let value = args.get("value").context("Missing setData value")?;
                        s.set_data(&binding::pointer(&self.scope, path), value.clone())?;
                    }
                    Some("openUrl") => open(&args["url"], cx)?,
                    _ => anyhow::bail!("Unsupported action function"),
                }
            } else if let Some(href) = props.get("href") {
                open(href, cx)?;
            } else if let Some(text) = props["copy"].as_str() {
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
            } else {
                anyhow::bail!("Missing button action")
            }
            Ok(())
        });
    }

    fn follow_up(&self, item: &Value, cx: &mut App) {
        self.update(cx, |s, cx| {
            let text = item["message"]
                .as_str()
                .or_else(|| item["label"].as_str())
                .or_else(|| item.as_str())
                .context("Missing follow-up text")?;
            cx.emit(s.event(
                &self.id,
                &self.scope,
                &json!({"name":"followUp","userMessage":text}),
            )?);
            Ok(())
        })
    }
}

fn open(href: &Value, cx: &mut App) -> Result<()> {
    let url = href
        .as_str()
        .and_then(web_url)
        .context("Expected an HTTP or HTTPS link")?;
    cx.open_url(&url);
    Ok(())
}

impl Scene<'_> {
    pub(super) fn pressable(&mut self, p: &Value, target: Target, scope: &str) -> AnyElement {
        let t = self.theme;
        let children = self.children(p, scope);
        let label = string(p.get("label").unwrap_or(&p["text"]));
        let disabled = disabled(p);
        let target = if p["submit"] == true {
            self.form.clone().unwrap_or(target)
        } else {
            target
        };
        let is_button = p["component"] == "Button";
        let accent = if p["color"] == "danger" {
            t.danger
        } else {
            t.accent
        };
        let primary = is_button
            && p["variant"] != "soft"
            && p["variant"] != "borderless"
            && p["color"] != "secondary";
        let accessible = if label.is_empty() {
            p["child"]
                .as_str()
                .and_then(|child| self.surface.props(child, scope))
                .map(|child| string(&child["text"]))
                .unwrap_or_default()
        } else {
            label.clone()
        };
        let mut btn = button("activate", accessible, t, disabled, move |_, _, cx| {
            target.activate(cx)
        })
        .when(is_button, |d| {
            d.px(px(13.))
                .min_h(px(32.))
                .justify_center()
                .rounded(px(if p["pill"] == true { 18. } else { 8. }))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(p["block"] == true, |d| d.w_full())
        .when(primary, |d| d.bg(accent).text_color(t.on_accent))
        .when(is_button && !primary && p["variant"] != "borderless", |d| {
            d.bg(t.text.opacity(0.06)).border_color(t.border)
        });
        if children.is_empty() && !label.is_empty() {
            btn = btn.child(label);
        }
        div()
            .flex()
            .min_w_0()
            .child(btn.children(children))
            .into_any_element()
    }

    pub(super) fn composite(&mut self, kind: &str, p: &Value, target: Target) -> AnyElement {
        let t = self.theme;
        let mut body = div().flex().flex_col().gap(px(5.)).min_w_0();
        if kind == "FollowUp" {
            body = body.when_some(p["title"].as_str(), |d, title| d.child(title.to_owned()));
            for (i, item) in list(&p["items"]).iter().take(30).enumerate() {
                let target = target.clone();
                let label = string(item.get("label").unwrap_or(item));
                let choice = item.clone();
                body = body.child(
                    div().flex().child(
                        button(("suggest", i), label.clone(), t, false, move |_, _, cx| {
                            target.follow_up(&choice, cx)
                        })
                        .border_color(t.border)
                        .py_1()
                        .px_2()
                        .child(label)
                        .child("↗"),
                    ),
                );
            }
            return body.into_any_element();
        }
        let title = string(p.get("title").unwrap_or(&p["label"]));
        let url = p["href"]
            .as_str()
            .or_else(|| p["url"].as_str())
            .and_then(web_url);
        body = body
            .p_3()
            .bg(t.panel)
            .border_1()
            .border_color(t.border)
            .rounded(px(10.))
            .when_some(p["image"].as_str(), |d, image| {
                d.child(media::render(
                    "Image",
                    &json!({"url":image}),
                    t,
                    &mut self.budget.pixels,
                ))
            })
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title));
        for k in [
            "subtitle",
            "description",
            "snippet",
            "source",
            "meta",
            "domain",
        ] {
            if let Some(s) = p[k].as_str() {
                body = body.child(
                    div()
                        .text_size(px(12.))
                        .text_color(t.muted)
                        .child(s.to_owned()),
                );
            }
        }
        if let Some(url) = url {
            let label = url.clone();
            body = body.child(
                button("link", label.clone(), t, false, move |_, _, cx| {
                    cx.open_url(&url)
                })
                .text_color(t.accent)
                .child(div().truncate().child(label))
                .child("↗"),
            );
        }
        body.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::web_url;
    #[test]
    fn actions_only_open_web_links() {
        assert!(web_url("https://example.com/path").is_some());
        for invalid in [
            "javascript:alert(1)",
            "file:///etc/hosts",
            "data:text/html,test",
            "https://user:pw@example.org",
        ] {
            assert_eq!(web_url(invalid), None);
        }
    }
}
