---
roder-tools: minor
roder-extension-host: minor
roder-core: minor
roder-api: minor
roder-tui: patch
roder-ext-claude-code: patch
roder-ext-plan-mode: patch
---

# Smaller default tool surface: fewer always-on tools and factual schemas

Every tool schema is sent with every request. The default request (GPT/patch profile, bypass mode) drops from 41 tools and 5,692 tool-schema tokens to 35 tools and 4,101 tokens (o200k).

- The `echo` tool is no longer installed by default. Tests that need it register `roder_tools::echo_tool_contributor()` themselves.
- The `media_generate_video` test tool is removed, along with its "Generate video" palette entry.
- `task_ledger.update` and `verification_review` are only advertised under the Eval runtime profile, where the ledger and verification gate run. They stay registered for dispatch.
- The Claude Code tool filter no longer lists the removed `echo` and `media_generate_video` names.
- `exit_plan_mode` is advertised only to threads in plan mode (it already failed elsewhere). It stays registered, so a stray call still gets the `not_in_plan_mode` error. The name is now `roder_api::policy_mode::EXIT_PLAN_MODE_TOOL_NAME`.
- `media_generate_image` is advertised only when an image provider other than the offline fake has credentials, or `[media.image_generation] default_provider` names a provider (naming `fake` opts in to the offline generator). It stays registered for dispatch. New `roder_api::media::MEDIA_GENERATE_IMAGE_TOOL_NAME` and `MediaGenerationService::advertises_image_tool`.
- Descriptions of the largest tools (`agent_message_board`, `spawn_agent`, `grep`, `glob`, `read_file`, `list_files`, `view_image`, the goal tools, the thread event tools and the other agent-control tools) now state what the tool does, its parameters and limits, without workflow advice. No parameter, enum, bound or default was removed; `wait_agent.timeout_ms` and `agent_message_board.limit` now state their defaults as JSON Schema `default`.
- Repeated parameter text is worded once and shared: path forms, the pagination offset, the `response_format` choice (which now states the 240-character line cut) and the agent target.
- The unused `x-roder` retrieval metadata is no longer sent in the `grep`, `glob` and `discovery.*` schemas.
