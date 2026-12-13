//! Render CommonMark into GPUI text runs and native code blocks.
mod links;
use crate::theme::ChromeColors;
use gpui::{prelude::*, *};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd, TextMergeStream};
use std::ops::Range;

#[cfg(target_os = "macos")]
pub(crate) const MONO: &str = "Menlo";
#[cfg(not(target_os = "macos"))]
pub(crate) const MONO: &str = "monospace";

#[derive(Default)]
struct Block {
    text: String,
    runs: Vec<(Range<usize>, HighlightStyle)>,
    fonts: Vec<(Range<usize>, SharedString)>,
    links: Vec<links::Link>,
    code: bool,
    heading: bool,
}
impl Block {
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
    fn finish(&mut self, blocks: &mut Vec<Self>) {
        if !self.text.is_empty() {
            blocks.push(std::mem::take(self));
        }
    }
}
fn parse(source: &str, accent: Rgba) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut block = Block::default();
    let (mut bold, mut italic, mut strike) = (0usize, 0usize, 0usize);
    let mut lists = Vec::<Option<u64>>::new();
    let mut link = None;
    for event in TextMergeStream::new(Parser::new_ext(
        source,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    )) {
        match event {
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold = bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => strike += 1,
            Event::End(TagEnd::Strikethrough) => strike = strike.saturating_sub(1),
            Event::Start(Tag::Heading { .. }) => {
                block.finish(&mut blocks);
                block.heading = true;
            }
            Event::Start(Tag::CodeBlock(_)) => {
                block.finish(&mut blocks);
                block.code = true;
            }
            Event::Start(Tag::List(start)) => lists.push(start),
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                block.finish(&mut blocks);
                let prefix = match lists.last_mut() {
                    Some(Some(n)) => {
                        let s = format!("{n}. ");
                        *n += 1;
                        s
                    }
                    _ => "• ".into(),
                };
                block.text.push_str(&prefix);
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                link = Some((block.text.len(), dest_url.to_string()))
            }
            Event::End(TagEnd::Link) => {
                if let Some((start, url)) = link.take() {
                    block.finish_link(start, url);
                }
            }
            Event::End(
                TagEnd::Heading(_)
                | TagEnd::Paragraph
                | TagEnd::CodeBlock
                | TagEnd::Item
                | TagEnd::TableRow
                | TagEnd::TableHead,
            ) => block.finish(&mut blocks),
            Event::End(TagEnd::TableCell) => block.text.push_str("    "),
            Event::SoftBreak => block.text.push(' '),
            Event::HardBreak => block.text.push('\n'),
            Event::TaskListMarker(checked) => {
                block.text.push_str(if checked { "☑ " } else { "☐ " })
            }
            Event::Rule => {
                block.finish(&mut blocks);
                block.text.push('─');
                block.finish(&mut blocks);
            }
            Event::Code(text) => block.append(
                &text,
                HighlightStyle {
                    color: Some(accent.into()),
                    background_color: Some(accent.opacity(0.12).into()),
                    ..Default::default()
                },
                true,
            ),
            Event::Text(text) => {
                let style = HighlightStyle {
                    font_weight: (bold > 0).then_some(FontWeight::BOLD),
                    font_style: (italic > 0).then_some(FontStyle::Italic),
                    strikethrough: (strike > 0).then_some(StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                    ..Default::default()
                };
                if block.code || link.is_some() {
                    block.append(&text, style, false);
                } else {
                    block.prose(&text, style);
                }
            }
            Event::Html(text) | Event::InlineHtml(text) => {
                block.append(&text, HighlightStyle::default(), false);
            }
            _ => {}
        }
    }
    block.finish(&mut blocks);
    blocks
}

pub fn render(
    message: usize,
    source: &str,
    accent: Rgba,
    colors: ChromeColors,
    selection: &crate::selection::Selection,
    cx: &Context<crate::workspace::Workspace>,
) -> Div {
    let mut body = div()
        .id(("markdown", message))
        .role(Role::Label)
        .aria_label(source.to_owned())
        .flex()
        .flex_col()
        .gap(px(10.));
    for (i, b) in parse(source, accent).into_iter().enumerate() {
        let decorations = b
            .links
            .iter()
            .map(links::Link::decoration)
            .filter(|r| !r.is_empty())
            .collect();
        let styled = StyledText::new(b.text.clone())
            .with_highlights(selection.highlights(
                (message, i),
                &b.text,
                b.runs,
                decorations,
                accent,
            ))
            .with_font_family_overrides(b.fonts);
        let layout = styled.layout().clone();
        let mut row = crate::selection::selectable((message, i), b.text.len(), layout, cx).when(
            b.heading,
            |d| {
                d.text_size(px(18.))
                    .line_height(px(25.))
                    .font_weight(FontWeight::SEMIBOLD)
            },
        );
        if b.code {
            row = row
                .font_family(MONO)
                .text_size(px(13.))
                .line_height(px(19.))
                .bg(colors.panel)
                .rounded_md()
                .p_3()
                .child(
                    crate::workspace::control(("copy-code", i), "Copy code").on_click(
                        move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(b.text.clone()))
                        },
                    ),
                );
        }
        body = body.child(links::inline(row, i, styled, b.links, colors, cx));
    }
    div().child(body)
}
