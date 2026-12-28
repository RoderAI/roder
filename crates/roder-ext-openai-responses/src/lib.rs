pub mod dialect;
pub mod engine;
pub mod extension;
pub mod model_cache;
pub mod openrouter_routing;
pub mod request_mapping;
pub mod tool_definitions;

mod client_search;
mod computer;
mod instructions;
mod native_compaction;
mod prompt_cache;
mod provider_errors;
pub use prompt_cache::prompt_cache_lifetime;
mod replay;
mod request_budget;
mod response_events;
mod response_extract;
mod response_stream;
mod response_tools;
mod response_transport;
mod response_websocket;
mod stream_diagnostics;

#[cfg(test)]
mod tests;

pub use dialect::{
    FireworksDialect, OpenAiDialect, OpenRouterDialect, ResponsesDialect, XaiDialect,
    dialect_for_provider, forwards_tool_result_images,
};
pub use engine::OpenAiResponsesEngine;
pub use extension::OpenAiResponsesExtension;
pub use model_cache::{
    CachedProviderModels, ModelEntry, ModelsResponse, cache_ttl, cached_models, discover_models,
    discover_models_for_provider, force_refresh_requested, lazy_cached_models, save_cached_models,
};
pub use openrouter_routing::OpenRouterRouting;
pub use tool_definitions::{
    openai_model_supports_freeform_apply_patch, openai_model_supports_tool_search,
};
