use super::{
    ModelCatalogEntry, PROVIDER_DEEPSEEK, PROVIDER_KIND_DEEPSEEK, ProviderCatalogEntry,
    REASONING_HIGH, REASONING_LOW, REASONING_MAX, REASONING_NONE, REASONING_XHIGH, ReasoningOption,
};
use crate::inference::{ModelInstructionOverlay, ModelSchemaPolicy};

/// Default OpenAI-compatible Chat Completions base URL for DeepSeek Platform.
pub const DEEPSEEK_DEFAULT_BASE_URL: &str = "https://api.deepseek.com/v1";

/// Default DeepSeek model id. DeepSeek points it at its newest Flash model.
pub const DEEPSEEK_DEFAULT_MODEL: &str = "deepseek-flash";

/// DeepSeek-specific API-key env aliases. `DEEPSEEK_API_KEY` is the primary key.
pub const DEEPSEEK_ENV_ALIASES: &[&str] = &["RODER_DEEPSEEK_API_KEY"];

pub(crate) const DEEPSEEK_PROVIDER: ProviderCatalogEntry = ProviderCatalogEntry {
    id: PROVIDER_DEEPSEEK,
    name: "DeepSeek Platform",
    kind: PROVIDER_KIND_DEEPSEEK,
    default_model: DEEPSEEK_DEFAULT_MODEL,
    base_url: Some(DEEPSEEK_DEFAULT_BASE_URL),
    env_key: Some("DEEPSEEK_API_KEY"),
    env_aliases: DEEPSEEK_ENV_ALIASES,
    requires_auth: true,
    supports_websockets: false,
};

/// DeepSeek thinking-mode efforts from the Platform API docs.
///
/// Wire values are `low` / `high` / `max` (plus `xhigh`, which DeepSeek runs
/// as `high`). `none` disables thinking via `thinking: { type: "disabled" }`.
/// Default effort is `high` when thinking is enabled.
pub const DEEPSEEK_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_NONE,
        description: "Disable DeepSeek thinking mode",
    },
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Low DeepSeek thinking effort",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "High DeepSeek thinking effort (API default)",
    },
    ReasoningOption {
        effort: REASONING_XHIGH,
        description: "Extra-high DeepSeek thinking effort (DeepSeek runs it as high)",
    },
    ReasoningOption {
        effort: REASONING_MAX,
        description: "Maximum DeepSeek thinking effort",
    },
];

/// Both models take 1M tokens and write up to 384K.
const DEEPSEEK_CONTEXT_WINDOW: u32 = 1_048_576;

pub(crate) const DEEPSEEK_FLASH: ModelCatalogEntry = model(
    "deepseek-flash",
    "DeepSeek V4.1 Flash",
    "Latest DeepSeek Flash: 1M-token context, tool use, vision and thinking.",
    true,
);

pub(crate) const DEEPSEEK_V4_PRO: ModelCatalogEntry = model(
    "deepseek-v4-pro",
    "DeepSeek V4 Pro",
    "DeepSeek V4 Pro: 1M-token context, tool use and thinking. Text only.",
    false,
);

const fn model(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    supports_images: bool,
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider: PROVIDER_DEEPSEEK,
        default_reasoning: REASONING_HIGH,
        supported_reasoning: DEEPSEEK_REASONING,
        context_window: DEEPSEEK_CONTEXT_WINDOW,
        max_context_window: DEEPSEEK_CONTEXT_WINDOW,
        auto_compact_token_limit: DEEPSEEK_CONTEXT_WINDOW.saturating_mul(9) / 10,
        supports_compaction: false,
        supports_images,
        supports_tools: true,
        supports_structured: true,
        edit_tool: Some("edit"),
        schema_policy: ModelSchemaPolicy::RequiredFirstFlat,
        instruction_overlay: ModelInstructionOverlay::LiteralToolOutputs,
        parallel_tool_calls: true,
        hidden: false,
    }
}
