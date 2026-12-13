//! Run with `cargo run -p roder-a2ui --example gallery [-- path/to/surface.jsonl]`.
//! This is an ordinary host of the public renderer. Events stay local.
use gpui::{
    App, Bounds, Context, Entity, FontWeight, Window, WindowBounds, WindowOptions, div, prelude::*,
    px, rgb, size,
};
use roder_a2ui::{Action, Document, SurfaceView, Theme};
use serde_json::Value;

const PLANNER: &str = include_str!("planner.jsonl");

fn main() -> anyhow::Result<()> {
    let document = if let Some(path) = std::env::args_os().nth(1) {
        Document::from_json(&std::fs::read_to_string(path)?)?
    } else {
        Document::from_json(PLANNER)?
    };

    gpui_platform::application()
        .with_quit_mode(gpui::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(644.), px(714.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title("Roder · A2UI gallery");
                    cx.new(|cx| Gallery::new(document, cx))
                },
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
    Ok(())
}

struct Gallery {
    surface: Entity<SurfaceView>,
    theme: Theme,
    result: Option<String>,
}

impl Gallery {
    fn new(document: Document, cx: &mut Context<Self>) -> Self {
        let theme = Theme::default();
        let surface = cx.new(|_| SurfaceView::new(document, theme));
        cx.subscribe(&surface, |gallery, _, event: &Action, cx| {
            gallery.result = Some(receipt(&event.message["action"]));
            cx.notify();
        })
        .detach();
        Self {
            surface,
            theme,
            result: None,
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.theme = if self.theme == Theme::default() {
            Theme {
                bg: rgb(0xf6f5f0).into(),
                panel: rgb(0xffffff).into(),
                text: rgb(0x27241f).into(),
                muted: rgb(0x69655f).into(),
                border: rgb(0xe3e0d8).into(),
                accent: rgb(0xad4608).into(),
                on_accent: rgb(0xffffff).into(),
                danger: rgb(0xb33b32).into(),
            }
        } else {
            Theme::default()
        };
        self.surface
            .update(cx, |view, cx| view.set_theme(self.theme, cx));
        cx.notify();
    }
}

fn receipt(action: &Value) -> String {
    let details = &action["context"];
    if action["name"] == "create_estimate"
        && let (Some(name), Some(total)) = (details["workshop"].as_str(), details["total"].as_str())
    {
        return format!("Estimate created  ·  {name}  ·  {total}");
    }
    let label = action["userMessage"]
        .as_str()
        .or_else(|| action["name"].as_str())
        .unwrap_or("Action");
    format!("{label}  ·  {details}")
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme;
        let narrow = window.viewport_size().width < px(460.);
        let mode = if t == Theme::default() {
            "Light theme"
        } else {
            "Dark theme"
        };
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(34.))
            .child(
                div().flex().items_end().gap(px(2.)).children(
                    [9., 16., 12.]
                        .map(|height| div().rounded_full().w(px(4.)).h(px(height)).bg(t.accent)),
                ),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child("Roder"),
            )
            .when(!narrow, |d| {
                d.child(div().text_color(t.muted).child("A2UI 1.0"))
            })
            .child(div().flex_1())
            .child(
                div()
                    .id("theme")
                    .role(gpui::accesskit::Role::Button)
                    .aria_label(mode)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded(px(8.))
                    .px(px(11.))
                    .py(px(5.))
                    .border_1()
                    .border_color(t.border)
                    .text_color(t.muted)
                    .focus_visible(move |s| s.border_color(t.accent))
                    .hover(move |s| s.bg(t.panel).text_color(t.text))
                    .on_click(cx.listener(|gallery, _, _, cx| gallery.toggle_theme(cx)))
                    .child(mode),
            );
        let content = div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .w_full()
            .max_w(px(550.))
            .mx_auto()
            .child(header)
            .child(self.surface.clone())
            .when_some(self.result.clone(), |d, line| {
                d.child(
                    div()
                        .id("result")
                        .role(gpui::accesskit::Role::Status)
                        .aria_label(line.clone())
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(4.))
                        .child(div().size(px(7.)).flex_none().rounded_full().bg(t.accent))
                        .child(div().min_w_0().text_color(t.text).child(line)),
                )
            });
        div()
            .id("gallery")
            .on_key_down(|event, w, cx| {
                let key = &event.keystroke;
                if key.key == "tab" {
                    if key.modifiers.shift {
                        w.focus_prev(cx)
                    } else {
                        w.focus_next(cx)
                    }
                    cx.stop_propagation();
                    w.prevent_default();
                } else if key.modifiers.platform && matches!(key.key.as_str(), "w" | "q") {
                    w.remove_window();
                }
            })
            .size_full()
            .overflow_y_scroll()
            .text_size(px(13.))
            .line_height(px(19.))
            .bg(t.bg)
            .text_color(t.text)
            .p(px(if narrow { 12. } else { 26. }))
            .child(content)
    }
}

#[test]
fn workshop_total_tracks_the_surface_model() {
    let mut document = Document::from_json(PLANNER).unwrap();
    fn estimate(document: &Document) -> Value {
        document
            .surface("workshop")
            .unwrap()
            .props("estimate", "")
            .unwrap()["text"]
            .clone()
    }
    assert_eq!(estimate(&document), "£376.00");
    document
        .apply(&serde_json::json!({"version":"1.0","updateDataModel":{
            "surfaceId":"workshop","path":"/lunch","value":false
        }}))
        .unwrap();
    assert_eq!(estimate(&document), "£264.00");
}
