# roder-supergrok-auth

`roder-supergrok-auth` is the Grok Build (xAI account) sign-in support for [Roder](https://roder.sh).

## What It Does

It manages sign-in, private token storage, locked refreshes, status, and logout for the Roder CLI and providers. Without a Roder sign-in, it reads the Grok Build CLI's xAI session and never changes it.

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
