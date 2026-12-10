# Changelog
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
