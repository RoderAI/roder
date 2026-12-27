# Roder Releases

Releases are managed by [knope](https://knope.tech) using **changesets** with
**per-package versioning**. Every Cargo workspace crate and every SDK package
(`sdk/typescript`, `sdk/python`, `packages/edit-tools`) is versioned
independently. Versions only move when a changeset says so — commit messages
never drive version bumps (`[changes] ignore_conventional_commits = true`).

knope owns version bumps, per-package changelogs, git tags
(`<package>/v<version>`), and GitHub releases. Registry publication is a
separate explicit step for the SDK npm packages and PyPI. Publication of crates and the CLI npm
package, and Homebrew updates, run automatically in CI.

## Documenting a change (required for every PR that touches a package)

Add a change file under `.changeset/` describing which packages your PR
changes and how their versions should bump:

```markdown
---
roder-core: minor
roder: patch
---

# Short summary of the change

Optional longer description in Markdown.
```

- File name: anything ending in `.md`, e.g. `.changeset/fix_cheese_distribution.md`.
- Package names are the keys in `knope.toml` (crate names for Rust;
  `roder-sdk-typescript`, `roder-sdk-python`, `roder-edit-tools` for the SDKs).
- Bump types: `major`, `minor`, or `patch`. Knope treats 0.x versions as `0.<breaking>.<feature/fix>`: use `major` for a breaking 0.1 → 0.2 release; `minor` and `patch` both increment the final component. See [Knope semantic versioning](https://knope.tech/reference/concepts/semantic-versioning/).
- The summary becomes the changelog / release-notes entry.
- Interactive alternative: install knope and run `knope document-change`.
- Do **not** put non-changeset files (e.g. a README) in `.changeset/` — knope
  treats every `.md` file there as a change file.

## Versioning gate (CI)

`.github/workflows/changeset-gate.yml` is a required check on `master`. It fails
a PR when:

- a file under a released package's directory changed but no changeset added
  in the PR names that package;
- a pending changeset makes a breaking (`major`) bump and a crate that depends
  on that package has no pending changeset. The gate lists the lines to add;
- any pending changeset is malformed, names an unknown package, or uses an
  invalid bump type;
- `knope.toml` is stale (see "Adding a package").

Bypasses:

- Apply the `skip-changeset` PR label for changes that shouldn't be released
  (e.g. test-only or comment-only changes inside a crate).
- Changes outside package directories (docs, scripts, workflows, roadmap)
  never require a changeset.
- The knope release PR (branch `knope/release`) is exempt because it deletes
  changesets by design.

## Release Flow

1. PRs merge to `master`, each carrying changesets.
2. `prepare-release.yml` runs on every push to `master`: knope combines all
   pending changesets, bumps each affected package's version (crate
   `Cargo.toml` + `Cargo.lock` and workspace dependency requirements, `package.json` + `package-lock.json`,
   `pyproject.toml`), writes per-package `CHANGELOG.md` entries, deletes the
   consumed changesets, and force-pushes the `knope/release` branch with an
   open release preview PR.
3. Merging that release PR is the release gate. `release.yml` then runs
   `knope release`, tagging each released package (`<name>/v<version>`) and
   creating a GitHub release per package with its release notes.
4. The CLI publishes to npm automatically after the Linux x64 and arm64 installation checks pass.
   `crates-release.yml` publishes every crate that is behind on crates.io, using the
   `CARGO_REGISTRY_TOKEN` repository secret. SDK publication to npm and PyPI remains
   manual. Before publishing, run the registry README gate:

   ```sh
   make registry-readmes
   ```

Unchanged packages are untouched: no version bump, no tag, no release. CLI
binary uploads and Homebrew updates run only when the release changes the CLI
version; all release jobs check out the exact release merge commit.

## Configuration

- `knope.toml` is **generated** — never edit it by hand. Regenerate with
  `python3 scripts/generate-knope-config.py` (CI verifies with `--check`).
- The generator scans `crates/*/Cargo.toml` and adds the SDK packages listed
  in its `EXTRA_PACKAGES` table.
- `scripts/check-changesets.py` implements the CI gate; it derives package
  directories from `knope.toml`.

## Adding a package

1. Create the crate with an explicit `version = "0.1.0"` in its `Cargo.toml`
   (crates do **not** use `version.workspace = true`; the workspace has no
   shared version).
2. Run `python3 scripts/generate-knope-config.py` and commit `knope.toml`.
3. For non-Rust packages, add an entry to `EXTRA_PACKAGES` in
   `scripts/generate-knope-config.py` first.
4. Optionally run the "Baseline release tags" workflow (or
   `python3 scripts/init-release-tags.py --push`) to tag the package's
   current version so it isn't released before its first real change.

## One-time setup after adopting knope

Run the **Baseline release tags** workflow (Actions → "Baseline release
tags" → Run workflow). It tags every package at its current version so the
first `knope release` only releases packages with real changes.

## GitHub setup

GitHub Actions must be allowed to create pull requests: Settings → Actions →
General → Workflow permissions → Read and write permissions, with pull
request creation enabled. The workflows only use `GITHUB_TOKEN`.

Note: because the release preview PR is created with `GITHUB_TOKEN`, other
workflows (CI) don't run on it. If you later make the changeset gate or other
checks required for merging, switch `prepare-release.yml` to a PAT.

## Registry Publication

Before any registry publish:

```sh
make registry-readmes
python3 scripts/generate-knope-config.py --check
```

README requirements:

- Every Cargo crate must have its own package-local `README.md` and
  `readme = "README.md"` in `Cargo.toml`.
- npm packages must include `README.md` in `package.json` `files`.
- PyPI packages must keep `[project] readme = "README.md"` in `pyproject.toml`.
- Every package README must link to `https://roder.sh`.

Cargo packages publish in dependency order and crates.io may rate-limit new
crate creation. Use `cargo metadata` to derive the workspace order and include
dev-dependencies in the ordering because `cargo publish` verifies package
tarballs with dev-dependencies resolvable from the registry.

Each release does this on BoxDuty through `crates-release.yml`: it compiles all
pending crates first, then uploads them in a step that alone has the token. If it
fails partway, rerun the job; versions already on crates.io are skipped. To
publish by hand, use `make publish-crates`. Check first with `python3 scripts/publish-crates.py --dry-run`. The embedded macOS Cua
driver is a git dependency that is not on crates.io, so the script leaves the
`embedded-macos` feature out of the published `roder-ext-cua`.

For the CLI npm distribution, see [Roder npm distribution](./roder-npm.md), including
the required first publication and trusted-publisher setup. `@roderai/roder` shares
the CLI version and is published by `release.yml` after signed binary uploads.

For the SDK and edit-tools npm packages:

```sh
cd sdk/typescript
pnpm pack --dry-run
npm publish --access public --registry=https://registry.npmjs.org/

cd ../../packages/edit-tools
pnpm pack --dry-run
npm publish --access public --registry=https://registry.npmjs.org/
```

The direct OpenClaw plugin is versioned as `roder-openclaw` and published as
`@roderai/openclaw`. Its `roder-openclaw/v<version>` tag must resolve to the
exact package source commit. `release.yml` invokes `openclaw-release.yml` when
that package version changes, because tags created using `GITHUB_TOKEN` cannot
trigger a second workflow. A manual tag push or workflow dispatch can also
run the same publisher. The publisher runs the standalone tests while packing
and uses npm trusted publishing with provenance; it has no npm token secret.

Before the first automated publication, maintainers must create the npm package
and configure its trusted publisher for repository `RoderAI/roder`, workflow
`openclaw-release.yml`. Do not advertise a registry installation until that
bootstrap is complete. Users can install a local tarball as described in the
[plugin README](../packages/openclaw/README.md).

For PyPI:

```sh
cd sdk/python
uv build
uv publish
```

For Homebrew and macOS binary signing, CI updates the tap and release assets
automatically — see the "Homebrew" and "macOS signing" sections below. Manual
steps are only needed for recovery.

## Registry Publication Readiness

Before publishing crates to crates.io later:

1. Add publish metadata (description, license, repository) to public crates.
2. Keep registry version requirements aligned with package releases. The generator includes workspace dependency entries in each package's versioned files. When a shared crate receives a breaking version bump, include its reverse dependency closure in the release so registry builds use one compatible API. For example
   `roder-api = { path = "crates/roder-api", version = "0.1.0" }`, and
   extend the knope config generator to keep those dependency versions
   updated (`{ path = "Cargo.toml", dependency = "roder-api" }`).
3. Mark private crates with `publish = false`.

## Homebrew

`brew install RoderAI/tap/roder` is kept current automatically and installs the
signed Apple Silicon release archive by default. Users who want to build locally
can run `brew install --with-source RoderAI/tap/roder`.

When the release PR (`knope/release`) merges, `release.yml` runs `knope release`
to tag `roder/v<version>`, builds release archives, signs and notarizes the
`aarch64-apple-darwin` archive, uploads those archives to the `roder/v<version>`
GitHub release, then runs `scripts/update-homebrew-tap.sh`, which:

1. resolves the released `roder` version from `crates/roder-cli/Cargo.toml`;
2. downloads the signed Apple Silicon release archive
   (`roder-aarch64-apple-darwin.tar.gz`) and immutable source tag tarball, then
   computes their `sha256` values;
3. regenerates `Formula/roder.rb` in `RoderAI/homebrew-tap` so default installs
   use the binary archive and `--with-source` uses the source tag;
4. commits and pushes it (no-op when the tap is already on that version).

The `homebrew` job lives in the same workflow run as `knope release` on purpose:
a tag/release created with the default `GITHUB_TOKEN` does not trigger a separate
downstream workflow, so the tap update has to run inline.

### Required configuration

- Repository secret **`HOMEBREW_TAP_TOKEN`**: a PAT (or fine-grained token) with
  `contents: write` on `RoderAI/homebrew-tap`. Without it the job fails loudly;
  the crate tags/releases from the earlier step are unaffected.
- Repository secret **`APPLE_CERTIFICATE_BASE64`**: base64-encoded Developer ID
  Application `.p12` certificate for signing the macOS CLI.
- Repository secret **`APPLE_CERTIFICATE_PASSWORD`**: password for the `.p12`.
- Repository secret **`APPLE_NOTARIZE_KEY_BASE64`**: base64-encoded App Store
  Connect API key `.p8` for notarization.
- Repository secret **`APPLE_NOTARIZE_KEY_ID`**: App Store Connect API key ID.
- Repository secret **`APPLE_NOTARIZE_ISSUER_ID`**: App Store Connect issuer ID.

### Manual run / recovery

If the automatic release workflow fails before creating jobs, fix the workflow
and run **Release** with `release_sha` set to the exact merged release commit
and `base_sha` set to its pre-version-bump commit. All release jobs use that
immutable source commit, even when the recovery workflow is newer.


Run the same automation locally (dry-run writes the formula under `dist/`
without pushing):

```sh
# Inspect the rendered formula only:
VERSION=0.1.5 make update-homebrew-tap

# Actually push to the tap:
VERSION=0.1.5 HOMEBREW_TAP_TOKEN=ghp_... ./scripts/update-homebrew-tap.sh
```

Then validate against the tap:

```sh
brew audit --strict --online --new RoderAI/tap/roder
brew reinstall RoderAI/tap/roder
brew reinstall --with-source RoderAI/tap/roder
brew test RoderAI/tap/roder
```

`scripts/release-brew.sh` (`make release-brew`) remains a separate, fully manual
helper for cutting a local source release; it is not part of the automated flow.

## Linux binary compatibility

Linux x86_64 and aarch64 archives are built in a pinned Ubuntu 22.04 container
on x64 hosts. The supported runtime baseline is GLIBC 2.35 starting
with CLI 0.3.6. Both versioned and rolling builds run
`scripts/verify-linux-release.py` before publishing: it rejects newer GLIBC
requirements and checks ACP startup plus disabled/enabled Cua tool registration.
The 0.3.5 Linux archives require newer GLIBC symbols (up to 2.39); use 0.3.6 for the Ubuntu 22.04
Blaxel desktop. macOS 0.3.5 remains valid.

The container's multi-architecture digest is pinned in
`scripts/build-linux-release.sh` and in both workflows' arm64 verification jobs;
update them together. It preserves the older userspace while avoiding the
[retirement of GitHub's Ubuntu 22.04 hosts](https://github.com/actions/runner-images/issues/14254).

## macOS signing

Roder publishes signed, notarized macOS apps and CLI downloads for Apple Silicon. The
`publish-latest-roder.yml` workflow signs the latest `aarch64-apple-darwin`
binary before uploading it to the `latest` GitHub release; the release workflow
signs the same target before uploading versioned release archives to GitHub.

CLI signing uses Anchore Quill with a Developer ID Application certificate
and App Store Connect API key. Intel Mac users can build the CLI with
`--with-source`.

### Arch Linux packages

The CLI and Flash publish separate `.pkg.tar.zst` files with SHA-256 sidecars
on their respective GitHub releases. On Arch Linux or Arch Linux ARM run
`python3 scripts/install-arch.py roder roder-flash` from a checkout. This finds
the latest stable build for each package independently. Use `--download-only`
to inspect packages with `pacman -Qip` before installing with `sudo pacman -U`.
These files use GitHub release digests, without a separate pacman signature.
Remove either package with `sudo pacman -R roder` or `sudo pacman -R roder-flash`.

After each Linux archive upload, the Arch workflow verifies the upstream digest
and runs makepkg in a network-isolated Arch container. It repackages the
existing x86_64 and aarch64 binaries without recompiling or stripping them,
checks the ELF architecture, then publishes both packages. To backfill an
existing release, run **Arch packages** in GitHub Actions with `roder` or
`roder-flash` and the corresponding numeric version. The workflow leaves
existing package downloads intact. A release containing only macOS assets
cannot be used for a backfill.

### Roder Flash updates

Include a `roder-gpui` changeset for each Flash update. The release workflow
uploads `Roder-Flash-aarch64-apple-darwin.zip` to `roder-gpui/v<version>`
after verifying the release commit, both bundle version fields, the Developer
ID signature, the stapled notarization ticket and the ZIP's SHA-256 digest.
A retry preserves an existing update. Only a Flash version bump produces an
app ZIP. The ZIP appears exclusively on its Flash release.

The app includes SSH servers for Apple Silicon, Intel Mac and both Linux
architectures. The Linux servers come from the same Ubuntu 22.04 builds and
GLIBC 2.35 checks as the CLI archives. A Flash-only release builds these
components without publishing a CLI update to GitHub, npm or Homebrew.
When both versions change, the CLI publishes as soon as its three archives
are ready. Flash builds its GPUI app and Intel Mac server separately, so a
Flash build or notarization failure does not delay CLI publication.

## Linux runners

Use `boxduty-8x` for Linux jobs. Runners have Docker, passwordless `sudo`,
GitHub CLI and Python. Two limits apply:

- A job-level `container:` does not start, because Docker there cannot mount the
  runner's own files. Use `docker run` and keep mounted files in the workspace.
- Only HTTPS is allowed out, so `apt-get` needs `https://` package sources.

Keep these jobs on GitHub-hosted runners:

- Jobs that must run on ARM64, since the BoxDuty pool is x64.
- [npm trusted publishing](https://docs.npmjs.com/trusted-publishers/), which requires a hosted runner.
- Pull requests from forks, which must stay outside the repository's runner pool.

## CLI release builds

Linux archives build on `boxduty-8x` with `scripts/build-linux-release.sh`, which
compiles both targets inside the pinned Ubuntu 22.04 image. The arm64 binary is
cross-compiled, so a short job on GitHub's `ubuntu-24.04-arm` must verify and
start it before anything is published.

Mac archives build on the
[Namespace](https://namespace.so/docs/solutions/github-actions) runner
`nscloud-macos-tahoe-arm64-12x28`, as do Flash's Mac compile and packaging jobs.
The Namespace GitHub app must stay installed on the organization, or these jobs
never start. Mac runners only build, sign and package; tests run on Linux.

- `release.yml` compiles versioned releases from scratch. Do not add a compiler
  cache to it: tampered cache content could end up in a signed binary.
- `publish-latest-roder.yml` runs on every push to `master` and caches with
  [Mr. Boxington](https://mr-boxington.jdx.dev/github-action). It rebuilds only
  the crates whose sources changed and those that depend on them. Mac builds
  use GitHub's Actions cache and Linux builds use BoxDuty's regional one. Only
  pushes to `master` save it. Change `cache-generation` in the workflow to start over.

Namespace cache volumes were tried and dropped. Each one lives on a single host,
so with a few builds a day most jobs started empty, and the branch protection is
a workflow label that any branch can edit.

### Microsoft Store

The Windows Flash release job produces the unsigned `Roder-Flash-Store-x64.msix`
in its `windows-flash-store-x86_64` Actions artifact. Upload it to the Packages
section of the [Roder Flash submission](https://partner.microsoft.com/en-US/dashboard/products/9MTZKB7Z7CMJ/overview)
in Partner Center. Microsoft signs the package during publishing. Use a release
build for submission because the manual Windows Flash preview includes only
local project support.

The [Microsoft Store Flash update workflow](https://github.com/RoderAI/roder/actions/workflows/microsoft-store.yml)
submits the full Windows release MSIX for certification. It keeps the existing
listing and defaults to a manual publishing hold. After certification, select
**Publish now** in Partner Center. Set `STORE_PUBLISH_AFTER_CERTIFICATION` to
`true` to publish approved updates automatically. The workflow leaves existing
pending submissions in place.

For setup, associate a dedicated Microsoft Entra application with Partner Center
and grant the Store submission permissions for Roder Flash. Configure a
[federated credential for GitHub Actions](https://learn.microsoft.com/en-us/entra/identity-platform/how-to-add-credentials#add-a-federated-credential)
with issuer `https://token.actions.githubusercontent.com`, subject
`repo:RoderAI/roder:environment:microsoft-store`, and audience
`api://AzureADTokenExchange`. Set `STORE_TENANT_ID` and `STORE_CLIENT_ID` as
variables in the repository's `microsoft-store` Actions environment. Restrict
the environment's deployment branch to `master`. The workflow exchanges a
short-lived GitHub OIDC token for a Store API token.

Run the workflow with **Check connection** selected to verify authentication.
Once the first Store submission is published, deselect **Check connection**
and supply the Release run ID to submit an existing release artifact. Set the
repository variable `STORE_AUTOMATIC_UPDATES` to `true` to submit future Flash
release builds automatically.
