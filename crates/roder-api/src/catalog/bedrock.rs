use super::*;
use crate::inference::{ModelInstructionOverlay, ModelSchemaPolicy};

#[allow(clippy::too_many_arguments)]
const fn bedrock_model(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    context_window: u32,
    auto_compact_token_limit: u32,
    default_reasoning: &'static str,
    supported_reasoning: &'static [ReasoningOption],
    supports_images: bool,
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider: PROVIDER_BEDROCK,
        default_reasoning,
        supported_reasoning,
        context_window,
        max_context_window: context_window,
        auto_compact_token_limit,
        supports_compaction: false,
        supports_images,
        supports_tools: true,
        supports_structured: false,
        edit_tool: Some(EDIT_TOOL_EDIT),
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::IntuitiveContext,
        parallel_tool_calls: true,
        hidden: false,
    }
}

pub(super) const CLAUDE_SONNET_45: ModelCatalogEntry = bedrock_model(
    "global.anthropic.claude-sonnet-4-5-20250929-v1:0",
    "Claude Sonnet 4.5 (Bedrock)",
    "Claude Sonnet 4.5 served through Amazon Bedrock ConverseStream.",
    200_000,
    180_000,
    REASONING_MEDIUM,
    SONNET_REASONING,
    true,
);

pub(super) const CLAUDE_HAIKU_45: ModelCatalogEntry = bedrock_model(
    "global.anthropic.claude-haiku-4-5-20251001-v1:0",
    "Claude Haiku 4.5 (Bedrock)",
    "Fast Claude Haiku 4.5 served through Amazon Bedrock ConverseStream.",
    200_000,
    180_000,
    REASONING_NONE,
    &[],
    true,
);

pub(super) const CLAUDE_OPUS_46: ModelCatalogEntry = bedrock_model(
    "global.anthropic.claude-opus-4-6-v1",
    "Claude Opus 4.6 (Bedrock)",
    "Claude Opus 4.6 served through Amazon Bedrock ConverseStream.",
    200_000,
    180_000,
    REASONING_HIGH,
    OPUS_REASONING,
    true,
);

pub(super) const CLAUDE_SONNET_46: ModelCatalogEntry = bedrock_model(
    "global.anthropic.claude-sonnet-4-6",
    "Claude Sonnet 4.6 (Bedrock)",
    "Claude Sonnet 4.6 served through Amazon Bedrock ConverseStream.",
    200_000,
    180_000,
    REASONING_MEDIUM,
    SONNET_REASONING,
    true,
);

pub(super) const NOVA_PRO: ModelCatalogEntry = bedrock_model(
    "us.amazon.nova-pro-v1:0",
    "Amazon Nova Pro",
    "Multimodal Amazon Nova Pro model served through Amazon Bedrock ConverseStream.",
    300_000,
    270_000,
    REASONING_NONE,
    &[],
    true,
);

pub(super) const NOVA_LITE: ModelCatalogEntry = bedrock_model(
    "global.amazon.nova-2-lite-v1:0",
    "Amazon Nova 2 Lite",
    "Fast Amazon Nova 2 Lite model served through Amazon Bedrock ConverseStream.",
    300_000,
    270_000,
    REASONING_NONE,
    &[],
    true,
);
