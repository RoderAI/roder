use super::*;

pub(super) const MODEL_1: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE,
    "gpt-6.1-sol",
    "GPT 6.1 Sol",
    "OpenCode Zen GPT 6.1 Sol gateway model.",
    1_050_000,
    REASONING_MEDIUM,
    STANDARD_REASONING,
);

pub(super) const MODEL_2: ModelCatalogEntry = retired(opencode_model(
    PROVIDER_OPENCODE,
    "gpt-6-sol",
    "GPT 6 Sol",
    "OpenCode Zen GPT 6 Sol gateway model.",
    1_050_000,
    REASONING_MEDIUM,
    STANDARD_REASONING,
));

pub(super) const MODEL_3: ModelCatalogEntry = retired(opencode_model(
    PROVIDER_OPENCODE,
    "gpt-5.5",
    "GPT 5.5",
    "OpenCode Zen GPT 5.5 gateway model.",
    1_050_000,
    REASONING_MEDIUM,
    STANDARD_REASONING,
));

pub(super) const MODEL_4: ModelCatalogEntry = retired(opencode_model(
    PROVIDER_OPENCODE,
    "gpt-5.3-codex-spark",
    "GPT 5.3 Codex Spark",
    "OpenCode Zen low-latency Codex model.",
    128_000,
    REASONING_HIGH,
    STANDARD_REASONING,
));

pub(super) const MODEL_5: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE,
    "big-pickle",
    "Big Pickle",
    "OpenCode Zen free coding model.",
    256_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_6: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE,
    "mimo-v2.5-free",
    "MiMo V2.5 Free",
    "OpenCode Zen free Xiaomi MiMo coding model.",
    256_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_7: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE,
    "nemotron-3-ultra-free",
    "Nemotron 3 Ultra Free",
    "OpenCode Zen free Nemotron coding model.",
    128_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_8: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE,
    "north-mini-code-free",
    "North Mini Code Free",
    "OpenCode Zen free North Mini coding model.",
    128_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_9: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE,
    "deepseek-v4-flash",
    "DeepSeek V4 Flash",
    "OpenCode Zen DeepSeek coding model.",
    128_000,
    REASONING_HIGH,
    deepseek::DEEPSEEK_REASONING,
);

pub(super) const MODEL_10: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE,
    "deepseek-v4-pro",
    "DeepSeek V4 Pro",
    "OpenCode Zen DeepSeek Pro coding model.",
    128_000,
    REASONING_HIGH,
    deepseek::DEEPSEEK_REASONING,
);

pub(super) const MODEL_11: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE_GO,
    "kimi-k2.6",
    "Kimi K2.6",
    "OpenCode Go Kimi coding model.",
    256_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_12: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE_GO,
    "qwen3.6-plus",
    "Qwen3.6 Plus",
    "OpenCode Go Qwen coding model.",
    256_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_13: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE_GO,
    "glm-5.1",
    "GLM-5.1",
    "OpenCode Go GLM coding model.",
    256_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_14: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE_GO,
    "deepseek-v4-flash",
    "DeepSeek V4 Flash",
    "OpenCode Go DeepSeek coding model.",
    128_000,
    REASONING_HIGH,
    deepseek::DEEPSEEK_REASONING,
);

pub(super) const MODEL_15: ModelCatalogEntry = opencode_model(
    PROVIDER_OPENCODE_GO,
    "deepseek-v4-pro",
    "DeepSeek V4 Pro",
    "OpenCode Go DeepSeek Pro coding model.",
    128_000,
    REASONING_HIGH,
    deepseek::DEEPSEEK_REASONING,
);

pub(super) const MODEL_16: ModelCatalogEntry = with_openai_harness_policy(opencode_model(
    PROVIDER_KIMI_CODE,
    "kimi-for-coding",
    "K2.7 Code",
    "Kimi Code subscription coding model (OAuth via api.kimi.com/coding/v1).",
    262_144,
    REASONING_NONE,
    &[],
));

pub(super) const MODEL_17: ModelCatalogEntry = roder_cloud_model(
    "roder.cloud/free",
    "Roder Free",
    "Free hosted model on roder.cloud.",
    32_768,
);

pub(super) const MODEL_18: ModelCatalogEntry = retired(roder_cloud_model(
    "roder.cloud/openai/gpt-5.5",
    "GPT-5.5 (Roder Cloud)",
    "roder.cloud hosted route for OpenAI GPT-5.5.",
    400_000,
));

pub(super) const MODEL_19: ModelCatalogEntry = roder_cloud_model(
    "roder.cloud/anthropic/claude-opus-4-7",
    "Claude Opus 4.7 (Roder Cloud)",
    "roder.cloud hosted route for Anthropic Claude Opus 4.7.",
    200_000,
);

pub(super) const MODEL_20: ModelCatalogEntry = roder_cloud_model(
    "roder.cloud/google/gemini-3.1-pro-preview",
    "Gemini 3.1 Pro (Roder Cloud)",
    "roder.cloud hosted route for Google Gemini 3.1 Pro Preview.",
    200_000,
);

pub(super) const MODEL_23: ModelCatalogEntry = cursor_model(
    "composer-2.5-fast",
    "Composer 2.5 Fast",
    "Cursor Composer 2.5 fast variant for lower-latency agent turns.",
    200_000,
    180_000,
    REASONING_NONE,
    &[],
);

pub(super) const MODEL_24: ModelCatalogEntry = cursor_model(
    "claude-fable-5",
    "Claude Fable 5",
    "Anthropic Claude Fable 5, Anthropic's most powerful frontier model, routed through Cursor's AgentService.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const MODEL_25: ModelCatalogEntry = cursor_model(
    "claude-opus-4-8",
    "Claude Opus 4.8",
    "Anthropic Claude Opus 4.8 routed through Cursor's AgentService.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    OPUS_REASONING,
);

pub(super) const MODEL_26: ModelCatalogEntry = cursor_model(
    "claude-sonnet-4-6",
    "Claude Sonnet 4.6",
    "Anthropic Claude Sonnet 4.6 routed through Cursor's AgentService.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    SONNET_REASONING,
);

pub(super) const MODEL_27: ModelCatalogEntry = retired(cursor_model(
    "gpt-5.5",
    "GPT-5.5",
    "OpenAI GPT-5.5 routed through Cursor's AgentService.",
    1_050_000,
    945_000,
    REASONING_MEDIUM,
    STANDARD_REASONING,
));

pub(super) const MODEL_28: ModelCatalogEntry = retired(cursor_model(
    "gpt-5.5-fast",
    "GPT-5.5 Fast",
    "OpenAI GPT-5.5 fast variant routed through Cursor's AgentService.",
    1_050_000,
    945_000,
    REASONING_MEDIUM,
    STANDARD_REASONING,
));

pub(super) const MODEL_29: ModelCatalogEntry = cursor_model(
    "gemini-3.1-pro",
    "Gemini 3.1 Pro",
    "Google Gemini 3.1 Pro routed through Cursor's AgentService.",
    1_000_000,
    900_000,
    REASONING_MEDIUM,
    GEMINI_REASONING,
);

pub(super) const MODEL_30: ModelCatalogEntry = cursor_model(
    "gemini-4-argon",
    "Gemini 4 Argon",
    "Google Gemini 4 Argon routed through Cursor's AgentService for complex multi-step coding.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    &[
        ReasoningOption {
            effort: REASONING_LOW,
            description: "Low Gemini thinking",
        },
        ReasoningOption {
            effort: REASONING_MEDIUM,
            description: "Medium Gemini thinking",
        },
        ReasoningOption {
            effort: REASONING_HIGH,
            description: "High Gemini thinking",
        },
    ],
);

pub(super) const MODEL_31: ModelCatalogEntry = cursor_model(
    "grok-4.6",
    "Grok 4.6",
    "xAI Grok 4.6 routed through Cursor's AgentService for long-running coding and knowledge-work agents.",
    256_000,
    230_400,
    REASONING_HIGH,
    STANDARD_REASONING,
);

pub(super) const MODEL_32: ModelCatalogEntry = cursor_model(
    "gemini-3.7-flash",
    "Gemini 3.7 Flash",
    "Google Gemini 3.7 Flash routed through Cursor's AgentService for high-throughput agentic coding.",
    1_000_000,
    900_000,
    REASONING_HIGH,
    GEMINI_REASONING,
);
