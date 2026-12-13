//! Link targets use the same shaped, wrapped text as pointer selection.
use super::*;
use crate::{icons::Tip, theme::ChromeColors, workspace::Workspace};
use roder_tui::transcript::links::{TranscriptLink, linkify_transcript_text};
use std::rc::Rc;

pub(super) struct Link {
    label: Range<usize>,
    end: usize,
    url: String,
}

impl Link {
    pub(super) fn decoration(&self) -> Range<usize> {
        self.label.end..self.end
    }

    fn target(&self) -> Range<usize> {
        self.label.start..self.end
    }
}

impl Block {
    pub(super) fn finish_link(&mut self, start: usize, url: String) {
        let label = start..self.text.len();
        if label.is_empty() || !web_url(&url) {
            return;
        }
        // Narrow non-breaking space keeps the text-style arrow beside its label.
        if !self.text[label.clone()].ends_with('↗') {
            self.append("\u{202f}↗\u{fe0e}", HighlightStyle::default(), false);
        }
        self.links.push(Link {
            label,
            end: self.text.len(),
            url,
        });
    }

    pub(super) fn prose(&mut self, mut text: &str, style: HighlightStyle) {
        if text.contains("http") {
            for link in linkify_transcript_text(text) {
                let TranscriptLink::Url { text: url } = link else {
                    continue;
                };
                let url = url.trim_end_matches(['.', '!', '?', ':', ';']);
                if !web_url(url) {
                    continue;
                }
                let Some((prefix, rest)) = text.split_once(url) else {
                    continue;
                };
                self.append(prefix, style, false);
                let start = self.text.len();
                self.append(url, style, false);
                self.finish_link(start, url.into());
                text = rest;
            }
        }
        self.append(text, style, false);
    }
}

fn web_url(url: &str) -> bool {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .is_some_and(|host| {
            !host.is_empty() && !host.starts_with('/') && !url.contains(char::is_whitespace)
        })
}

pub(super) fn inline(
    row: Div,
    index: usize,
    styled: StyledText,
    links: Vec<Link>,
    colors: ChromeColors,
    cx: &Context<Workspace>,
) -> Div {
    if links.is_empty() {
        return row.child(styled);
    }
    let layout = styled.layout().clone();
    let owner = cx.weak_entity();
    let links = Rc::new(links);
    let click = links.clone();
    let hover = links.clone();
    let text = InteractiveText::new(("block", index), styled)
        .on_click(links.iter().map(Link::target).collect(), move |i, _, cx| {
            if let Some(app) = owner.upgrade()
                && !app.read(cx).selection.is_active()
            {
                cx.open_url(&click[i].url);
            }
        })
        .tooltip(move |i, _, cx| {
            let link = hover.iter().find(|l| l.target().contains(&i))?;
            Some(cx.new(|_| Tip(link.url.clone(), colors)).into())
        });
    row.relative().child(text).child(
        canvas(
            |_, _, _| (),
            move |_, (), window, _| dots(&layout, &links, colors, window),
        )
        .absolute()
        .inset_0(),
    )
}

fn dots(layout: &TextLayout, links: &[Link], colors: ChromeColors, window: &mut Window) {
    let height = layout.line_height();
    let mut origin = layout.bounds().origin;
    let hovered = layout.index_for_position(window.mouse_position()).ok();
    let mut offset = 0;
    let mut next = 0;
    // GPUI maps a wrap boundary to the end of the preceding line. Intersect each
    // visual line with the label so a link starting at a wrap begins at x = 0.
    for line in layout.line_layouts() {
        let shaped = &line.unwrapped_layout;
        let y = underline_y_offset(height, line.ascent(), line.descent());
        let breaks = line
            .wrap_boundaries()
            .iter()
            .map(|b| shaped.runs[b.run_ix].glyphs[b.glyph_ix].index);
        let mut start = 0;
        for end in breaks.chain([line.len()]) {
            while next < links.len() && links[next].label.end <= offset + start {
                next += 1;
            }
            for link in &links[next..] {
                if link.label.start >= offset + end {
                    break;
                }
                let left = link.label.start.max(offset + start) - offset;
                let right = link.label.end.min(offset + end) - offset;
                let base = origin.x - shaped.x_for_index(start);
                let mut x = base + shaped.x_for_index(left);
                let limit = base + shaped.x_for_index(right);
                let ink = if hovered.is_some_and(|ix| link.target().contains(&ix)) {
                    colors.ink
                } else {
                    colors.muted
                };
                let dot = px(1.5);
                while x + dot <= limit {
                    let bounds = Bounds::new(point(x, origin.y + y), size(dot, dot));
                    window.paint_quad(fill(bounds, ink).corner_radii(dot / 2.));
                    x += px(3.5);
                }
            }
            start = end;
            origin.y += height;
        }
        offset += line.len() + 1;
    }
}
#[cfg(test)]
mod tests {
    use super::parse;
    use gpui::{FontWeight, rgb};
    #[test]
    fn links_keep_inline_formatting_and_distinct_hit_targets() {
        let blocks = parse(
            "[a **bold** café](https://example.com/a), [中文](https://example.com/b).",
            rgb(0),
        );
        let block = &blocks[0];
        assert_eq!(block.links.len(), 2);
        let first = &block.links[0];
        assert_eq!(&block.text[first.label.clone()], "a bold café");
        assert_eq!(&block.text[first.decoration()], "\u{202f}↗\u{fe0e}");
        assert!(
            block
                .runs
                .iter()
                .any(|(r, style)| &block.text[r.clone()] == "bold"
                    && style.font_weight == Some(FontWeight::BOLD))
        );
        assert_eq!(&block.text[first.end..block.links[1].label.start], ", ");
        assert_eq!(&block.text[block.links[1].label.clone()], "中文");
        assert_eq!(block.links[1].url, "https://example.com/b");
    }

    #[test]
    fn prose_urls_exclude_punctuation_and_code_and_only_web_links_open() {
        let blocks = parse(
            "See https://example.com/a. `https://example.com/b` [file](file:///tmp/doc) [other](custom:alert) <https://example.com/c>\n\n```\nhttps://example.com/d\n```",
            rgb(0),
        );
        assert_eq!(
            blocks
                .iter()
                .flat_map(|b| b.links.iter().map(|l| l.url.as_str()))
                .collect::<Vec<_>>(),
            ["https://example.com/a", "https://example.com/c"]
        );
        assert_eq!(blocks[0].text.matches('↗').count(), 2);
        assert_eq!(blocks[1].text, "https://example.com/d\n");
    }

    #[test]
    fn html_keeps_emphasis_without_linkifying_its_attributes() {
        let blocks = parse("**<span title='https://example.com'>text</span>**", rgb(0));
        let block = &blocks[0];
        assert!(block.links.is_empty());
        assert!(block.text.starts_with("<span"));
        assert!(
            block
                .runs
                .iter()
                .all(|(_, style)| style.font_weight == Some(FontWeight::BOLD))
        );
    }

    #[test]
    fn no_duplicate_arrow_or_empty_target() {
        let b = parse(
            "[](https://example.com) [Visit ↗](http://example.com) [local](./README)",
            rgb(0),
        );
        assert_eq!(b[0].links.len(), 1);
        assert_eq!(b[0].text.matches('↗').count(), 1);
    }
}
