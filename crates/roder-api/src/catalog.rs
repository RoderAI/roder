use serde::Serialize;

use crate::inference::{ModelInstructionOverlay, ModelSchemaPolicy};

mod anthropic;
mod bedrock;
mod constructors;
mod context_window;
mod deepseek;
mod gemini;
mod hopper;
pub mod image_models;
mod lookup;
#[cfg(test)]
mod model_tests;
mod models;
mod openai_codex;
mod opencode_cursor;
mod openrouter;
#[cfg(test)]
mod provider_tests;
mod providers;
mod synthetic;
#[cfg(test)]
mod tests;
mod xai;
mod xiaomi_mimo;

use constructors::*;
pub use context_window::{
    DEFAULT_CONTEXT_WINDOW, context_window_is_configurable, effective_model_context_window,
};
pub use deepseek::{DEEPSEEK_DEFAULT_BASE_URL, DEEPSEEK_DEFAULT_MODEL, DEEPSEEK_ENV_ALIASES};
pub use hopper::{HOPPER_DEFAULT_BASE_URL, HOPPER_DEFAULT_MODEL, HOPPER_ENV_ALIASES};
pub use image_models::{
    IMAGE_PROVIDER_GOOGLE, IMAGE_PROVIDER_OPENAI, ImageModelCatalogEntry,
    ImageProviderCatalogEntry, built_in_image_providers, image_model_descriptors,
    image_models_for_provider, lookup_image_model, lookup_image_provider,
};
pub use lookup::*;
pub use models::BUILT_IN_MODELS;
pub use providers::BUILT_IN_PROVIDERS;
pub use synthetic::{SYNTHETIC_DEFAULT_BASE_URL, SYNTHETIC_DEFAULT_MODEL, SYNTHETIC_ENV_ALIASES};
pub use xiaomi_mimo::{XIAOMI_MIMO_ENV_ALIASES, XIAOMI_MIMO_TOKEN_PLAN_ENV_ALIASES};

pub const PROVIDER_AUTO: &str = "auto";
pub const MODEL_AUTO: &str = "auto";
pub const PROVIDER_MOCK: &str = "mock";
pub const PROVIDER_OPENAI: &str = "openai";
pub const PROVIDER_CODEX: &str = "codex";
pub const PROVIDER_ANTHROPIC: &str = "anthropic";
pub const PROVIDER_CLAUDE_CODE: &str = "claude-code";
pub const PROVIDER_GEMINI: &str = "gemini";
pub const PROVIDER_VERTEX: &str = "vertex";
pub const PROVIDER_BEDROCK: &str = "bedrock";
pub const PROVIDER_GOOGLE: &str = "google";
pub const PROVIDER_ZEROENTROPY: &str = "zeroentropy";
pub const PROVIDER_XAI: &str = "xai";
pub const PROVIDER_SUPERGROK: &str = "supergrok";
pub const PROVIDER_OPENCODE: &str = "opencode";
pub const PROVIDER_OPENCODE_GO: &str = "opencode-go";
pub const PROVIDER_OPENROUTER: &str = "openrouter";
pub const PROVIDER_FIREWORKS: &str = "fireworks";
pub const PROVIDER_RODER_CLOUD: &str = "roder-cloud";
pub const PROVIDER_CURSOR: &str = "cursor";
pub const PROVIDER_XIAOMI_MIMO: &str = "xiaomi-mimo";
pub const PROVIDER_XIAOMI_MIMO_TOKEN_PLAN: &str = "xiaomi-mimo-token-plan";
pub const PROVIDER_KIMI_CODE: &str = "kimi-code";
pub const PROVIDER_SYNTHETIC: &str = "synthetic";
pub const PROVIDER_DEEPSEEK: &str = "deepseek";
pub const PROVIDER_HOPPER: &str = "hopper";

pub const PROVIDER_KIND_MOCK: &str = "mock";
pub const PROVIDER_KIND_OPENAI: &str = "openai";
pub const PROVIDER_KIND_CHAT_COMPLETIONS: &str = "chat_completions";
pub const PROVIDER_KIND_ANTHROPIC: &str = "anthropic";
pub const PROVIDER_KIND_CLAUDE_CODE: &str = "claude_code";
pub const PROVIDER_KIND_GEMINI: &str = "gemini";
pub const PROVIDER_KIND_VERTEX: &str = "vertex";
pub const PROVIDER_KIND_BEDROCK: &str = "bedrock";
pub const PROVIDER_KIND_XAI: &str = "xai";
pub const PROVIDER_KIND_OPENCODE: &str = "opencode";
pub const PROVIDER_KIND_OPENROUTER: &str = "openrouter";
pub const PROVIDER_KIND_FIREWORKS: &str = "fireworks";
pub const PROVIDER_KIND_RODER_CLOUD: &str = "roder_cloud";
pub const PROVIDER_KIND_CURSOR: &str = "cursor";
pub const PROVIDER_KIND_XIAOMI_MIMO: &str = PROVIDER_KIND_CHAT_COMPLETIONS;
pub const PROVIDER_KIND_SYNTHETIC: &str = PROVIDER_KIND_CHAT_COMPLETIONS;
pub const PROVIDER_KIND_DEEPSEEK: &str = PROVIDER_KIND_CHAT_COMPLETIONS;
pub const PROVIDER_KIND_HOPPER: &str = PROVIDER_KIND_CHAT_COMPLETIONS;

pub const REASONING_NONE: &str = "none";
pub const REASONING_MINIMAL: &str = "minimal";
pub const REASONING_LOW: &str = "low";
pub const REASONING_MEDIUM: &str = "medium";
pub const REASONING_HIGH: &str = "high";
pub const REASONING_XHIGH: &str = "xhigh";
pub const REASONING_MAX: &str = "max";
pub const REASONING_ULTRA: &str = "ultra";
pub const REASONING_PERSISTENT: &str = "persistent";

pub const DEFAULT_MODEL_ID: &str = "gpt-6.1-sol";
pub const EDIT_TOOL_PATCH: &str = "patch";
pub const EDIT_TOOL_EDIT: &str = "edit";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProviderCatalogEntry {
    pub id: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
    pub default_model: &'static str,
    pub base_url: Option<&'static str>,
    pub env_key: Option<&'static str>,
    pub env_aliases: &'static [&'static str],
    pub requires_auth: bool,
    pub supports_websockets: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReasoningOption {
    pub effort: &'static str,
    pub description: &'static str,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ModelCatalogEntry {
    pub id: &'static str,
    pub display_name: &'static str,
    pub description: &'static str,
    pub provider: &'static str,
    pub default_reasoning: &'static str,
    pub supported_reasoning: &'static [ReasoningOption],
    pub context_window: u32,
    pub max_context_window: u32,
    pub auto_compact_token_limit: u32,
    pub supports_compaction: bool,
    pub supports_images: bool,
    pub supports_tools: bool,
    pub supports_structured: bool,
    pub edit_tool: Option<&'static str>,
    pub schema_policy: ModelSchemaPolicy,
    pub instruction_overlay: ModelInstructionOverlay,
    pub parallel_tool_calls: bool,
    pub hidden: bool,
}

pub const STANDARD_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Fast responses with lighter reasoning",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Balances speed and reasoning depth for everyday tasks",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "Greater reasoning depth for complex problems",
    },
    ReasoningOption {
        effort: REASONING_XHIGH,
        description: "Extra high reasoning depth for complex problems",
    },
];

// Claude Fable 5 and Opus 4.7/4.8 support the full effort range, including
// `xhigh` for long-horizon agentic work and `max` for genuinely frontier
// problems.
pub const OPUS_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Most efficient; best for short, scoped tasks",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Balanced reasoning depth for cost-sensitive workflows",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "High capability for complex reasoning and agentic tasks",
    },
    ReasoningOption {
        effort: REASONING_XHIGH,
        description: "Extended capability for long-horizon coding and agentic work",
    },
    ReasoningOption {
        effort: REASONING_MAX,
        description: "Absolute maximum capability with no constraints on token spending",
    },
];

// Claude Sonnet 4.6 supports `max` but not `xhigh`.
pub const SONNET_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Most efficient; lowest latency and cost",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Balances speed, cost, and performance for most tasks",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "Greater reasoning depth for complex problems",
    },
    ReasoningOption {
        effort: REASONING_MAX,
        description: "Absolute maximum capability with no constraints on token spending",
    },
];

pub const GPT_52_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Balances speed with some reasoning; useful for straightforward queries and short explanations",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Provides a solid balance of reasoning depth and latency for general-purpose tasks",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "Maximizes reasoning depth for complex or ambiguous problems",
    },
    ReasoningOption {
        effort: REASONING_XHIGH,
        description: "Extra high reasoning for complex problems",
    },
];

pub const HAIKU_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Fast responses with lighter reasoning",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Balances speed and reasoning depth for everyday tasks",
    },
];

pub const GEMINI_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_MINIMAL,
        description: "Minimal Gemini thinking",
    },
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
];

pub const MOCK_REASONING: &[ReasoningOption] = &[ReasoningOption {
    effort: REASONING_NONE,
    description: "No model-side reasoning",
}];

pub const GEMINI_ENV_ALIASES: &[&str] = &[
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_GENAI_API_KEY",
    "GOOGLE_AI_API_KEY",
];

pub const VERTEX_ENV_ALIASES: &[&str] = &["VERTEX_CREDENTIALS_JSON"];

pub const BEDROCK_ENV_ALIASES: &[&str] = &[
    "AWS_ACCESS_KEY_ID",
    "AWS_PROFILE",
    "AWS_REGION",
    "AWS_DEFAULT_REGION",
];

pub const XAI_ENV_ALIASES: &[&str] = &["RODER_XAI_API_KEY"];

pub const XAI_CONFIGURABLE_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_NONE,
        description: "No xAI reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Low xAI reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Medium xAI reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "High xAI reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_XHIGH,
        description: "Extra-high xAI reasoning effort",
    },
];

pub const XAI_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Low xAI reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Medium xAI reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "High xAI reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_XHIGH,
        description: "Extra-high xAI reasoning effort",
    },
];

pub const XAI_NO_REASONING: &[ReasoningOption] = &[ReasoningOption {
    effort: REASONING_NONE,
    description: "No xAI reasoning effort",
}];

pub const OPENROUTER_REASONING: &[ReasoningOption] = &[
    ReasoningOption {
        effort: REASONING_NONE,
        description: "Disable OpenRouter reasoning controls",
    },
    ReasoningOption {
        effort: REASONING_LOW,
        description: "Low OpenRouter reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_MEDIUM,
        description: "Medium OpenRouter reasoning effort",
    },
    ReasoningOption {
        effort: REASONING_HIGH,
        description: "High OpenRouter reasoning effort",
    },
];

/**
 * The roder.cloud Responses-subset edge is synchronous text-only today: it
 * does not stream SSE and drops function-call payloads from upstream output,
 * so hosted models advertise no tool/image/structured support until the edge
 * grows those surfaces.
 */
pub const RODER_CLOUD_REASONING: &[ReasoningOption] = &[ReasoningOption {
    effort: REASONING_NONE,
    description: "roder.cloud forwards no reasoning controls",
}];
