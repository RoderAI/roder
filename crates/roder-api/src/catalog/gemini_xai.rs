use super::*;

pub(super) const MODEL_1: ModelCatalogEntry = gemini_model(
    PROVIDER_GEMINI,
    "gemini-3.8-flash",
    "Gemini 3.8 Flash",
    "Google's most intelligent Flash model for long-horizon software engineering, autonomous agents, and complex workflows.",
    REASONING_MEDIUM,
);

pub(super) const MODEL_2: ModelCatalogEntry = gemini_model(
    PROVIDER_GEMINI,
    "gemini-3.5-flash",
    "Gemini 3.5 Flash",
    "Stable Gemini Flash model for agentic coding, tool use, and long-horizon workflows.",
    REASONING_MEDIUM,
);

pub(super) const MODEL_3: ModelCatalogEntry = gemini_model(
    PROVIDER_GEMINI,
    "gemini-3.7-flash",
    "Gemini 3.7 Flash",
    "Google's latest speed-tier Gemini model for high-throughput agentic coding, tool use, and long-context workflows.",
    REASONING_HIGH,
);

pub(super) const MODEL_4: ModelCatalogEntry = gemini_model(
    PROVIDER_GEMINI,
    "gemini-3.1-pro-preview",
    "Gemini 3.1 Pro Preview",
    "Gemini model for complex coding, long context, and tool-heavy agent workflows.",
    REASONING_HIGH,
);

pub(super) const MODEL_5: ModelCatalogEntry = gemini_model(
    PROVIDER_GEMINI,
    "gemini-3.1-pro-preview-customtools",
    "Gemini 3.1 Pro Preview Custom Tools",
    "Gemini preview variant exposed for custom tool validation and tool-heavy coding workflows.",
    REASONING_HIGH,
);

pub(super) const MODEL_6: ModelCatalogEntry = gemini_model(
    PROVIDER_GEMINI,
    "gemini-3-flash-preview",
    "Gemini 3 Flash Preview",
    "Fast Gemini model for everyday coding, tool use, and multimodal prompts.",
    REASONING_MEDIUM,
);

pub(super) const MODEL_7: ModelCatalogEntry = gemini_model(
    PROVIDER_GEMINI,
    "gemini-3.1-flash-lite-preview",
    "Gemini 3.1 Flash-Lite Preview",
    "Lightweight Gemini model for low-latency coding and agent interactions.",
    REASONING_LOW,
);

pub(super) const MODEL_8: ModelCatalogEntry = gemini_model(
    PROVIDER_VERTEX,
    "gemini-3.8-flash",
    "Gemini 3.8 Flash",
    "Google's most intelligent Flash model on Vertex AI for long-horizon software engineering and autonomous agents.",
    REASONING_MEDIUM,
);

pub(super) const MODEL_9: ModelCatalogEntry = gemini_model(
    PROVIDER_VERTEX,
    "gemini-3.5-flash",
    "Gemini 3.5 Flash",
    "Stable Gemini Flash model on Vertex AI for agentic coding, tool use, and long-horizon workflows.",
    REASONING_MEDIUM,
);

pub(super) const MODEL_10: ModelCatalogEntry = gemini_model(
    PROVIDER_VERTEX,
    "gemini-3.7-flash",
    "Gemini 3.7 Flash",
    "Google's latest speed-tier Gemini model on Vertex AI for high-throughput agentic coding, tool use, and long-context workflows.",
    REASONING_HIGH,
);

pub(super) const MODEL_11: ModelCatalogEntry = gemini_model(
    PROVIDER_VERTEX,
    "gemini-3.1-pro-preview",
    "Gemini 3.1 Pro Preview",
    "Gemini model on Vertex AI for complex coding, long context, and tool-heavy agent workflows.",
    REASONING_HIGH,
);

pub(super) const MODEL_12: ModelCatalogEntry = gemini_model(
    PROVIDER_VERTEX,
    "gemini-3-flash-preview",
    "Gemini 3 Flash Preview",
    "Fast Gemini model on Vertex AI for everyday coding, tool use, and multimodal prompts.",
    REASONING_MEDIUM,
);

pub(super) const MODEL_13: ModelCatalogEntry = gemini_model(
    PROVIDER_VERTEX,
    "gemini-3.1-flash-lite-preview",
    "Gemini 3.1 Flash-Lite Preview",
    "Lightweight Gemini model on Vertex AI for low-latency coding and agent interactions.",
    REASONING_LOW,
);

pub(super) const MODEL_14: ModelCatalogEntry = xai_model(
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

pub(super) const MODEL_15: ModelCatalogEntry = xai_model(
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

pub(super) const MODEL_16: ModelCatalogEntry = xai_model(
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

pub(super) const MODEL_17: ModelCatalogEntry = xai_model(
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

pub(super) const MODEL_18: ModelCatalogEntry = xai_model(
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

pub(super) const MODEL_19: ModelCatalogEntry = xai_model(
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

pub(super) const MODEL_20: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.7",
    "Grok 4.7",
    "SuperGrok OAuth access to xAI's most capable coding and long-running agent model.",
    500_000,
    REASONING_HIGH,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_21: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.6",
    "Grok 4.6",
    "SuperGrok OAuth access to xAI's flagship coding and long-running agent model.",
    500_000,
    REASONING_HIGH,
    XAI_REASONING,
    true,
    false,
);

pub(super) const MODEL_22: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-composer-2.5-fast",
    "Grok Composer 2.5 Fast",
    "SuperGrok OAuth access to xAI Composer 2.5 Fast for lower-latency agentic coding.",
    200_000,
    REASONING_NONE,
    &[],
    false,
    false,
);

pub(super) const MODEL_23: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.3",
    "Grok 4.3",
    "SuperGrok OAuth access to xAI Grok 4.3.",
    1_000_000,
    REASONING_LOW,
    XAI_CONFIGURABLE_REASONING,
    true,
    true,
);

pub(super) const MODEL_24: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.20-multi-agent-0309",
    "Grok 4.20 Multi-Agent",
    "SuperGrok OAuth access to xAI's long-context multi-agent model.",
    2_000_000,
    REASONING_LOW,
    XAI_REASONING,
    true,
    true,
);

pub(super) const MODEL_25: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.20-0309-reasoning",
    "Grok 4.20 Reasoning",
    "SuperGrok OAuth access to xAI's long-context reasoning model.",
    2_000_000,
    REASONING_LOW,
    XAI_REASONING,
    true,
    true,
);

pub(super) const MODEL_26: ModelCatalogEntry = xai_model(
    PROVIDER_SUPERGROK,
    "grok-4.20-0309-non-reasoning",
    "Grok 4.20 Non-Reasoning",
    "SuperGrok OAuth access to xAI's long-context non-reasoning model.",
    2_000_000,
    REASONING_NONE,
    XAI_NO_REASONING,
    true,
    true,
);
