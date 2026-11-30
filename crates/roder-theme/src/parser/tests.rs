use super::*;

#[test]
fn parses_id_class_attr_and_pseudo() {
    let sheet = parse("#composer.focused[data-mode=\"plan\"]:hover { color: red; }").unwrap();
    assert_eq!(sheet.rules.len(), 1);
    let sel = &sheet.rules[0].selectors[0];
    let simple = sel.key();
    assert_eq!(simple.id.as_deref(), Some("composer"));
    assert_eq!(simple.classes, vec!["focused".to_string()]);
    assert_eq!(simple.attrs[0].name, "data-mode");
    assert_eq!(simple.attrs[0].value.as_deref(), Some("plan"));
    assert_eq!(simple.pseudos, vec!["hover".to_string()]);
}

#[test]
fn parses_descendant_and_child_combinators() {
    let sheet = parse("#status-line .segment > .label { color: blue; }").unwrap();
    let parts = &sheet.rules[0].selectors[0].parts;
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].1, Combinator::Descendant);
    assert_eq!(parts[1].1, Combinator::Child);
    assert_eq!(parts[2].1, Combinator::None);
}

#[test]
fn parses_comma_groups() {
    let sheet = parse(".a, .b , .c { color: red; }").unwrap();
    assert_eq!(sheet.rules.len(), 1);
    assert_eq!(sheet.rules[0].selectors.len(), 3);
}

#[test]
fn collects_root_variables() {
    let sheet = parse(":root { --accent: #ff8800; --muted: gray; }").unwrap();
    assert_eq!(sheet.rules.len(), 0);
    assert_eq!(
        sheet.variables,
        vec![
            ("accent".to_string(), "#ff8800".to_string()),
            ("muted".to_string(), "gray".to_string()),
        ]
    );
}

#[test]
fn recovers_from_garbage_between_rules() {
    let sheet = parse(".a { color: red; } GARBAGE { ??? } .b { color: blue; }").unwrap();
    // The GARBAGE rule has no parseable selector; it should be dropped, the
    // rest should still parse.
    let class_lists: Vec<_> = sheet
        .rules
        .iter()
        .map(|r| r.selectors[0].key().classes.clone())
        .collect();
    assert!(class_lists.contains(&vec!["a".to_string()]));
    assert!(class_lists.contains(&vec!["b".to_string()]));
}

#[test]
fn handles_important_marker() {
    let sheet = parse(".x { color: red !important; }").unwrap();
    assert!(sheet.rules[0].declarations[0].important);
}

#[test]
fn rejects_oversize_input() {
    let huge = "a".repeat(SIZE_LIMIT_BYTES + 1);
    assert!(matches!(parse(&huge), Err(ParseError::TooLarge { .. })));
}

#[test]
fn specificity_tuples() {
    let sheet = parse("#id .c[attr]:pseudo { color: red; } .a .b { color: red; }").unwrap();
    assert_eq!(sheet.rules[0].selectors[0].specificity(), (1, 3, 0));
    assert_eq!(sheet.rules[1].selectors[0].specificity(), (0, 2, 0));
}

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn gen_range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }
}

#[test]
fn malformed_single_quote_attr_selector_does_not_panic() {
    for input in [
        r#".x[a="] { color: red; }"#,
        r#".x[a='] { color: red; }"#,
        r#".x[=] { color: red; }"#,
        r#".x[a=""] { color: red; }"#,
        r#".x[a=''] { color: red; }"#,
        r#"#id[data-x="unclosed] { color: #123456; }"#,
    ] {
        let _ = parse(input);
    }
}

#[test]
fn fuzz_css_parser_and_cascade_never_panic() {
    use crate::node::StyledNode;
    use crate::style_map::StyleMap;

    const TOKENS: &[&str] = &[
        "#composer",
        ".focused",
        ".segment",
        ":root",
        ":hover",
        ":focus",
        "[data-mode=\"plan\"]",
        "[attr=\"]",
        "[attr=']",
        "[unclosed",
        " > ",
        ", ",
        " ",
        "{",
        "}",
        ";",
        ":",
        "color",
        "background",
        "border",
        "border-color",
        "border-radius",
        "padding",
        "display",
        "font-weight",
        "font-style",
        "text-decoration",
        "--accent",
        "--bg",
        "var(--accent)",
        "var(--bg)",
        "var(--missing)",
        "#ff8800",
        "#abc",
        "rgb(1, 2, 3)",
        "red",
        "bold",
        "italic",
        "underline",
        "none",
        "rounded",
        "1 2 3 4",
        "!important",
        "/*",
        "*/",
        "\"",
        "'",
        "\n",
        "\r\n",
        "\0",
        "日本語",
        "🎨",
        "é\u{0301}",
        "!!!",
        "[[[]]]",
    ];

    let mut rng = XorShift64(0x5EED_C550_2026_1129);
    let root = StyledNode::container().id("root").class("segment");
    let child = StyledNode::container()
        .id("composer")
        .class("focused")
        .data("data-mode", "plan");
    let chain = [&root, &child];

    for _ in 0..600 {
        let token_count = rng.gen_range(48);
        let mut css = String::with_capacity(token_count * 8);
        for _ in 0..token_count {
            let tok = TOKENS[rng.gen_range(TOKENS.len())];
            css.push_str(tok);
        }
        if let Ok(sheet) = parse(&css) {
            let map = StyleMap::new(sheet);
            let _ = map.resolve_chain(&chain);
        }
    }

    // Cyclic custom property references must terminate cleanly without panic/stack overflow.
    let cyclic = ":root { --a: var(--b); --b: var(--a); } #composer { color: var(--a); }";
    let sheet = parse(cyclic).expect("cyclic vars parse cleanly");
    let map = StyleMap::new(sheet);
    let _ = map.resolve_chain(&chain);

    // Arbitrary UTF-8 byte-valid strings with random printable + control + multibyte chars.
    const ALPHABET: &[char] = &[
        '#', '.', ':', '[', ']', '=', '"', '\'', '{', '}', ';', ',', '>', '/', '*', '-', '_', '(',
        ')', '!', ' ', '\t', '\n', '\0', 'a', '0', 'é', '中', '🦀',
    ];
    for _ in 0..400 {
        let len = rng.gen_range(160);
        let mut css = String::with_capacity(len);
        for _ in 0..len {
            css.push(ALPHABET[rng.gen_range(ALPHABET.len())]);
        }
        if let Ok(sheet) = parse(&css) {
            let map = StyleMap::new(sheet);
            let _ = map.resolve_chain(&chain);
        }
    }
}
