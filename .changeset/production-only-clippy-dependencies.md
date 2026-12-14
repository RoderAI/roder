---
roder-config: patch
roder-edit-core: patch
roder-http-kit: patch
roder-skills: patch
---

# Trim production dependencies

Move dependencies used by tests to dev-dependencies and drop the unused `async-stream` dependency from `roder-http-kit`.
