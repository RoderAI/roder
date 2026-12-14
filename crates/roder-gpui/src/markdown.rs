//! CommonMark is laid out as native GPUI text, lists, code and tables.
mod citations;
mod code;
mod links;
mod parse;
mod table;
#[cfg(test)]
mod tests;

use crate::{
    selection::{self, Selection},
    theme::ChromeColors,
    typography,
    workspace::Workspace,
};
use gpui::{prelude::*, *};
use parse::parse;
use pulldown_cmark::{Alignment, HeadingLevel};
use std::ops::Range;

#[cfg(target_os = "macos")]
pub(crate) const MONO: &str = "Menlo";
#[cfg(not(target_os = "macos"))]
pub(crate) const MONO: &str = "monospace";

#[derive(Clone)]
struct Table {
    alignments: Vec<Alignment>,
    rows: Vec<Vec<Block>>,
}

impl Table {
    fn column_count(&self) -> usize {
        self.rows
            .iter()
            .map(Vec::len)
            .max()
            .unwrap_or(0)
            .max(self.alignments.len())
    }
}

#[derive(Clone, Default)]
enum Kind {
    #[default]
    Prose,
    Heading(HeadingLevel),
    Code(String),
    Table(Table),
    Rule,
}

#[derive(Clone, Default)]
struct Block {
    kind: Kind,
    text: String,
    runs: Vec<(Range<usize>, HighlightStyle)>,
    fonts: Vec<(Range<usize>, SharedString)>,
    links: Vec<links::Link>,
    quote_depth: usize,
    indent: f32,
    gutter: f32,
    marker: Option<String>,
}

impl Block {
    fn trim_code_terminator(&mut self) {
        if self.text.ends_with('\n') {
            self.text.pop();
        }
    }

    fn append(&mut self, value: &str, style: HighlightStyle, mono: bool) {
        if value.is_empty() {
            return;
        }
        let start = self.text.len();
        self.text.push_str(value);
        let range = start..self.text.len();
        if mono {
            self.fonts.push((range.clone(), MONO.into()));
        }
        self.runs.push((range, style));
    }

    fn gap_before(&self, previous: &Block) -> f32 {
        if matches!(self.kind, Kind::Table(_)) || matches!(previous.kind, Kind::Table(_)) {
            12.
        } else if matches!(self.kind, Kind::Heading(_)) {
            9.
        } else if matches!(previous.kind, Kind::Heading(_)) {
            3.
        } else if self.gutter > 0. && previous.gutter > 0. {
            2.
        } else if self.quote_depth > 0 && previous.quote_depth > 0 {
            0.
        } else {
            6.
        }
    }
}

fn heading_metrics(level: HeadingLevel) -> (f32, f32) {
    match level {
        HeadingLevel::H1 => (16., 23.),
        HeadingLevel::H2 => (typography::TITLE, 22.),
        HeadingLevel::H3 => (14., typography::BODY_LINE),
        _ => (typography::BODY, typography::BODY_LINE),
    }
}

// Each shaped run of text gets a position in reading order, including list
// markers and individual cells. The same order is used for drag selection.
struct Renderer<'a> {
    message: usize,
    next: usize,
    accent: Rgba,
    colors: ChromeColors,
    selection: &'a Selection,
    cx: &'a Context<'a, Workspace>,
}

impl Renderer<'_> {
    fn text(&mut self, block: Block, row: Div) -> AnyElement {
        let index = self.next;
        self.next += 1;
        let id = (self.message, index);
        let highlights = self
            .selection
            .highlights(id, &block.text, block.runs, self.accent);
        let len = block.text.len();
        let styled = StyledText::new(block.text)
            .with_highlights(highlights)
            .with_font_family_overrides(block.fonts);
        let row = selection::selectable(row, id, len, styled.layout().clone(), self.cx);
        links::inline(row, index, styled, block.links, self.colors, self.cx).into_any_element()
    }

    fn block(
        &mut self,
        mut block: Block,
        index: usize,
        gap: f32,
        surface: Option<Entity<roder_a2ui::SurfaceView>>,
    ) -> Div {
        let colors = self.colors;
        let mut row = div()
            .mt(px(gap))
            .w_full()
            .min_w_0()
            .flex()
            .items_start()
            .pl(px(block.indent));
        let marker = block.marker.take();
        if block.gutter > 0. {
            let mut slot = div()
                .flex_none()
                .w(px(block.gutter))
                .flex()
                .pr(px(6.))
                .justify_end()
                .text_color(colors.muted);
            if let Some(text) = marker {
                let label = Block {
                    text,
                    ..Default::default()
                };
                slot = slot.child(self.text(label, div().whitespace_nowrap()));
            }
            row = row.child(slot);
        }
        let body = div().flex_1().min_w_0().when(block.quote_depth > 0, |d| {
            d.border_l_2()
                .border_color(colors.border)
                .pl(px(10. * block.quote_depth.min(4) as f32))
                .py(px(3.))
                .text_color(colors.muted)
        });
        let element = match std::mem::take(&mut block.kind) {
            Kind::Table(table) => self.table(table, index).into_any_element(),
            Kind::Code(language) => {
                if let Some(view) = surface {
                    // Keep selection offsets in sync with copy_blocks' source slot.
                    self.next += 1;
                    div()
                        .w_full()
                        // Enter activates a focused GPUI button on key-up.
                        // Keep editing and activation keys out of the composer.
                        .on_key_down(|event, _, cx| {
                            let k = &event.keystroke;
                            if matches!(k.key.as_str(), "enter" | "escape" |
                                "delete" | "backspace" | "home" | "end" | "up" |
                                "down" | "left" | "right" | "pageup" | "pagedown")
                                || (k.modifiers.secondary(cx) && matches!(k.key.as_str(), "a" | "v" | "x" | "c" | "z"))
                            {
                                cx.stop_propagation();
                            }
                        })
                        .on_key_up(|_, _, cx| cx.stop_propagation())
                        .child(view)
                        .into_any_element()
                } else {
                    self.code(block, language, index)
                }
            }
            Kind::Rule => div()
                .h(px(1.))
                .w_full()
                .my_1()
                .bg(colors.border)
                .into_any_element(),
            Kind::Heading(level) => {
                let (size, height) = heading_metrics(level);
                let heading = div()
                    .text_size(px(size))
                    .line_height(px(height))
                    .font_weight(FontWeight::SEMIBOLD);
                self.text(block, heading)
            }
            Kind::Prose => self.text(block, div()),
        };
        row.child(body.child(element))
    }
}

pub fn render(
    message: usize,
    row: &std::sync::Arc<roder_tui::NativeMessage>,
    accent: Rgba,
    colors: ChromeColors,
    app: &mut crate::workspace::RowContext<'_>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) -> Div {
    // The virtual list repaints visible messages during scrolling. Keep parsed
    // blocks only while the row is on screen. Holding the immutable row in the
    // state keeps its key unique across prepends, streaming edits and themes.
    let key = ("parsed-markdown", std::sync::Arc::as_ptr(row) as usize);
    let cached =
        window.use_keyed_state(key, cx, |_, _| (row.clone(), parse(&row.text, colors.ink)));
    let blocks = cached.read(cx).1.clone();
    let mut surfaces = std::collections::HashMap::new();
    if row.role == "Roder" {
        for (i, block) in blocks.iter().enumerate() {
            if surfaces.len() == 32 {
                break;
            }
            if matches!(&block.kind, Kind::Code(language) if language == "a2ui")
                && let Some(view) =
                    app.surface((message, i), &block.text, (accent, colors), window, cx)
            {
                surfaces.insert(i, view);
            }
        }
    }
    let mut renderer = Renderer {
        message,
        next: 0,
        accent,
        colors,
        selection: app.selection,
        cx,
    };
    let mut body = div()
        .id(("markdown", message))
        .when(surfaces.is_empty(), |d| {
            d.role(Role::Label)
                .aria_label(citations::clean(&row.text).into_owned())
        })
        .w_full()
        .min_w_0()
        .flex()
        .flex_col();
    let mut gap = 0.;
    let mut blocks = blocks.into_iter().peekable();
    let mut index = 0;
    while let Some(block) = blocks.next() {
        let next_gap = blocks.peek().map_or(0., |next| next.gap_before(&block));
        body = body.child(renderer.block(block, index, gap, surfaces.remove(&index)));
        gap = next_gap;
        index += 1;
    }
    div().w_full().min_w_0().child(body)
}

/// Emit exactly one block per Renderer::text call, including list markers and
/// individual table cells. No text shaping or window state is needed for copy.
pub(crate) fn copy_blocks(source: &str, mut append: impl FnMut(&str, &str, &[Range<usize>])) {
    let mut decorations = Vec::new();
    for mut block in parse(source, rgb(0)) {
        let separator = if let Some(marker) = block.marker.take() {
            append(&marker, "\n", &[]);
            " "
        } else {
            "\n"
        };
        let mut emit = |b: &Block, separator: &str| {
            decorations.clear();
            decorations.extend(b.links.iter().map(links::Link::decoration));
            append(&b.text, separator, &decorations);
        };
        match &block.kind {
            Kind::Table(table) => {
                let empty = Block::default();
                let width = table.column_count();
                for row in &table.rows {
                    for i in 0..width {
                        let separator = if i == 0 { "\n" } else { "\t" };
                        emit(row.get(i).unwrap_or(&empty), separator);
                    }
                }
            }
            Kind::Code(_) => {
                block.trim_code_terminator();
                emit(&block, "\n");
            }
            Kind::Prose | Kind::Heading(_) => emit(&block, separator),
            Kind::Rule => {}
        }
    }
}
