---
roder: major
roder-app-server: major
roder-dist-hosted: patch
roder-evals: patch
roder-extension-host: major
roder-protocol: major
roder-sdk-python: major
roder-sdk-typescript: major
roder-tools: major
roder-tui: patch
---

# Remove Design Mode from Roder

The `design/*` app-server methods and notifications, `design_*` agent tools,
and `design` Cargo feature are no longer available. Existing user design
documents are left on disk.
