## 0.4.0 (2027-01-02)

### Breaking Changes

#### Show SuperGrok as Grok Build and make its sign-in more reliable

- The SuperGrok provider is now shown as Grok Build. Its id is still `supergrok`, so saved settings and threads keep working, and `grok-build` is accepted too.
- If you have not signed in to it in Roder, Roder uses the Grok Build CLI's sign-in when that is an xAI account. It only reads that sign-in. Grok Build sign-ins through Cursor still need `roder auth login supergrok`.
- The saved sign-in is now readable only by you.
- Several Roder processes no longer refresh the sign-in at the same time, which could sign you out.
- When xAI rejects a token early, Roder refreshes it and retries instead of failing the turn.
- Sign-in and refresh requests now time out instead of hanging.

## 0.3.0 (2026-12-24)

### Breaking Changes

#### Make every crate publishable to crates.io

Fifteen crates kept their version after moving to `roder-api` 0.5, so the releases on crates.io did not work with current Roder crates. They get a new breaking version. The crates.io release of `roder-ext-cua` leaves out the embedded macOS desktop driver, which is not on crates.io; Roder from npm and Homebrew still includes it. `roder-automations` now builds on its own.

## 0.2.1 (2026-11-27)

### Fixes

- Fix every `cargo clippy --workspace --all-targets -D warnings` error. The fixes are behavior-preserving lint cleanups (collapsed `if let` chains, removed no-op conversions, derived `Default`s, test modules moved after the items they test). Targeted `#[allow]`s with reasons cover wire types and const table constructors.

## 0.2.0 (2026-10-27)

### Breaking Changes

#### Release a coherent runtime API compatibility boundary

Adopt explicit shared-read/exclusive/coordinator scheduling, typed custom-provider
capabilities, and owned worktree metadata. Rust integrators must update
ToolExecutor implementations to execution_mode and initialize the new public
configuration and ownership fields.

Release the shared API's reverse dependency closure together so older consumers
cannot resolve patch-compatible packages that expose incompatible API types.
The CLI package also exports a Rust library, so its compatibility release is
0.4.0. Existing command-line use remains supported.

## 0.1.4 (2026-10-11)

### Features

#### Name the program embedding Roder in sign-in hints

Programs that embed the Roder runtime ship their own command line, so a hint
such as "run `roder auth login codex`" means nothing to their users.
`roder_api::cli_identity` lets the embedding program set its identity once at
startup with `set_cli_identity(CliIdentity { name, auth_login, auth_dir })`.

- Every sign-in hint (Codex, SuperGrok, Kimi Code, and Jev's text-model notes)
  now names the configured `auth_login` command, with `{provider}` replaced by
  the provider id. Roder's own default is `roder auth login {provider}`.
- The Codex, SuperGrok and Kimi Code token stores keep their files directly in
  the configured `auth_dir`. Without one they keep using `auth/` under Roder's
  data folder: `RODER_DATA_DIR`, else `RODER_CONFIG_DIR`, else `~/.roder`.
- Reading the identity before one is set uses Roder's defaults without fixing
  them, so an embedding program can still set its own afterwards.
- The Codex sign-in's busy-port error names the configured program.

## 0.1.3 (2026-07-07)

### Fixes

#### Make provider browser auth robust on WSL and add Kimi Code API key login

Print auth URLs before opening browsers, fall back to WSL-friendly browser commands, and allow `roder auth login kimi-code --api-key [KEY]`.

## 0.1.2 (2026-06-22)

### Fixes

- Stabilize Roder startup, streaming responses, and provider behavior

## 0.1.1 (2026-06-15)

### Fixes

#### Package-specific registry READMEs

Add package-specific README files for every Cargo crate, ensure npm and PyPI package READMEs link to roder.sh, and tighten the registry README verifier to require package-local documentation.

#### Registry README metadata and publish checklists

Ensure Cargo crates inherit the workspace README, document npm and PyPI publishing steps in package READMEs, and add a registry README verifier for future publishes.

#### Improve SuperGrok xAI OAuth 2.0 device authorization flow

- Fix unit test compilation after adding device_authorization_endpoint support (struct literals in tests).
- Return the signed-in email (parsed from id_token when present) from `device_flow()` so `roder auth login supergrok` prints the account email on success, matching behavior of status and Codex login.
- Use a reqwest client with a custom User-Agent ("Roder/1.0 (+https://roder.sh)") for all discovery, device authorization, token exchange, and refresh calls. This improves reliability against Cloudflare protections on auth.x.ai endpoints.
- All device flow steps (client_id, scope, grant_type device_code, polling for authorization_pending/slow_down/expired) continue to match xAI's published OIDC discovery and supported grant types.
