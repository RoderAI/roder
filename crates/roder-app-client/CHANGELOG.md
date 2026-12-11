## 0.1.1 (2026-12-11)

### Features

#### Build the TUI independently of the app server

Move the shared client into `roder-app-client` so server-only changes no
longer require recompiling the TUI. Use `make install-fast` for incremental
local builds with less optimization. `make install` still builds for release.
Explicit `TuiApp` type annotations now require a client type, and remote
panel constructors take `Option<Arc<dyn RemoteHost>>`.
