//! Keep block structure while accumulating styled runs for each text layout.
use super::{Block, Kind, Table};
use gpui::{FontStyle, FontWeight, HighlightStyle, Rgba, StrikethroughStyle, px};
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd, TextMergeStream};

struct List {
    next: Option<u64>,
    marker: Option<String>,
    width: f32,
}

impl List {
    fn new(next: Option<u64>) -> Self {
        let width = match next {
            Some(n) => 10. + 8. * (n.max(10).ilog10() + 1) as f32,
            None => 17.,
        };
        Self {
            next,
            marker: None,
            width,
        }
    }

    fn start_item(&mut self) {
        self.marker = Some(if let Some(n) = &mut self.next {
            let label = format!("{n}.");
            *n += 1;
            label
        } else {
            "•".into()
        });
    }
}

#[derive(Default)]
struct Document {
    blocks: Vec<Block>,
    current: Block,
    lists: Vec<List>,
    quote_depth: usize,
}

impl Document {
    fn finish(&mut self) {
        let mut block = std::mem::take(&mut self.current);
        if block.text.is_empty() && !matches!(block.kind, Kind::Table(_) | Kind::Rule) {
            return;
        }
        block.quote_depth = self.quote_depth;
        if let Some((level, ancestors)) = self.lists.split_last_mut() {
            block.marker = level.marker.take();
            block.gutter = level.width;
            block.indent = ancestors.iter().map(|l| l.width).sum::<f32>().min(96.);
        }
        self.blocks.push(block);
    }
}

pub(super) fn parse(source: &str, ink: Rgba) -> Vec<Block> {
    let mut doc = Document::default();
    let mut table: Option<Table> = None;
    let (mut bold, mut italic, mut strike) = (0usize, 0usize, 0usize);
    let mut link = None;
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in TextMergeStream::new(Parser::new_ext(source, options)) {
        match event {
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold = bold.saturating_sub(1),
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => strike += 1,
            Event::End(TagEnd::Strikethrough) => strike = strike.saturating_sub(1),
            Event::Start(Tag::Heading { level, .. }) => {
                doc.finish();
                doc.current.kind = Kind::Heading(level);
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                doc.finish();
                let language = match kind {
                    CodeBlockKind::Indented => String::new(),
                    CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .unwrap_or_default()
                        .to_owned(),
                };
                doc.current.kind = Kind::Code(language);
            }
            Event::Start(Tag::BlockQuote(_)) => {
                doc.finish();
                doc.quote_depth += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                doc.finish();
                doc.quote_depth = doc.quote_depth.saturating_sub(1);
            }
            Event::Start(Tag::List(start)) => {
                doc.finish();
                doc.lists.push(List::new(start));
            }
            Event::End(TagEnd::List(_)) => {
                doc.finish();
                doc.lists.pop();
            }
            Event::Start(Tag::Item) => {
                doc.finish();
                if let Some(list) = doc.lists.last_mut() {
                    list.start_item();
                }
            }
            Event::TaskListMarker(checked) => {
                if let Some(list) = doc.lists.last_mut() {
                    list.marker = Some(if checked { "☑" } else { "☐" }.into());
                }
            }
            Event::Start(Tag::Table(alignments)) => {
                doc.finish();
                table = Some(Table {
                    alignments,
                    rows: Vec::new(),
                });
            }
            Event::Start(Tag::TableHead | Tag::TableRow) => {
                if let Some(t) = &mut table {
                    t.rows.push(Vec::with_capacity(t.alignments.len()));
                }
            }
            Event::End(TagEnd::TableCell) => {
                if let Some(row) = table.as_mut().and_then(|t| t.rows.last_mut()) {
                    row.push(std::mem::take(&mut doc.current));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(table) = table.take() {
                    doc.current.kind = Kind::Table(table);
                    doc.finish();
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) if link.is_none() => {
                link = Some((doc.current.text.len(), dest_url.into_string(), TagEnd::Link))
            }
            // Flash renders image alt text. Keep the outer destination for linked images.
            Event::Start(Tag::Image { dest_url, .. }) if link.is_none() => {
                link = Some((
                    doc.current.text.len(),
                    dest_url.into_string(),
                    TagEnd::Image,
                ))
            }
            Event::End(end @ (TagEnd::Link | TagEnd::Image)) => {
                if let Some((start, url, _)) = link.take_if(|(_, _, expected)| *expected == end) {
                    doc.current.finish_link(start, url);
                }
            }
            Event::End(
                TagEnd::Heading(_)
                | TagEnd::Paragraph
                | TagEnd::CodeBlock
                | TagEnd::Item
                | TagEnd::HtmlBlock,
            ) => doc.finish(),
            Event::SoftBreak => doc.current.text.push(' '),
            Event::HardBreak => doc.current.text.push('\n'),
            Event::Rule => {
                doc.finish();
                doc.current.kind = Kind::Rule;
                doc.finish();
            }
            Event::Code(text) => doc.current.append(
                &text,
                HighlightStyle {
                    background_color: Some(ink.opacity(0.10).into()),
                    font_weight: (bold > 0).then_some(FontWeight::SEMIBOLD),
                    strikethrough: (strike > 0).then_some(StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                    ..Default::default()
                },
                true,
            ),
            Event::InlineHtml(ref html)
                if ["<br>", "<br/>", "<br />"]
                    .iter()
                    .any(|br| html.eq_ignore_ascii_case(br)) =>
            {
                doc.current.text.push('\n')
            }
            Event::Text(ref text) | Event::Html(ref text) | Event::InlineHtml(ref text) => {
                let style = HighlightStyle {
                    font_weight: (bold > 0).then_some(FontWeight::BOLD),
                    font_style: (italic > 0).then_some(FontStyle::Italic),
                    strikethrough: (strike > 0).then_some(StrikethroughStyle {
                        thickness: px(1.),
                        color: None,
                    }),
                    ..Default::default()
                };
                if matches!(doc.current.kind, Kind::Code(_)) || !matches!(event, Event::Text(_)) {
                    doc.current.append(text, style, false);
                } else {
                    let text = super::citations::clean(text);
                    if link.is_some() {
                        doc.current.append(&text, style, false);
                    } else {
                        doc.current.prose(&text, style);
                    }
                }
            }
            _ => {}
        }
    }
    doc.finish();
    doc.blocks
}
