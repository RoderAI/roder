# roder-ext-roder-cloud

`roder-ext-roder-cloud` is the roder.cloud provider for [Roder](https://roder.sh).

## What It Does

It signs in to roder.cloud with a browser and runs models there through the Responses API, with streaming and tools, paid from Roder Cloud credit.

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
