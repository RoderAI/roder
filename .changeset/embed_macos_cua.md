---
roder: patch
roder-config: major
roder-ext-cua: major
---

# Embed Cua Driver 0.75.4 in Roder on macOS

Local computer use no longer requires CuaDriver.app. Remove local `program` and `socket_path` settings and grant desktop permissions to the host running Roder. Remote Linux runner setup is unchanged.
