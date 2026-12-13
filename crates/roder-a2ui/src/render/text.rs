use super::*;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;

fn color(name: &str, t: Theme) -> Hsla {
    match name {
        "secondary" | "muted" => t.muted,
        "danger" => t.danger,
        "primary" | "accent" => t.accent,
        "info" => t.text.blend(rgb(0x428bfa).into()),
        "success" => if t.bg.l > 0.5 {
            rgb(0x207750)
        } else {
            rgb(0x70d49c)
        }
        .into(),
        "warning" => if t.bg.l > 0.5 {
            rgb(0x985319)
        } else {
            rgb(0xf5be68)
        }
        .into(),
        "discovery" => if t.bg.l > 0.5 {
            rgb(0x714bb2)
        } else {
            rgb(0xb89bf5)
        }
        .into(),
        _ => t.text,
    }
}

impl Scene<'_> {
    pub(super) fn text(&mut self, kind: &str, p: &Value, scope: &str) -> AnyElement {
        let t = self.theme;
        let heading = kind == "Title"
            || matches!(
                p["variant"].as_str(),
                Some("h1" | "h2" | "h3" | "h4" | "h5")
            );
        let caption = kind == "Caption" || p["variant"] == "caption";
        let label = string(
            p.get("text")
                .or_else(|| p.get("code"))
                .or_else(|| p.get("label"))
                .or_else(|| p.get("content"))
                .unwrap_or(&p["value"]),
        );
        let default_color = if caption || kind == "Badge" {
            "secondary"
        } else {
            "default"
        };
        let ink = color(p["color"].as_str().unwrap_or(default_color), t);
        let size = match p["size"].as_str().or_else(|| p["variant"].as_str()) {
            Some("4xl" | "5xl") => 28.,
            Some("3xl" | "h1") => 24.,
            Some("2xl" | "h2") => 21.,
            Some("xl" | "h3") => 18.,
            Some("lg" | "h4") => 15.,
            Some("sm" | "xs" | "2xs" | "3xs") => 12.,
            _ if heading => 16.,
            _ if caption => 12.,
            _ => 13.,
        };
        let size = number(&p["fontSize"], size).clamp(10., 36.);
        let weight = match p["fontWeight"].as_str() {
            Some("bold") => FontWeight::BOLD,
            Some("medium") => FontWeight::MEDIUM,
            Some("semibold") => FontWeight::SEMIBOLD,
            _ if heading || kind == "Bold" || p["strong"] == true => FontWeight::SEMIBOLD,
            _ if kind == "Label" => FontWeight::MEDIUM,
            _ => FontWeight::NORMAL,
        };
        if kind == "Link"
            && let Some(url) = p["href"].as_str().and_then(web_url)
        {
            return button("link", label.clone(), t, false, move |_, _, cx| {
                cx.open_url(&url)
            })
            .text_color(t.accent)
            .child(div().underline().child(label))
            .child("↗")
            .into_any_element();
        }
        if kind == "Badge" {
            return div()
                .flex()
                .child(
                    div()
                        .rounded(px(if p["pill"] == true { 20. } else { 5. }))
                        .bg(ink.opacity(0.11))
                        .px(px(8.))
                        .py(px(1.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .line_height(px(17.))
                        .text_color(ink)
                        .child(label),
                )
                .into_any_element();
        }
        if kind == "PulseIndicator" {
            return div()
                .flex()
                .gap_2()
                .items_center()
                .child(div().size(px(8.)).rounded_full().bg(ink))
                .child(label)
                .into_any_element();
        }
        let line = number(&p["lineHeight"], (size * 1.42).round()).clamp(size, 64.);
        let mut body = div()
            .id("text")
            .min_w_0()
            .text_size(px(size))
            .line_height(px(line))
            .font_weight(weight)
            .text_color(ink)
            .when(!label.is_empty(), |d| {
                d.role(if heading { Role::Heading } else { Role::Label })
                    .aria_label(label.clone())
            })
            .when(kind == "Italic" || p["italic"] == true, |d| d.italic())
            .when(kind == "Underline" || p["underline"] == true, |d| {
                d.underline()
            })
            .when(kind == "Strikethrough", |d| d.line_through())
            .when(kind == "Blockquote", |d| {
                d.bg(t.text.opacity(0.05)).rounded_md().p_2()
            })
            .when(kind == "Code", |d| {
                d.bg(t.text.opacity(0.06))
                    .rounded_md()
                    .p_2()
                    .font_family("monospace")
            })
            .when(p["truncate"] == true, |d| d.truncate())
            .when_some(p["maxLines"].as_u64(), |d, n| {
                d.line_clamp(n.clamp(1, 100) as usize)
            });
        body = match p["textAlign"].as_str() {
            Some("center") => body.text_center(),
            Some("end") => body.text_right(),
            _ => body,
        };
        if kind == "Markdown"
            || (kind == "Text" && self.surface.catalog() == crate::wire::BASIC_CATALOG)
        {
            body = body.child(markdown(&label, t));
        } else if !label.is_empty() {
            body = body.child(label);
        }
        body.children(self.children(p, scope)).into_any_element()
    }
}

struct InlineMarkdown {
    raw: String,
    runs: Vec<(Range<usize>, HighlightStyle)>,
    links: Vec<(Range<usize>, String)>,
}

// Inline Markdown stays inside the surface. No recursion into generated UI,
// HTML execution or implicit fetches for image references.
fn parse_markdown(source: &str, t: Theme) -> InlineMarkdown {
    let mut raw = String::new();
    let mut runs = Vec::new();
    let mut strong = 0usize;
    let mut italic = 0usize;
    let mut strike = 0usize;
    let mut links = Vec::new();
    let mut active = None;
    for event in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH) {
        let start = raw.len();
        let mut style = HighlightStyle::default();
        match event {
            Event::Start(Tag::Strong | Tag::Heading { .. }) => strong += 1,
            Event::End(tag @ (TagEnd::Strong | TagEnd::Heading(_))) => {
                strong = strong.saturating_sub(1);
                if matches!(tag, TagEnd::Heading(_)) {
                    raw.push('\n');
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                active = web_url(&dest_url).map(|url| (start, url));
            }
            Event::End(TagEnd::Link) => {
                if let Some((from, url)) = active.take() {
                    links.push((from..start, url));
                }
            }
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => strike += 1,
            Event::End(TagEnd::Strikethrough) => strike = strike.saturating_sub(1),
            Event::Text(s) => raw.push_str(&s),
            Event::Code(s) => {
                style.background_color = Some(t.text.opacity(0.1));
                raw.push_str(&s);
            }
            Event::SoftBreak => raw.push(' '),
            Event::HardBreak | Event::End(TagEnd::Paragraph | TagEnd::Item) => raw.push('\n'),
            Event::Start(Tag::Item) => raw.push_str("• "),
            _ => {}
        }
        if strong > 0 {
            style.font_weight = Some(FontWeight::SEMIBOLD);
        }
        if italic > 0 {
            style.font_style = Some(FontStyle::Italic);
        }
        if strike > 0 {
            style.strikethrough = Some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            });
        }
        if active.is_some() {
            style.color = Some(t.accent);
            style.underline = Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            });
        }
        if start < raw.len() && style != HighlightStyle::default() {
            runs.push((start..raw.len(), style));
        }
    }
    if raw.ends_with('\n') && runs.last().is_none_or(|(r, _)| r.end < raw.len()) {
        raw.pop();
    }
    InlineMarkdown { raw, runs, links }
}

fn markdown(source: &str, t: Theme) -> AnyElement {
    let InlineMarkdown { raw, runs, links } = parse_markdown(source, t);
    let styled = StyledText::new(raw).with_highlights(runs);
    if links.is_empty() {
        return styled.into_any_element();
    }
    let ranges = links.iter().map(|(range, _)| range.clone()).collect();
    InteractiveText::new("markdown", styled)
        .on_click(ranges, move |i, _, cx| {
            cx.open_url(&links[i].1);
            cx.stop_propagation();
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{Theme, parse_markdown};

    #[test]
    fn strikethrough_and_links_share_utf8_offsets() {
        let md = parse_markdown("~~[£12](https://example.org/)~~ £9", Theme::default());
        assert_eq!(md.raw, "£12 £9");
        let (range, style) = &md.runs[0];
        assert_eq!(&md.raw[range.clone()], "£12");
        assert_eq!(range, &md.links[0].0);
        assert!(style.strikethrough.is_some());
        assert!(style.underline.is_some());
    }
}
