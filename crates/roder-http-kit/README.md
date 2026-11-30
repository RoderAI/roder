# roder-http-kit

`roder-http-kit` provides shared pooled HTTP client, authentication, retry, and Server-Sent Events (SSE) transport helpers for [Roder](https://roder.sh) providers and extensions.

## What It Does

It centralizes process-wide `reqwest::Client` pooling, HTTP auth attachment and secret scrubbing, `Retry-After` parsing, policy-driven retries (`ReliabilityRequestPolicy`), and JSON/SSE POST helpers built on `roder-api`.

## How It Fits Into Roder

Roder is an agentic software development system with a Rust CLI/TUI, a JSON-RPC app-server, SDKs, package resources, and first-party runtime extensions. Provider and search extensions share this crate to avoid duplicating HTTP client pools, retry loops, status classification, and SSE framing.

## Links

- Roder website: https://roder.sh
- Repository: https://github.com/RoderAI/roder

## Publishing

This package is versioned and published with the Roder workspace. Before publishing, run:

```sh
make registry-readmes
python3 scripts/generate-knope-config.py --check
```
