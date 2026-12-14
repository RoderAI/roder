use super::{Alignment, HeadingLevel, Kind, heading_metrics, parse};
use gpui::{FontWeight, rgb};

#[test]
fn provider_citations_do_not_flash_during_streaming_or_break_links() {
    let marker = "\u{e200}cite\u{e202}turn749134search0\u{e202}turn749134search11\u{e201}";
    for (end, _) in marker.char_indices() {
        let source = format!("Answer.{}", &marker[..end]);
        assert_eq!(parse(&source, rgb(0))[0].text, "Answer.");
    }
    let source =
        format!("Answer. {marker} [Source](https://example.org)\n\n{marker}\n\n`{marker}`");
    let blocks = parse(&source, rgb(0));
    assert_eq!(blocks.len(), 2);
    assert!(blocks[0].text.starts_with("Answer. Source"));
    assert_eq!(blocks[0].links.len(), 1);
    assert_eq!(blocks[1].text, marker);
    assert_eq!(
        parse("a \u{e200}cite\u{e202}turn1search0 more", rgb(0))[0].text,
        "a more"
    );
}

#[test]
fn benchmark_table_keeps_header_alignment_formatting_and_empty_cells() {
    let blocks = parse(
        "## Initial measurements\n\n| Metric | Result |\n| :--- | ---: |\n| Elapsed time | **222.15 ms** |\n| Simulated inference waits | `200 ms` |\n| [Metered kernel CPU](https://example.org) | |\n\nText after the table.",
        rgb(0),
    );
    assert_eq!(blocks.len(), 3);
    assert!(matches!(blocks[0].kind, Kind::Heading(HeadingLevel::H2)));
    let Kind::Table(table) = &blocks[1].kind else {
        panic!("expected a table")
    };
    assert_eq!(table.alignments, [Alignment::Left, Alignment::Right]);
    assert_eq!(table.rows.len(), 4);
    assert_eq!(table.rows[0][0].text, "Metric");
    assert_eq!(table.rows[0][1].text, "Result");
    assert_eq!(
        table.rows[1][1].runs[0].1.font_weight,
        Some(FontWeight::BOLD)
    );
    assert_eq!(table.rows[2][1].fonts[0].0, 0..6);
    assert_eq!(table.rows[3][0].links.len(), 1);
    assert!(table.rows[3][1].text.is_empty());
    assert_eq!(blocks[2].text, "Text after the table.");
}

#[test]
fn tables_have_a_single_larger_gap_on_either_side() {
    let blocks = parse(
        "Before\n\nA | B\n---|---\n1 | 2\n\nAfter\n\nMore text",
        rgb(0),
    );
    let [before, table, after, more] = blocks.as_slice() else {
        panic!("expected a table between paragraphs")
    };
    assert_eq!(table.gap_before(before), 12.);
    assert_eq!(after.gap_before(table), 12.);
    assert_eq!(table.gap_before(table), 12.);
    assert_eq!(more.gap_before(after), 9.);
}

#[test]
fn streaming_table_closes_cleanly_at_partial_row() {
    let blocks = parse("A | B\n---|---\nfirst | second\nnew", rgb(0));
    let Kind::Table(t) = &blocks[0].kind else {
        panic!("expected a table")
    };
    assert_eq!(t.rows[2][0].text, "new");
    assert!(t.rows[2][1].text.is_empty());
}

#[test]
fn nested_lists_preserve_numbering_indent_and_only_one_task_marker() {
    let blocks = parse(
        "9. First\n   - [x] Done\n   - [ ] Open\n10. Second\n\nAfter",
        rgb(0),
    );
    let markers: Vec<_> = blocks.iter().map(|b| b.marker.as_deref()).collect();
    assert_eq!(
        markers,
        [Some("9."), Some("☑"), Some("☐"), Some("10."), None]
    );
    assert_eq!(blocks[1].text, "Done");
    assert_eq!(blocks[1].indent, blocks[0].gutter);
    assert_eq!(blocks[0].gutter, blocks[3].gutter);
    assert_eq!(blocks[3].indent, 0.);
    assert_eq!(blocks[3].gap_before(&blocks[2]), 4.);
    assert_eq!(blocks[4].gap_before(&blocks[3]), 9.);
}

#[test]
fn loose_list_continuations_keep_gutter_without_duplicating_number() {
    let blocks = parse("1. First\n\n   Second paragraph\n\n2. Next", rgb(0));
    assert!(blocks[1].marker.is_none());
    assert_eq!(blocks[1].gutter, blocks[0].gutter);
    assert_eq!(blocks[2].marker.as_deref(), Some("2."));
}

#[test]
fn headings_are_scaled_and_quotes_rules_and_fences_are_distinct() {
    let blocks = parse(
        "# Top\n\n> line<br>second\n\n---\n\n```rust extra\nfn main() {}\n```\n\n### Small",
        rgb(0),
    );
    assert!(heading_metrics(HeadingLevel::H1).0 > heading_metrics(HeadingLevel::H3).0);
    assert_eq!(blocks[1].text, "line\nsecond");
    assert_eq!(blocks[1].quote_depth, 1);
    assert!(matches!(blocks[2].kind, Kind::Rule));
    assert!(matches!(&blocks[3].kind, Kind::Code(language) if language == "rust"));
    assert_eq!(blocks[3].text, "fn main() {}\n");
    assert_eq!(blocks[3].quote_depth, 0);
    assert!(matches!(blocks[4].kind, Kind::Heading(HeadingLevel::H3)));
}

#[test]
fn flash_skill_examples_decode_as_native_surfaces() {
    let blocks = parse(
        include_str!("../../../roder-skills/builtin/flash-a2ui/SKILL.md"),
        rgb(0),
    );
    let docs = blocks
        .iter()
        .filter(|block| matches!(&block.kind, Kind::Code(language) if language == "a2ui"))
        .map(|block| roder_a2ui::Document::from_json(&block.text).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(docs.len(), 2);
    assert!(docs[1].surface("plan").is_some());
    let doc = &docs[0];
    let props = doc.surface("latency").unwrap().props("root", "").unwrap();
    assert_eq!(props["chartType"], "bar");
    assert_eq!(props["data"][0]["ms"], 42);
}
