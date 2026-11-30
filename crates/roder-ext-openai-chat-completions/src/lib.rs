pub mod dialect;
pub mod engine;
pub mod extension;
pub mod messages;
pub mod stream;
pub mod tools;

pub use dialect::{
    ChatCompletionsDialect, ChatCompletionsRequestConfig, ChatProviderSpec, ChatStreamOptions,
    ChatThinkingMode, MaxTokensField, StandardChatDialect, config_api_key, config_base_url,
    env_nonempty, first_env_nonempty, nonempty, resolve_api_key, resolve_base_url,
};
pub use engine::{
    ChatCompletionsEngine, OpenAiChatCompletionsEngine, OpenAiChatDialect, build_chat_request_body,
    stream_chat_completions,
};
pub use extension::OpenAiChatCompletionsExtension;
pub use messages::{MISSING_TOOL_RESULT_PLACEHOLDER, chat_messages};
pub use roder_http_kit::HttpAuth;
pub use stream::ChatStreamState;
pub use tools::{chat_tool_choice, chat_tools};
