---
roder-tui: minor
roder: minor
roder-config: minor
---

# OpenCode-style composer and Bypass as the default mode

The prompt composer is now a borderless tinted surface with a thick mode-colored left bar and a mode/model info line under the input. Roder now starts in Bypass mode unless `[policy_modes].default` or `--mode` says otherwise; Bypass is shown unlabeled and in neutral colors, while the former "Default" mode is labeled "Approve" and colored as an alternate mode. The bypass startup warning is now opt-in via `warn_on_bypass = true`.
