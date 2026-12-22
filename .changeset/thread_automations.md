---
roder-gpui: minor
roder: minor
roder-tui: minor
roder-automations: minor
roder-api: minor
roder-app-server: patch
roder-core: patch
roder-config: patch
---

# Ask a thread to do something on a schedule

Say "do this every 2 hours" or "check CI every weekday at 9" in a Roder Flash thread. Roder saves the schedule with the thread, runs it in the same conversation even with the window closed, and moves the thread to an **Automations** section in the sidebar. Pause or remove it from the thread's menu. The automations API also now opens its default store instead of failing on an unexpanded `~`.
