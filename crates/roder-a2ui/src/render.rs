mod actions;
mod data;
mod layout;
mod media;
mod text;

use crate::{Action, Document, Surface, binding, document::list, inputs};
pub(crate) use actions::button;
use actions::{Target, web_url};
use anyhow::Result;
use gpui::{prelude::*, *};
use serde_json::{Value, json};
use std::rc::Rc;

/// Host-supplied colors. An agent cannot change application chrome.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub bg: Hsla,
    pub panel: Hsla,
    pub text: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub danger: Hsla,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            bg: rgb(0x1a1917).into(),
            panel: rgb(0x262523).into(),
            text: rgb(0xf4f3ef).into(),
            muted: rgb(0xaba9a4).into(),
            border: rgb(0x413f3b).into(),
            accent: rgb(0xff9859).into(),
            on_accent: rgb(0x271407).into(),
            danger: rgb(0xff897d).into(),
        }
    }
}

/// An embeddable GPUI entity. Subscribe to [Action] to handle agent events.
pub struct SurfaceView {
    document: Document,
    theme: Theme,
    feedback: Option<String>,
}

impl EventEmitter<Action> for SurfaceView {}

impl SurfaceView {
    pub fn new(document: Document, theme: Theme) -> Self {
        Self {
            document,
            theme,
            feedback: None,
        }
    }
    pub fn document(&self) -> &Document {
        &self.document
    }
    pub fn apply(&mut self, message: &Value, cx: &mut Context<Self>) -> Result<()> {
        self.document.apply(message)?;
        self.feedback = None;
        cx.notify();
        Ok(())
    }
    /// Feed the unconsumed suffix of a streaming JSON or JSONL block.
    pub fn append_json(
        &mut self,
        input: &str,
        streaming: bool,
        cx: &mut Context<Self>,
    ) -> Result<usize> {
        let n = self.document.append_json(input, streaming)?;
        if n > 0 {
            self.feedback = None;
            cx.notify();
        }
        Ok(n)
    }
    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        if self.theme != theme {
            self.theme = theme;
            cx.notify();
        }
    }
}

impl Render for SurfaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let mut body = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_color(theme.text)
            .text_size(px(13.))
            .line_height(px(19.));
        let mut budget = Budget {
            items: 8192,
            pixels: 16 * 1024 * 1024,
            nodes: 1024,
            bytes: 4 * 1024 * 1024,
        };
        for surface in self.document.surfaces() {
            let mut scene = Scene {
                surface,
                theme,
                view: cx.weak_entity(),
                budget: &mut budget,
                window,
                cx,
                form: None,
                depth: 0,
                in_dialog: false,
                occurrences: Default::default(),
            };
            body = body.child(scene.node("root", ""));
        }
        let error =
            if budget.nodes == 0 || budget.items == 0 || budget.pixels == 0 || budget.bytes == 0 {
                Some("Surface display limit reached".to_owned())
            } else {
                self.feedback.clone()
            };
        body.when_some(error, |d, msg| {
            d.child(div().text_color(theme.danger).child(msg))
        })
    }
}

struct Budget {
    items: usize,
    pixels: usize,
    nodes: usize,
    bytes: usize,
}
struct Scene<'a> {
    surface: &'a Surface,
    theme: Theme,
    view: WeakEntity<SurfaceView>,
    budget: &'a mut Budget,
    window: &'a mut Window,
    cx: &'a mut App,
    form: Option<Target>,
    depth: usize,
    in_dialog: bool,
    occurrences: std::collections::HashMap<String, usize>,
}

#[derive(Clone, Copy)]
enum Kind {
    Layout,
    Input,
    Button,
    Text,
    Data,
    Media,
    Composite,
    Overlay,
    Tabs,
}

fn category(kind: &str) -> Option<Kind> {
    Some(match kind {
        "Box" | "Row" | "Column" | "Grid" | "GridItem" | "Card" | "Flow" | "FlowItem"
        | "Carousel" | "CarouselItem" | "Spacer" | "Divider" | "Form" => Kind::Layout,
        "Title" | "Text" | "Label" | "Caption" | "Bold" | "Italic" | "Underline"
        | "Strikethrough" | "Badge" | "Blockquote" | "Code" | "Markdown" | "Math"
        | "ShimmerText" | "Link" | "Tooltip" | "PulseIndicator" => Kind::Text,
        "Button" | "Pressable" => Kind::Button,
        "TextField" | "TextArea" | "Select" | "CheckBox" | "Radio" | "RadioGroup" | "Slider"
        | "SegmentedControl" | "ChoicePicker" | "DateTimeInput" => Kind::Input,
        "Table" | "TableSection" | "TableRow" | "TableCell" | "List" | "ListItem" | "Chart"
        | "Map" => Kind::Data,
        "Svg" | "Image" | "Icon" | "Favicon" | "Video" | "AudioPlayer" | "ImageGrid"
        | "CarouselMediaItem" => Kind::Media,
        "Modal" | "Popover" | "FlashcardFlip" => Kind::Overlay,
        "PopoverTrigger" | "PopoverContent" => Kind::Layout,
        "LinkCard" | "Citation" | "FollowUp" | "EntityCard" => Kind::Composite,
        "Tabs" => Kind::Tabs,
        _ => return None,
    })
}
pub(super) fn supported(kind: &str) -> bool {
    category(kind).is_some()
}

fn string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => String::new(),
    }
}
fn number(value: &Value, fallback: f32) -> f32 {
    value
        .as_f64()
        .map(|n| n as f32)
        .or_else(|| value.as_str()?.trim_end_matches("px").parse().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(fallback)
        .clamp(0., 1200.)
}

impl Scene<'_> {
    fn node(&mut self, id: &str, scope: &str) -> AnyElement {
        if self.depth >= 32 || self.budget.nodes == 0 || self.budget.bytes == 0 {
            return div().into_any_element();
        }
        self.budget.nodes -= 1;
        let Some(p) = self.surface.props(id, scope) else {
            return div().into_any_element();
        };
        let Some(kind) = p["component"].as_str() else {
            return div().into_any_element();
        };
        self.budget.bytes = self
            .budget
            .bytes
            .saturating_sub(serde_json::to_vec(&p).map_or(0, |v| v.len()));
        // Include elements synthesized from inline collections as well as
        // explicit child nodes. A template can repeat a whole table.
        let items = match kind {
            "Table" => 16 * (1 + list(&p["rows"]).len().min(128)),
            "Chart" => 16 * (1 + list(&p["data"]).len().min(128)),
            "List" | "FollowUp" => list(&p["items"]).len(),
            "Map" => list(&p["markers"]).len(),
            "ImageGrid" => list(&p["images"]).len(),
            "Tabs" => list(&p["tabs"]).len(),
            _ => list(&p["options"]).len(),
        };
        self.budget.items = self.budget.items.saturating_sub(items);
        if self.budget.items == 0 || self.budget.bytes == 0 {
            return div().into_any_element();
        }
        // A definition can occur more than once in a layout. Share its
        // model but give each instance its own GPUI focus and selection.
        let identity = json!([self.surface.id(), id, scope, kind]).to_string();
        let count = self.occurrences.entry(identity.clone()).or_default();
        let key: SharedString = format!("{identity}-{count}").into();
        *count += 1;
        let t = self.theme;
        let target = Target::new(self, id, scope);
        let saved = self.form.clone();
        if kind == "Form" {
            self.form = Some(target.clone());
        }
        self.depth += 1;
        let content = match category(kind) {
            Some(Kind::Layout) => self.layout(kind, &p, scope),
            Some(Kind::Text) => self.text(kind, &p, scope),
            Some(Kind::Data) => {
                let kids = if kind == "Table" && p["rows"].is_array() {
                    data::cell_ids(&p)
                        .into_iter()
                        .take(self.budget.nodes)
                        .map(|child| self.node(child, scope))
                        .collect()
                } else {
                    self.children(&p, scope)
                };
                let row = data::render(kind, &p, t, kids);
                if kind == "ListItem" && (p.get("action").is_some() || p.get("onClick").is_some()) {
                    button(
                        "item",
                        string(&p["label"]),
                        t,
                        actions::disabled(&p),
                        move |_, _, cx| target.activate(cx),
                    )
                    .child(row)
                    .into_any_element()
                } else {
                    row
                }
            }
            Some(Kind::Media) if kind == "CarouselMediaItem" => div()
                .child(media::render(kind, &p, t, &mut self.budget.pixels))
                .children(self.children(&p, scope))
                .into_any_element(),
            Some(Kind::Media) => media::render(kind, &p, t, &mut self.budget.pixels),
            Some(Kind::Button) => self.pressable(&p, target, scope),
            Some(Kind::Composite) => self.composite(kind, &p, target),
            Some(Kind::Tabs) => self.tabs(&p, target, scope),
            Some(Kind::Overlay) => self.overlay(kind, &p, target, scope),
            Some(Kind::Input) => {
                let touched = self.surface.touched(id, scope);
                let notice = binding::validation(&p["checks"]).filter(|_| touched);
                let input = inputs::render(
                    kind,
                    key.clone(),
                    &p,
                    t,
                    Rc::new(move |key, v, _, cx| target.edit(key, v, cx)),
                    self.window,
                    self.cx,
                );
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(input)
                    .when_some(notice, |d, notice| {
                        let color = if notice.blocking { t.danger } else { t.muted };
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(color)
                                .child(notice.message),
                        )
                    })
                    .into_any_element()
            }
            None => div().into_any_element(),
        };
        self.form = saved;
        self.depth -= 1;
        let ax = &p["accessibility"];
        let mut item = div().min_w_0().max_w_full();
        let weight = number(&p["weight"], number(&p["flex"], 0.));
        if kind == "TableCell" && p["width"].is_null() {
            item = item
                .flex_1()
                .flex_grow(number(&p["colSpan"], 1.).clamp(1., 16.));
        }
        if weight > 0. {
            item = item.flex_1().flex_grow(weight.min(100.));
        }
        if p["width"] == "100%" || self.depth == 0 {
            item = item.w_full();
        } else if p["width"].is_number() {
            item = item.w(px(number(&p["width"], 0.)));
        }
        if p["maxWidth"].is_number() {
            item = item.max_w(px(number(&p["maxWidth"], 0.)));
        }
        item.id(key)
            .when_some(ax["label"].as_str(), |d, s| d.aria_label(s.to_owned()))
            .when_some(ax["description"].as_str(), |d, s| {
                d.aria_description(s.to_owned())
            })
            .child(content)
            .into_any_element()
    }

    fn children(&mut self, p: &Value, scope: &str) -> Vec<AnyElement> {
        if let Some(id) = p["child"].as_str() {
            return vec![self.node(id, scope)];
        }
        let children = &p["children"];
        if let (Some(id), Some(path)) =
            (children["componentId"].as_str(), children["path"].as_str())
        {
            let path = binding::pointer(scope, path);
            let count = self
                .surface
                .data()
                .pointer(&path)
                .and_then(Value::as_array)
                .map_or(0, Vec::len);
            return (0..count.min(self.budget.nodes))
                .map(|i| self.node(id, &format!("{path}/{i}")))
                .collect();
        }
        list(children)
            .iter()
            .take(self.budget.nodes)
            .filter_map(Value::as_str)
            .map(|id| self.node(id, scope))
            .collect()
    }
}
