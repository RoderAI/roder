use super::{
    PROVIDER_ANTHROPIC, PROVIDER_CLAUDE_CODE, PROVIDER_CODEX, PROVIDER_OPENAI,
    lookup_provider_model,
};

/// Default working window for Claude models that accept more. GPT models with a
/// larger maximum use the same value in their own catalog entries.
pub const DEFAULT_CONTEXT_WINDOW: u32 = 500_000;

/// Whether the `model_context_window` setting applies: GPT models on OpenAI and
/// Codex, and every model on Anthropic and Claude Code.
pub fn context_window_is_configurable(provider: &str, model: &str) -> bool {
    match provider {
        PROVIDER_OPENAI | PROVIDER_CODEX => model.starts_with("gpt-"),
        PROVIDER_ANTHROPIC | PROVIDER_CLAUDE_CODE => true,
        _ => false,
    }
}

/// Resolve the working context budget, clamping overrides to the model's
/// supported maximum without changing other providers' catalog limits.
pub fn effective_model_context_window(
    provider: &str,
    model: &str,
    configured: Option<u32>,
) -> Option<u32> {
    let entry = lookup_provider_model(provider, model)?;
    let window = configured
        .filter(|window| *window > 0 && context_window_is_configurable(provider, model))
        .map_or(entry.context_window, |window| {
            window.min(entry.max_context_window)
        });
    (window > 0).then_some(window)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::{PROVIDER_CURSOR, PROVIDER_OPENROUTER, models_for_provider};

    #[test]
    fn native_gpt_defaults_and_overrides_respect_supported_maxima() {
        for provider in [PROVIDER_OPENAI, PROVIDER_CODEX] {
            for model in [
                "gpt-6.2-sol",
                "gpt-6.3-astra",
                "gpt-6.1-sol",
                "gpt-6.1-terra",
                "gpt-6-luna",
            ] {
                assert_eq!(
                    effective_model_context_window(provider, model, None),
                    Some(500_000)
                );
                assert_eq!(
                    effective_model_context_window(provider, model, Some(300_000)),
                    Some(300_000)
                );
                assert_eq!(
                    effective_model_context_window(provider, model, Some(1_000_000)),
                    Some(872_000)
                );
            }
            assert_eq!(
                effective_model_context_window(provider, "gpt-5.5", Some(500_000)),
                Some(272_000)
            );
            assert_eq!(
                effective_model_context_window(provider, "gpt-6.2-sol", Some(0)),
                Some(500_000)
            );
        }
    }

    #[test]
    fn claude_models_default_to_500k_and_can_use_their_full_window() {
        for provider in [PROVIDER_ANTHROPIC, PROVIDER_CLAUDE_CODE] {
            for model in models_for_provider(provider, true) {
                let entry = lookup_provider_model(provider, &model.id).unwrap();
                let default = entry.max_context_window.min(500_000);
                assert_eq!(entry.context_window, default, "{provider}/{}", model.id);
                assert_eq!(entry.auto_compact_token_limit, default / 10 * 9);
                for (configured, expected) in [
                    (None, default),
                    (Some(300_000), entry.max_context_window.min(300_000)),
                    (Some(u32::MAX), entry.max_context_window),
                ] {
                    assert_eq!(
                        effective_model_context_window(provider, &model.id, configured),
                        Some(expected),
                        "{provider}/{}",
                        model.id
                    );
                }
            }
        }
        let opus = lookup_provider_model(PROVIDER_CLAUDE_CODE, "claude-opus-5-6").unwrap();
        assert_eq!(opus.max_context_window, 1_000_000);
    }

    #[test]
    fn overrides_do_not_change_other_providers_or_unknown_models() {
        for (provider, model) in [
            (PROVIDER_OPENROUTER, "anthropic/claude-opus-5.6"),
            (PROVIDER_CURSOR, "gpt-5.5"),
        ] {
            assert_eq!(
                effective_model_context_window(provider, model, Some(250_000)),
                effective_model_context_window(provider, model, None)
            );
        }
        assert_eq!(
            effective_model_context_window(PROVIDER_OPENAI, "gpt-unknown", Some(500_000)),
            None
        );
    }
}
