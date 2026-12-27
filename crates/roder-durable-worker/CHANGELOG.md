## 0.1.3 (2026-12-27)

### Fixes

#### Move to roder-config and roder-core 0.8

These releases use the 0.8 config and core crates, which drop the "workflow" trigger word. In Flash, prompts that mention "workflow" are sent normally; use `/workflow <task>` to plan one.

## 0.1.2 (2026-12-24)

### Fixes

#### Make the runtime crates publishable to crates.io again

`roder-sandbox`, `roder-roadmap` and five other crates kept version 0.3.0 after moving to `roder-api` 0.5, so the 0.3.0 on crates.io did not work with current Roder crates. They are now 0.4.0. Every package README links to roder.sh.

## 0.1.1 (2026-12-14)

### Features

- Add demand-driven PostgreSQL dispatch, tenant limits and optional worker CPU profiles
- Reduce PostgreSQL round trips for durable turns and support bounded batch scheduling
- Support PostgreSQL or S3 payloads, isolated claim failures and reconciliation of reserved turns
- Dispatch durable turns through host-configured inference and remote runners with model and tool restrictions, lease renewal and durable operation reservations.
