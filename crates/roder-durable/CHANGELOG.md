## 0.1.3 (2026-12-24)

### Fixes

#### Make the runtime crates publishable to crates.io again

`roder-sandbox`, `roder-roadmap` and five other crates kept version 0.3.0 after moving to `roder-api` 0.5, so the 0.3.0 on crates.io did not work with current Roder crates. They are now 0.4.0. Every package README links to roder.sh.

## 0.1.2 (2026-12-19)

### Features

#### Run durable Roder turns inside Cloudflare Workers

Compile the durable turn engine for WebAssembly and checkpoint each run in a
SQLite Durable Object. The private Worker supports Workers AI text generation
and service bindings for custom inference and tools.

## 0.1.1 (2026-12-14)

### Features

- Store versioned Postcard checkpoints and route PostgreSQL tool claims without parsing JSON
- Batch independent PostgreSQL completions through an optional bounded writer and skip busy tenants
- Meter only native agent transitions and report the narrower CPU subtotal separately from historical usage
- Add demand-driven PostgreSQL dispatch, tenant limits and optional worker CPU profiles
- Reduce PostgreSQL round trips for durable turns and support bounded batch scheduling
- Schedule cold window archival by size and age and safely reclaim unreferenced uploads
- Support PostgreSQL or S3 payloads, isolated claim failures and reconciliation of reserved turns
- Archive closed PostgreSQL windows as one compressed Postcard object with explicit history retrieval
- Add native resumable turns, SQLite and PostgreSQL queues, and retry-safe tenant CPU settlement

### Fixes

- Avoid global queue scans after mass wakeups and exercise multi-process crash recovery
