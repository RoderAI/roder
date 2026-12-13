//! Keep form edits with the thread when GPUI recycles its Markdown rows.
use super::*;
use crate::theme::{self, ChromeColors};
use roder_a2ui::{Action, Document, SurfaceView, Theme};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Cache(VecDeque<Entry>);

struct Entry {
    key: (usize, usize),
    source: String,
    consumed: usize,
    view: Entity<SurfaceView>,
}

impl Cache {
    pub(super) fn rebase(&mut self, reset: bool, added: usize, len: usize) {
        if reset {
            self.0.clear();
            return;
        }
        self.0.retain_mut(|entry| {
            entry.key.0 += added;
            entry.key.0 < len
        });
    }
}

fn palette(frame: &NativeViewState, accent: Rgba, c: ChromeColors) -> Theme {
    let bg = rgb(frame
        .background
        .map_or(theme::GROUND, |bg| theme::color(bg, theme::GROUND)));
    let accent = if frame.custom_theme() {
        theme::readable_ink(c.panel, accent, accent)
    } else {
        rgb(0xff9859)
    };
    Theme {
        bg: bg.into(),
        panel: c.panel.into(),
        text: c.ink.into(),
        muted: c.muted.into(),
        border: c.border.into(),
        accent: accent.into(),
        on_accent: theme::readable_ink(accent, rgb(0xffffff), rgb(0x221005)).into(),
        danger: theme::readable_ink(c.panel, rgb(0xff897d), rgb(0xb33b32)).into(),
    }
}

fn draft(event: &Action) -> String {
    let action = &event.message["action"];
    let text = action["userMessage"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| action["name"].as_str())
        .unwrap_or("Action");
    // The ordinary paste path recognizes local image paths. Use a visible,
    // fixed prefix so a generated value always inserts as text.
    let text = format!("Action · {text}");
    let data = &action["context"];
    if data.as_object().is_some_and(|o| !o.is_empty()) {
        format!("{text} {data}")
    } else {
        text
    }
}

impl Workspace {
    pub(crate) fn surface(
        &mut self,
        key: (usize, usize),
        source: &str,
        colors: (Rgba, ChromeColors),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<SurfaceView>> {
        if source.len() > 2 * 1024 * 1024 {
            return None;
        }
        let tab = self.tabs.iter_mut().find(|t| t.id == self.active)?;
        let frame = tab.frame.as_ref()?;
        let streaming = frame.working && key.0 + 1 == frame.messages.len();
        let theme = palette(frame, colors.0, colors.1);
        let cache = &mut tab.surfaces.0;
        let existing = cache
            .iter()
            .position(|item| item.key == key)
            .and_then(|i| cache.remove(i));
        let mut entry = if let Some(entry) =
            existing.filter(|entry| source.starts_with(&entry.source[..entry.consumed]))
        {
            entry
        } else {
            // Construct the initial state before observing. Recycling a row
            // must not trigger another remeasure just because it was rendered.
            let mut document = Document::default();
            let consumed = document.append_json(source, streaming).ok()?;
            let view = cx.new(|_| SurfaceView::new(document, theme));
            let id = tab.id;
            cx.subscribe_in(&view, window, move |app, _, event: &Action, w, cx| {
                if app.active == id
                    && let Some(editor) = app.editor()
                {
                    // A generated button can suggest text. Only the user can
                    // send it, and existing draft text is retained.
                    let mut message = draft(event);
                    if !editor.composer.is_empty()
                        && !editor.composer.ends_with(char::is_whitespace)
                    {
                        message.insert(0, ' ');
                    }
                    app.event(Event::Paste(message));
                    w.focus(&app.focus, cx);
                    cx.notify();
                }
            })
            .detach();
            cx.observe(&view, move |app, entity, cx| {
                if let Some(tab) = app.tabs.iter().find(|t| t.id == id)
                    && let Some(entry) = tab.surfaces.0.iter().find(|e| e.view == entity)
                    && let Some(row) = tab.history.visible_index(entry.key.0)
                {
                    tab.chat_scroll.remeasure_items(row..row + 1);
                    cx.notify();
                }
            })
            .detach();
            Entry {
                key,
                source: source.to_owned(),
                consumed,
                view,
            }
        };
        let tail = &source[entry.consumed..];
        if entry.source != source || (!streaming && !tail.trim().is_empty()) {
            let bytes = entry
                .view
                .update(cx, |view, cx| view.append_json(tail, streaming, cx))
                .ok()?;
            entry.consumed += bytes;
            source.clone_into(&mut entry.source);
        }
        entry.view.update(cx, |view, cx| view.set_theme(theme, cx));
        let ready = entry
            .view
            .read(cx)
            .document()
            .surfaces()
            .iter()
            .any(|s| s.component("root").is_some());
        let view = entry.view.clone();
        cache.push_front(entry);
        cache.truncate(32);
        if ready || streaming { Some(view) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, draft};
    use serde_json::json;

    #[test]
    fn action_drafts_prefer_visible_text_and_never_dump_the_whole_model() {
        let mut event = Action {
            message: json!({"version":"1.0","action":{"name":"choose","userMessage":"Choose teal","context":{"id":42}}}),
            data_model: Some(json!({"extra":"not part of the action"})),
        };
        assert_eq!(draft(&event), r#"Action · Choose teal {"id":42}"#);
        event.message["action"]["userMessage"] = json!(null);
        assert_eq!(draft(&event), r#"Action · choose {"id":42}"#);
        event.message["action"]["context"] = json!({});
        assert_eq!(draft(&event), "Action · choose");
        event.message["action"]["userMessage"] = json!("/tmp/example.png");
        assert_eq!(draft(&event), "Action · /tmp/example.png");
    }
}
