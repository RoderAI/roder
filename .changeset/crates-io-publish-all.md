---
roder-ext-fork-rift: major
roder-ext-github-review: major
roder-ext-mysql-session: major
roder-ext-notify-desktop: major
roder-ext-notify-terminal: major
roder-ext-postgres-session: major
roder-ext-runner-cloudflare: major
roder-ext-runner-daytona: major
roder-ext-runner-docker: major
roder-ext-runner-e2b: major
roder-ext-runner-modal: major
roder-ext-runner-runloop: major
roder-ext-runner-vercel: major
roder-ext-task-process: major
roder-supergrok-auth: major
roder-automations: patch
roder-ext-cua: patch
---

# Make every crate publishable to crates.io

Fifteen crates kept their version after moving to `roder-api` 0.5, so the releases on crates.io did not work with current Roder crates. They get a new breaking version. The crates.io release of `roder-ext-cua` leaves out the embedded macOS desktop driver, which is not on crates.io; Roder from npm and Homebrew still includes it. `roder-automations` now builds on its own.
