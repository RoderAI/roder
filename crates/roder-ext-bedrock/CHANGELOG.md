# Changelog
## 0.1.4 (2026-12-27)

### Fixes

#### Move to roder-config and roder-core 0.8

These releases use the 0.8 config and core crates, which drop the "workflow" trigger word. In Flash, prompts that mention "workflow" are sent normally; use `/workflow <task>` to plan one.

## 0.1.3 (2026-12-10)

### Features

#### Compact idle conversations before their prompt cache expires

Roder schedules one background compaction when the last request used more than 35% of the model's context window and the provider supplies a cache lifetime. Resuming work cancels the pending timer.

## 0.1.2 (2026-12-10)

### Fixes

#### Remove the experimental Zerolang integration

Roder no longer ships the `roder zerolang` command, `zerolang_*` tools,
`zerolang` Cargo feature, or `zero-coder-edits` distribution profile. The
standalone Zero compiler and existing project files are unchanged.

## 0.1.1 (2026-12-08)

### Features

#### Add first-party Amazon Bedrock provider (`roder-ext-bedrock`)

Add the `roder-ext-bedrock` extension to Roder's `base` extension set with
ConverseStream SSE/EventStream streaming, AWS SigV4 and bearer API key auth,
tool call support, prompt caching, and catalog registration.
