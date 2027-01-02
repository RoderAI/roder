use super::*;

pub(super) const MODEL_1: ModelCatalogEntry = xai_model(
    PROVIDER_XAI,
    "grok-4.7",
    "Grok 4.7",
    "xAI's most capable model for coding, chat, long-running agents, and configurable reasoning.",
    500_000,
    REASONING_HIGH,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_2: ModelCatalogEntry = xai_model(
    PROVIDER_XAI,
    "grok-4.6",
    "Grok 4.6",
    "xAI's flagship model for coding, long-running agents, knowledge work, and configurable reasoning.",
    500_000,
    REASONING_HIGH,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_3: ModelCatalogEntry = xai_model(
    PROVIDER_XAI,
    "grok-4.3",
    "Grok 4.3",
    "xAI flagship model for chat, coding, tool use, and configurable reasoning.",
    1_000_000,
    REASONING_LOW,
    XAI_CONFIGURABLE_REASONING,
    true,
    false,
);

pub(super) const MODEL_4: ModelCatalogEntry = xai_model(
    PROVIDER_XAI,
    "grok-4.20-multi-agent-0309",
    "Grok 4.20 Multi-Agent",
    "xAI long-context model with agentic tool-calling and reasoning.",
    2_000_000,
    REASONING_LOW,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_5: ModelCatalogEntry = xai_model(
    PROVIDER_XAI,
    "grok-4.20-0309-reasoning",
    "Grok 4.20 Reasoning",
    "xAI long-context reasoning model for complex tool-heavy workflows.",
    2_000_000,
    REASONING_LOW,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_6: ModelCatalogEntry = xai_model(
    PROVIDER_XAI,
    "grok-4.20-0309-non-reasoning",
    "Grok 4.20 Non-Reasoning",
    "xAI long-context model for lower-latency non-reasoning workflows.",
    2_000_000,
    REASONING_NONE,
    XAI_NO_REASONING,
    true,
    false,
);

pub(super) const MODEL_7: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.7",
    "Grok 4.7",
    "Your xAI account's access to xAI's most capable coding and long-running agent model.",
    500_000,
    REASONING_HIGH,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_8: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.6",
    "Grok 4.6",
    "Your xAI account's access to xAI's flagship coding and long-running agent model.",
    500_000,
    REASONING_HIGH,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_9: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-composer-2.5-fast",
    "Grok Composer 2.5 Fast",
    "Your xAI account's access to xAI Composer 2.5 Fast for lower-latency agentic coding.",
    200_000,
    REASONING_NONE,
    &[],
    false,
    false,
);

pub(super) const MODEL_10: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.3",
    "Grok 4.3",
    "Grok 4.3 with your xAI account.",
    1_000_000,
    REASONING_LOW,
    XAI_CONFIGURABLE_REASONING,
    true,
    true,
);

pub(super) const MODEL_11: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.20-multi-agent-0309",
    "Grok 4.20 Multi-Agent",
    "Your xAI account's access to xAI's long-context multi-agent model.",
    2_000_000,
    REASONING_LOW,
    XAI_REASONING,
    true,
    true,
);

pub(super) const MODEL_12: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.20-0309-reasoning",
    "Grok 4.20 Reasoning",
    "Your xAI account's access to xAI's long-context reasoning model.",
    2_000_000,
    REASONING_LOW,
    XAI_REASONING,
    true,
    true,
);

pub(super) const MODEL_13: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.20-0309-non-reasoning",
    "Grok 4.20 Non-Reasoning",
    "Your xAI account's access to xAI's long-context non-reasoning model.",
    2_000_000,
    REASONING_NONE,
    XAI_NO_REASONING,
    true,
    true,
);
