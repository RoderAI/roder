use crate::icons::{Icon, Tip};
use crate::theme::ChromeColors;
use crate::typography;
use gpui::{prelude::*, *};
use roder_tui::palette::PaletteItem;
use std::collections::HashMap;

const ROW: f32 = 34.;
pub(super) const HEADER: f32 = 36.;
pub(super) const GAP: f32 = 6.;
pub(super) const INSET: f32 = 8.;

pub(crate) fn height(count: usize, available: Pixels) -> Pixels {
    let chrome = px(2. + 2. * INSET + HEADER + GAP);
    let rows = ((available - chrome) / px(ROW)).floor().clamp(1., 9.);
    let visible = if count == 0 { 1.5 } else { count as f32 };
    (chrome + px(ROW) * rows.min(visible)).min(available)
}

// The model can be served through a gateway. Prefer its own mark to the gateway's.
pub(super) fn logo(id: &str, title: &str) -> Option<&'static [u8]> {
    macro_rules! mark {
        ($name:literal) => {
            include_bytes!(concat!("../../assets/models/", $name, ".svg")).as_slice()
        };
    }
    let (_, target) = id.split_once(':')?;
    let (provider, model) = target.split_once(':')?;
    let (namespace, name) = model.rsplit_once('/').unwrap_or(("", model));
    for part in [name, title, namespace, provider] {
        let part = part.to_ascii_lowercase();
        for word in part.split(|c: char| !c.is_ascii_alphanumeric()) {
            let data = match word.trim_end_matches(|c: char| c.is_ascii_digit()) {
                "gpt" | "codex" | "openai" => mark!("openai"),
                "claude" | "anthropic" => mark!("claude"),
                "gemini" | "gemma" | "google" | "vertex" => mark!("gemini"),
                "grok" | "supergrok" | "xai" => mark!("grok"),
                "kimi" | "moonshot" | "moonshotai" => mark!("kimi"),
                "deepseek" => mark!("deepseek"),
                "qwen" => mark!("qwen"),
                "glm" | "zai" | "zhipu" => mark!("zai"),
                "mimo" | "xiaomi" => mark!("xiaomimimo"),
                "minimax" | "minimaxai" => mark!("minimax"),
                "llama" | "meta" => mark!("meta"),
                "mistral" | "mistralai" | "codestral" | "devstral" => mark!("mistral"),
                "nemotron" | "nvidia" => mark!("nvidia"),
                "cursor" => mark!("cursor"),
                "opencode" => mark!("opencode"),
                "openrouter" => mark!("openrouter"),
                "bedrock" => mark!("bedrock"),
                "fireworks" => mark!("fireworks"),
                "perplexity" | "sonar" => mark!("perplexity"),
                "cohere" => mark!("cohere"),
                "groq" => mark!("groq"),
                "ollama" => mark!("ollama"),
                _ => continue,
            };
            return Some(data);
        }
    }
    None
}

fn provider_name(item: &PaletteItem) -> &str {
    let detail = item.subtitle.as_deref().unwrap_or_default();
    detail.split_once(" · ").map_or(detail, |(name, _)| name)
}

// Only show a qualifier when the unqualified name would be ambiguous.
pub(super) fn qualifiers(entries: &[(String, PaletteItem)]) -> Vec<Option<String>> {
    let mut names = HashMap::new();
    let mut routes = HashMap::new();
    for (_, item) in entries {
        *names.entry(&item.title).or_insert(0) += 1;
        *routes
            .entry((&item.title, provider_name(item)))
            .or_insert(0) += 1;
    }
    entries
        .iter()
        .map(|(_, item)| {
            let provider = provider_name(item);
            if names[&item.title] == 1 {
                None
            } else if routes[&(&item.title, provider)] == 1 {
                Some(provider.to_owned())
            } else {
                item.subtitle.clone()
            }
        })
        .collect()
}

pub(super) fn row(
    row: Stateful<Div>,
    item: &PaletteItem,
    qualifier: Option<&str>,
    focused: bool,
    current: bool,
    colors: ChromeColors,
) -> Stateful<Div> {
    let ink = if focused {
        colors.selected_ink
    } else {
        colors.ink
    };
    let mark = if item.id.starts_with("route:") {
        Icon::Bolt.draw(ink)
    } else if let Some(data) = logo(&item.id, &item.title) {
        svg().data(data).text_color(ink)
    } else {
        Icon::Model.draw(ink)
    };
    row.h(px(ROW))
        .px(px(9.))
        .gap(px(10.))
        .items_center()
        .text_color(ink)
        .text_size(px(typography::PRIMARY))
        .aria_selected(current)
        .when(focused, |d| {
            d.bg(colors.selected).border_color(ink.opacity(0.22))
        })
        .when(!focused, |d| d.hover(|d| d.bg(ink.opacity(0.07))))
        .when_some(item.subtitle.clone(), |d, detail| {
            let text = format!("{}\n{detail}", item.title);
            d.aria_description(detail)
                .tooltip(move |_, cx| cx.new(|_| Tip(text.clone(), colors)).into())
        })
        .child(mark.size(px(17.)).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(current, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(item.title.clone()),
        )
        .when_some(qualifier, |d, name| {
            d.child(
                div()
                    .truncate()
                    .max_w(relative(0.42))
                    .text_size(px(typography::SMALL))
                    .text_color(if focused {
                        ink.opacity(0.75)
                    } else {
                        colors.muted
                    })
                    .child(name.to_owned()),
            )
        })
        .when(current, |d| d.child(Icon::Check.draw(ink)))
}

#[cfg(test)]
mod tests {
    use super::{PaletteItem, logo, qualifiers};

    #[test]
    fn routed_models_use_their_family_logo() {
        for (routed, direct) in [
            ("openrouter:openai/gpt-6.3-astra", "codex:gpt-6.3-astra"),
            ("supergrok:grok-4.7", "xai:grok-4.6"),
            ("bedrock:us.anthropic.claude-5", "claude-code:sonnet"),
            ("synthetic:hf:Qwen/Qwen3.6-27B", "openrouter:qwen/qwen3.8"),
            (
                "fireworks:accounts/fireworks/models/qwen3-235b-a22b",
                "openrouter:qwen/qwen3.8",
            ),
        ] {
            let expected = logo(&format!("roder:{direct}"), "").unwrap();
            assert_eq!(logo(&format!("roder:{routed}"), ""), Some(expected));
        }
        assert_ne!(logo("roder:codex:gpt", ""), logo("roder:xai:grok", ""));
        assert!(logo("roder:local:mygpt", "Private").is_none());
        assert!(logo("route:auto", "Auto").is_none());
    }

    #[test]
    fn only_ambiguous_names_need_a_qualifier() {
        let entry = |title: &str, detail: &str| {
            (
                "models".into(),
                PaletteItem {
                    id: detail.into(),
                    title: title.into(),
                    subtitle: Some(detail.into()),
                    keywords: vec![],
                    icon: None,
                },
            )
        };
        let rows = [
            entry("Grok 4.7", "Grok Build · grok-4.7"),
            entry("Astra", "Codex · gpt-6.3-astra"),
            entry("Astra", "OpenRouter · openai/gpt-6.3-astra"),
        ];
        assert_eq!(
            qualifiers(&rows),
            [None, Some("Codex".into()), Some("OpenRouter".into())]
        );
        assert_eq!(qualifiers(&rows[1..2]), [None]);
    }
}
