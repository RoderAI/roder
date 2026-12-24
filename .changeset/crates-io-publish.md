---
roder-dynamic-workflows: major
roder-ext-runner-unix-local: major
roder-ext-task-ledger: major
roder-ext-verification: major
roder-roadmap: major
roder-sandbox: major
roder-usage-analytics: major
roder-app-client: patch
roder-core: patch
roder-durable: patch
roder-durable-worker: patch
roder-protocol: patch
roder-tools: patch
---

# Make the runtime crates publishable to crates.io again

`roder-sandbox`, `roder-roadmap` and five other crates kept version 0.3.0 after moving to `roder-api` 0.5, so the 0.3.0 on crates.io did not work with current Roder crates. They are now 0.4.0. Every package README links to roder.sh.
