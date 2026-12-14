---
name: flash-sandboxes
description: Create, use, inspect and delete ComputeSDK cloud sandboxes in Roder Flash.
exposure: global
---

Use mcp__computesdk__ tools only for sandbox lifecycle and placement. If missing, ask the user to configure COMPUTE_API_KEY or the compute-api-key file in Roder's config directory and restart the local session. Never request or print the key in chat.

1. Call list_sandboxes and follow nextCursor with cursor. Match the exact requested ID with get_sandbox. Resolve ambiguity before making changes.
2. For a new environment, check sandboxes_get_options and get_quote. Explain billable placement and obtain authorization before creating. Use create_sandbox with a descriptive label and the smallest suitable size. Record the returned ID. Check the list before retrying an uncertain creation.
3. In Flash open Sandboxes → ComputeSDK, select the running ID and choose Connect to sandbox. Flash installs Roder inside the sandbox and attaches to that workspace over RPC. For a GitHub checkout choose Set up current GitHub project and connect. Work in the attached remote project using its native tools. Local files, model credentials and the ComputeSDK key stay local. Configure model access separately inside the sandbox.
4. Save requested results before cleanup. Use destroy_sandbox only for an explicitly selected deletion or a disposable environment created for the task with cleanup authorized. Verify the resulting status and report any remaining billable resources.
