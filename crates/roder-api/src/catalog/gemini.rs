//! Gemini chat models, offered on the Gemini API and on Vertex AI.
//!
//! Thinking levels differ by model, and Google rejects the ones a model does
//! not support: <https://ai.google.dev/gemini-api/docs/thinking>.

use super::*;

const MINIMAL: ReasoningOption = ReasoningOption {
    effort: REASONING_MINIMAL,
    description: "Close to no thinking, for the fastest replies",
};
const LOW: ReasoningOption = ReasoningOption {
    effort: REASONING_LOW,
    description: "Light thinking for simple or cost-sensitive work",
};
const MEDIUM: ReasoningOption = ReasoningOption {
    effort: REASONING_MEDIUM,
    description: "Balanced thinking for everyday coding",
};
const HIGH: ReasoningOption = ReasoningOption {
    effort: REASONING_HIGH,
    description: "Deep thinking for complex coding and agent work",
};
const XHIGH: ReasoningOption = ReasoningOption {
    effort: REASONING_XHIGH,
    description: "The deepest thinking, for hard multi-step problems",
};

const LOW_TO_HIGH: &[ReasoningOption] = &[LOW, MEDIUM, HIGH];
const LOW_TO_XHIGH: &[ReasoningOption] = &[LOW, MEDIUM, HIGH, XHIGH];
const MINIMAL_TO_HIGH: &[ReasoningOption] = &[MINIMAL, LOW, MEDIUM, HIGH];
const MINIMAL_TO_XHIGH: &[ReasoningOption] = &[MINIMAL, LOW, MEDIUM, HIGH, XHIGH];

pub(super) const fn helium(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-helium",
        "Gemini Helium",
        "Google's fast, efficient model for coding, computer use, parallel subagents, and everyday agent work.",
        REASONING_HIGH,
        MINIMAL_TO_XHIGH,
    )
}

pub(super) const fn neon(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-4-neon",
        "Gemini Neon",
        "Frontier-level Gemini model that finishes complex software engineering and knowledge work quickly.",
        REASONING_HIGH,
        LOW_TO_XHIGH,
    )
}

pub(super) const fn carbon(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-4-carbon",
        "Gemini Carbon",
        "Google's strongest reasoning model, for hard debugging, architecture, science, and security work.",
        REASONING_MEDIUM,
        LOW_TO_HIGH,
    )
}

pub(super) const fn hydrogen(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-4-hydrogen",
        "Gemini Hydrogen",
        "Gemini Helium's predecessor for everyday coding and parallel subagents.",
        REASONING_HIGH,
        LOW_TO_XHIGH,
    )
}

pub(super) const fn flash_3_8(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-3.8-flash",
        "Gemini 3.8 Flash",
        "Previous-generation Flash model for software engineering, autonomous agents, and complex workflows.",
        REASONING_MEDIUM,
        LOW_TO_HIGH,
    )
}

pub(super) const fn flash_3_6(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-3.6-flash",
        "Gemini 3.6 Flash",
        "Previous-generation Flash model that balances speed and multimodal ability.",
        REASONING_MEDIUM,
        MINIMAL_TO_HIGH,
    )
}

pub(super) const fn flash_lite_3_5(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-3.5-flash-lite",
        "Gemini 3.5 Flash-Lite",
        "Low-cost Gemini model for fast, high-volume work.",
        REASONING_MINIMAL,
        MINIMAL_TO_HIGH,
    )
}

pub(super) const fn pro_3_1_preview(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-3.1-pro-preview",
        "Gemini 3.1 Pro Preview",
        "Gemini model for complex coding, long context, and tool-heavy agent workflows.",
        REASONING_HIGH,
        LOW_TO_HIGH,
    )
}

pub(super) const fn pro_3_1_preview_custom_tools(provider: &'static str) -> ModelCatalogEntry {
    gemini_model(
        provider,
        "gemini-3.1-pro-preview-customtools",
        "Gemini 3.1 Pro Preview Custom Tools",
        "Gemini 3.1 Pro variant that is better at choosing custom tools over shell commands.",
        REASONING_HIGH,
        LOW_TO_HIGH,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_38_flash_is_offered_on_both_google_providers() {
        for provider in [PROVIDER_GEMINI, PROVIDER_VERTEX] {
            let model = lookup_provider_model(provider, "gemini-3.8-flash").unwrap();
            assert_eq!(model.provider, provider);
            assert_eq!(model.display_name, "Gemini 3.8 Flash");
            assert_eq!(model.context_window, 1_048_576);
            assert_eq!(model.auto_compact_token_limit, 943_718);
            assert_eq!(model.default_reasoning, REASONING_MEDIUM);
            assert!(model.supports_tools);
            assert!(model.supports_structured);
            assert!(model.supports_images);
            assert!(!model.hidden);
            assert_eq!(
                model.schema_policy,
                ModelSchemaPolicy::StandardRequiredFirst
            );
            assert_eq!(
                model.instruction_overlay,
                ModelInstructionOverlay::IntuitiveContext
            );
            assert!(!model.parallel_tool_calls);
        }
    }

    /// <https://ai.google.dev/gemini-api/docs/thinking#thinking-levels>
    #[test]
    fn gemini_models_offer_only_the_thinking_levels_google_accepts() {
        for (id, levels, default) in [
            ("gemini-helium", "minimal low medium high xhigh", "high"),
            ("gemini-4-neon", "low medium high xhigh", "high"),
            ("gemini-4-carbon", "low medium high", "medium"),
            ("gemini-4-hydrogen", "low medium high xhigh", "high"),
            ("gemini-3.8-flash", "low medium high", "medium"),
            ("gemini-3.6-flash", "minimal low medium high", "medium"),
            (
                "gemini-3.5-flash-lite",
                "minimal low medium high",
                "minimal",
            ),
            ("gemini-3.1-pro-preview", "low medium high", "high"),
        ] {
            for provider in [PROVIDER_GEMINI, PROVIDER_VERTEX] {
                let model = lookup_provider_model(provider, id).unwrap();
                let offered: Vec<_> = model
                    .supported_reasoning
                    .iter()
                    .map(|option| option.effort)
                    .collect();
                assert_eq!(offered.join(" "), levels, "{id}");
                assert_eq!(model.default_reasoning, default, "{id}");
            }
        }
    }
}
