---
roder-ext-openai-chat-completions: minor
roder-ext-openai-responses: patch
roder: patch
---

# Preserve OpenRouter reasoning replay, session affinity, and WebSocket stale `previous_response_id` recovery

- Capture and replay `reasoning_details`, `reasoning_opaque`, and field-specific reasoning (`reasoning_content`, `reasoning`, `reasoning_text`) across all transcript orderings in `roder-ext-openai-chat-completions`, and add `ChatCompletionsRequestConfig::openrouter()` (`max_completion_tokens` + clamped `x-session-id` affinity).
- Emit clamped `x-session-id` from `OpenRouterDialect::conversation_id_header`, clear stale `previous_response_id` on fresh WebSocket connections, and recover from message-level stale `previous_response_id` rejections (including immediate socket close) in `roder-ext-openai-responses`.
