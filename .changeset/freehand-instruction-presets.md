---
roder-core: minor
roder-skills: patch
---

# Send instruction presets only for the tools and modes a request uses

- Models with an Ultra reasoning effort (such as gpt-6.2-sol) now get the Codex V2 agent-control workflow only while delegation is proactive (Ultra effort, ultra mode or swarm mode). At lower efforts they get the one-line explicit-request-only policy, and only when `spawn_agent` is on the request.
- Guidance for discovery tools, file-editing tools and `subscribe_event` follow-ups moved out of the base system prompt. Each part is added to the developer instructions only when its tools are on the request. A shell-only request drops from 868 to 544 instruction tokens; the default tool set is unchanged in size.
- The skills index states the `$name` / `${name}` invocation syntax once on the opening `<skills>` tag and no longer wraps each description in `<description>` and `<usage>` elements (about 25% fewer tokens).
