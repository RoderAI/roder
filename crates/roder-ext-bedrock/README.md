# roder-ext-bedrock

`roder-ext-bedrock` is the Amazon Bedrock provider for [Roder](https://roder.sh).

## What It Does

It connects Roder inference to Amazon Bedrock `ConverseStream` endpoints using either AWS SigV4 credentials (`AWS_PROFILE`, `AWS_ACCESS_KEY_ID` / `AWS_SECRET_ACCESS_KEY`, IAM role / SSO / default SDK chain) or a Bedrock API bearer token (`AWS_BEARER_TOKEN_BEDROCK`).

## How It Fits Into Roder

Roder is an agentic software development system with a Rust CLI/TUI, a JSON-RPC app-server, SDKs, package resources, and first-party runtime extensions. This package is released as part of that workspace so downstream users can depend on the same component boundaries that Roder itself uses.

## Links

- Roder website: https://roder.sh
- Repository: https://github.com/RoderAI/roder

## Publishing

This package is versioned and published with the Roder workspace. Before publishing, run:

```sh
make registry-readmes
python3 scripts/generate-knope-config.py --check
```
