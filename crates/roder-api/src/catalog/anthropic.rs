use super::*;

pub(super) const FABLE_52: ModelCatalogEntry = anthropic_model(
    "claude-fable-5-2",
    "Claude Fable 5.2",
    "Anthropic's flagship Fable 5.2 model for frontier reasoning, scientific computing, and long-horizon agentic coding.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const OPUS_56: ModelCatalogEntry = anthropic_model(
    "claude-opus-5-6",
    "Claude Opus 5.6",
    "Anthropic's latest Opus model for long-running coding and knowledge work.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    OPUS_REASONING,
    true,
);

pub(super) const OPUS_55: ModelCatalogEntry = anthropic_model(
    "claude-opus-5-5",
    "Claude Opus 5.5",
    "Claude Opus 5.5 model for long-running coding and knowledge work.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    OPUS_REASONING,
    true,
);

pub(super) const SONNET_5: ModelCatalogEntry = anthropic_model(
    "claude-sonnet-5",
    "Claude Sonnet 5",
    "Fast, capable Claude model for coding and agent workflows.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const CLAUDE_CODE_FABLE_52: ModelCatalogEntry = claude_code_model(
    "claude-fable-5-2",
    "Claude Code Fable 5.2",
    "Claude Fable 5.2 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const CLAUDE_CODE_OPUS_56: ModelCatalogEntry = claude_code_model(
    "claude-opus-5-6",
    "Claude Code Opus 5.6",
    "Claude Opus 5.6 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    OPUS_REASONING,
);

pub(super) const CLAUDE_CODE_OPUS_55: ModelCatalogEntry = claude_code_model(
    "claude-opus-5-5",
    "Claude Code Opus 5.5",
    "Claude Opus 5.5 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    OPUS_REASONING,
);

pub(super) const CLAUDE_CODE_SONNET_5: ModelCatalogEntry = claude_code_model(
    "claude-sonnet-5",
    "Claude Code Sonnet 5",
    "Claude Sonnet 5 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const SONNET_56: ModelCatalogEntry = anthropic_model(
    "claude-sonnet-5-6",
    "Claude Sonnet 5.6",
    "Anthropic's latest Sonnet model for coding and agent workflows.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    OPUS_REASONING,
    true,
);

pub(super) const SONNET_55: ModelCatalogEntry = anthropic_model(
    "claude-sonnet-5-5",
    "Claude Sonnet 5.5",
    "Balanced Claude Sonnet model for coding and agent workflows.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const HAIKU_55: ModelCatalogEntry = anthropic_model(
    "claude-haiku-5-5",
    "Claude Haiku 5.5",
    "Fast Claude model for lower-latency tool workflows.",
    1_000_000,
    900_000,
    REASONING_NONE,
    &[],
    // Mirrors Haiku 4.5: the compaction edit is rejected for Haiku-class models.
    false,
);

pub(super) const CLAUDE_CODE_SONNET_56: ModelCatalogEntry = claude_code_model(
    "claude-sonnet-5-6",
    "Claude Code Sonnet 5.6",
    "Claude Sonnet 5.6 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    OPUS_REASONING,
);

pub(super) const CLAUDE_CODE_SONNET_55: ModelCatalogEntry = claude_code_model(
    "claude-sonnet-5-5",
    "Claude Code Sonnet 5.5",
    "Claude Sonnet 5.5 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const CLAUDE_CODE_HAIKU_55: ModelCatalogEntry = claude_code_model(
    "claude-haiku-5-5",
    "Claude Code Haiku 5.5",
    "Claude Haiku 5.5 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_1: ModelCatalogEntry = anthropic_model(
    "claude-fable-5-1",
    "Claude Fable 5.1",
    "Anthropic's most capable widely released model; successor to Fable 5 for frontier reasoning and long-horizon agentic work.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const MODEL_2: ModelCatalogEntry = anthropic_model(
    "claude-fable-5",
    "Claude Fable 5",
    "Anthropic's most powerful, most intelligent model; a new tier above Opus for frontier reasoning and agentic work.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const MODEL_3: ModelCatalogEntry = anthropic_model(
    "claude-opus-4-8",
    "Claude Opus 4.8",
    "Anthropic's most capable Opus-tier model for complex reasoning, long-horizon agentic coding, and high-autonomy work.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const MODEL_4: ModelCatalogEntry = anthropic_model(
    "claude-opus-4-7",
    "Claude Opus 4.7",
    "Most capable Claude model for complex reasoning and agentic coding.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const MODEL_5: ModelCatalogEntry = anthropic_model(
    "claude-sonnet-4-6",
    "Claude Sonnet 4.6",
    "Balanced Claude model for coding, tool use, and everyday agent workflows.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    SONNET_REASONING,
    true,
);

pub(super) const MODEL_6: ModelCatalogEntry = anthropic_model(
    "claude-haiku-4-5-20251001",
    "Claude Haiku 4.5",
    "Fast Claude model for lower-latency tool workflows.",
    200_000,
    180_000,
    REASONING_NONE,
    &[],
    // Live API rejects the compaction edit for Haiku 4.5 with 400.
    false,
);

pub(super) const MODEL_7: ModelCatalogEntry = claude_code_model(
    "fable",
    "Claude Code Fable",
    "Claude Code harness Fable alias for the most powerful frontier model.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const MODEL_8: ModelCatalogEntry = claude_code_model(
    "sonnet",
    "Claude Code Sonnet",
    "Claude Code harness Sonnet alias for coding and tool workflows.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    SONNET_REASONING,
);

pub(super) const MODEL_9: ModelCatalogEntry = claude_code_model(
    "opus",
    "Claude Code Opus",
    "Claude Code harness Opus alias for complex long-horizon agentic work.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const MODEL_10: ModelCatalogEntry = claude_code_model(
    "haiku",
    "Claude Code Haiku",
    "Claude Code harness Haiku alias for fast lower-latency coding turns.",
    1_000_000,
    900_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_11: ModelCatalogEntry = claude_code_model(
    "claude-sonnet-4-6",
    "Claude Code Sonnet 4.6",
    "Claude Sonnet 4.6 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    SONNET_REASONING,
);

pub(super) const MODEL_12: ModelCatalogEntry = claude_code_model(
    "claude-opus-4-8",
    "Claude Code Opus 4.8",
    "Claude Opus 4.8 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const MODEL_13: ModelCatalogEntry = claude_code_model(
    "claude-fable-5",
    "Claude Code Fable 5",
    "Claude Fable 5 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const MODEL_14: ModelCatalogEntry = claude_code_model(
    "claude-fable-5-1",
    "Claude Code Fable 5.1",
    "Claude Fable 5.1 through the local Claude Code harness.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);
