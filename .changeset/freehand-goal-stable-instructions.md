---
roder-core: patch
---

# Keep goal developer instructions byte-stable while a goal runs

The goal text added to developer instructions now carries only the token budget and a pointer to `get_goal`. It no longer includes live tokens used, tokens remaining, or elapsed time, so it stays identical across inference rounds and no longer invalidates the provider's cached prompt prefix or Responses websocket incremental requests on every round. Automatic continuation messages and the budget-limit steer still include a snapshot of live usage.
