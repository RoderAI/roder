# roder-dynamic-workflows

`roder-dynamic-workflows` is the dynamic workflow support for [Roder](https://roder.sh).

## What It Does

It runs JavaScript modules that coordinate agents and use their real answers. It covers the script engine, sample-answer checks, agent budgets, structured answers, saved runs that resume after a crash, and the library of saved and built-in workflows. The host supplies the agents.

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
