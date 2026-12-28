use super::*;
use crate::inference::{ModelInstructionOverlay, ModelSchemaPolicy};

/// Retired models stay in the catalog so existing threads, profiles, and compaction policy still
/// resolve them, but they are hidden from every model list.
pub(super) const fn retired(mut model: ModelCatalogEntry) -> ModelCatalogEntry {
    model.hidden = true;
    model
}

pub(super) const fn with_openai_harness_policy(mut model: ModelCatalogEntry) -> ModelCatalogEntry {
    model.schema_policy = ModelSchemaPolicy::RequiredFirstFlat;
    model.instruction_overlay = ModelInstructionOverlay::LiteralToolOutputs;
    model.parallel_tool_calls = model.supports_tools;
    model
}

pub(super) const fn openai_model(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    context_window: u32,
    auto_compact_token_limit: u32,
    supports_compaction: bool,
    supported_reasoning: &'static [ReasoningOption],
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider: PROVIDER_OPENAI,
        default_reasoning: REASONING_MEDIUM,
        supported_reasoning,
        context_window,
        max_context_window: context_window,
        auto_compact_token_limit,
        supports_compaction,
        supports_images: false,
        supports_tools: true,
        supports_structured: false,
        edit_tool: Some("patch"),
        schema_policy: ModelSchemaPolicy::RequiredFirstFlat,
        instruction_overlay: ModelInstructionOverlay::LiteralToolOutputs,
        parallel_tool_calls: true,
        hidden: false,
    }
}

/// Claude models work to a 500K window by default. Up to `max` stays available
/// through the `model_context_window` setting.
const fn claude_context_window(max: u32) -> u32 {
    if max < DEFAULT_CONTEXT_WINDOW {
        max
    } else {
        DEFAULT_CONTEXT_WINDOW
    }
}

pub(super) const fn anthropic_model(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    max_context_window: u32,
    default_reasoning: &'static str,
    supported_reasoning: &'static [ReasoningOption],
    // The direct Anthropic API supports native server-side compaction
    // (`context_management` with a `compact_20260112` edit) on the 1M-context
    // models. Pass `true` there so Roder forwards `auto_compact_token_limit`
    // as the input-token trigger and defers to the server instead of
    // compacting the transcript client-side, which is what prevents 1M
    // sessions ending in "Prompt is too long". Not every model accepts the
    // edit: the API rejects every request carrying it for Haiku 4.5 ("does
    // not support the 'compact_20260112' context management strategy"), so
    // such models must pass `false` and rely on Roder's client-side
    // compaction at `auto_compact_token_limit`.
    supports_compaction: bool,
) -> ModelCatalogEntry {
    let context_window = claude_context_window(max_context_window);
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider: PROVIDER_ANTHROPIC,
        default_reasoning,
        supported_reasoning,
        context_window,
        max_context_window,
        auto_compact_token_limit: context_window / 10 * 9,
        supports_compaction,
        supports_images: false,
        supports_tools: true,
        supports_structured: false,
        edit_tool: Some("edit"),
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::IntuitiveContext,
        parallel_tool_calls: false,
        hidden: false,
    }
}

pub(super) const fn claude_code_model(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    max_context_window: u32,
    default_reasoning: &'static str,
    supported_reasoning: &'static [ReasoningOption],
) -> ModelCatalogEntry {
    let context_window = claude_context_window(max_context_window);
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider: PROVIDER_CLAUDE_CODE,
        default_reasoning,
        supported_reasoning,
        context_window,
        max_context_window,
        auto_compact_token_limit: context_window / 10 * 9,
        // The Claude Code provider re-sends the full Roder transcript every turn
        // and does not reuse CLI sessions, so there is no server-side compaction
        // to rely on. Keep this `false` so Roder proactively compacts the
        // transcript on the fly at `auto_compact_token_limit` instead of waiting
        // for the full context window (which overflows into "Prompt too long").
        supports_compaction: false,
        supports_images: true,
        supports_tools: true,
        supports_structured: false,
        edit_tool: Some(EDIT_TOOL_EDIT),
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::IntuitiveContext,
        parallel_tool_calls: false,
        hidden: false,
    }
}

pub(super) const fn gemini_model(
    provider: &'static str,
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    default_reasoning: &'static str,
    supported_reasoning: &'static [ReasoningOption],
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider,
        default_reasoning,
        supported_reasoning,
        context_window: 1_048_576,
        max_context_window: 1_048_576,
        auto_compact_token_limit: 943_718,
        supports_compaction: false,
        supports_images: true,
        supports_tools: true,
        supports_structured: true,
        edit_tool: Some("edit"),
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::IntuitiveContext,
        parallel_tool_calls: false,
        hidden: false,
    }
}

#[allow(clippy::too_many_arguments)] // const catalog-table constructor
pub(super) const fn xai_model(
    provider: &'static str,
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    context_window: u32,
    default_reasoning: &'static str,
    supported_reasoning: &'static [ReasoningOption],
    supports_images: bool,
    hidden: bool,
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider,
        default_reasoning,
        supported_reasoning,
        context_window,
        max_context_window: context_window,
        auto_compact_token_limit: context_window.saturating_mul(9) / 10,
        supports_compaction: false,
        supports_images,
        supports_tools: true,
        supports_structured: true,
        edit_tool: Some("edit"),
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::Standard,
        parallel_tool_calls: true,
        hidden,
    }
}

pub(super) const fn opencode_model(
    provider: &'static str,
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    context_window: u32,
    default_reasoning: &'static str,
    supported_reasoning: &'static [ReasoningOption],
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider,
        default_reasoning,
        supported_reasoning,
        context_window,
        max_context_window: context_window,
        auto_compact_token_limit: context_window.saturating_mul(9) / 10,
        supports_compaction: false,
        supports_images: false,
        supports_tools: true,
        supports_structured: true,
        edit_tool: Some("edit"),
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::Standard,
        parallel_tool_calls: true,
        hidden: false,
    }
}

pub(super) const fn roder_cloud_model(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    context_window: u32,
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider: PROVIDER_RODER_CLOUD,
        default_reasoning: REASONING_NONE,
        supported_reasoning: RODER_CLOUD_REASONING,
        context_window,
        max_context_window: context_window,
        auto_compact_token_limit: 0,
        supports_compaction: false,
        supports_images: false,
        supports_tools: false,
        supports_structured: false,
        edit_tool: None,
        schema_policy: ModelSchemaPolicy::RequiredFirstFlat,
        instruction_overlay: ModelInstructionOverlay::LiteralToolOutputs,
        parallel_tool_calls: false,
        hidden: false,
    }
}

pub(super) const fn cursor_model(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    context_window: u32,
    auto_compact_token_limit: u32,
    default_reasoning: &'static str,
    supported_reasoning: &'static [ReasoningOption],
) -> ModelCatalogEntry {
    ModelCatalogEntry {
        id,
        display_name,
        description,
        provider: PROVIDER_CURSOR,
        default_reasoning,
        supported_reasoning,
        context_window,
        max_context_window: context_window,
        auto_compact_token_limit,
        supports_compaction: true,
        // Cursor's AgentService proxies vision-capable frontier models and
        // accepts inline images via `agent.v1.SelectedImage`, which the Cursor
        // provider now encodes.
        supports_images: true,
        supports_tools: false,
        supports_structured: false,
        edit_tool: None,
        schema_policy: ModelSchemaPolicy::StandardRequiredFirst,
        instruction_overlay: ModelInstructionOverlay::Standard,
        parallel_tool_calls: false,
        hidden: false,
    }
}
