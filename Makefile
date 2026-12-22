BINARY ?= bin/roder
BINDIR ?= $(HOME)/.local/bin
INSTALL ?= install
INSTALL_BIN ?= roder
LEGACY_INSTALL_BIN ?= rode
WORKSPACE ?= .
BACKEND ?=
PROVIDER ?=
MODEL ?=
REASONING ?=
LISTEN ?= stdio://
VERSION ?=
CLIPPY_PACKAGES ?=
# Respect CARGO_TARGET_DIR when set (e.g. ~/.cargo-target.noindex); default to ./target.
CARGO_TARGET_DIR ?= target
CARGO_DEBUG_BIN := $(CARGO_TARGET_DIR)/debug/roder
# Do not share the default sccache port (4226). A mismatched server makes every
# compile warn, fall back to a local compile, and can write empty object files.
export SCCACHE_SERVER_PORT ?= 4228
# Use this repo's mise toolchain (pinned rust + sccache) even when the shell
# PATH still points at a different wrapper.
ifeq ($(shell command -v mise >/dev/null 2>&1 && echo yes),yes)
  CARGO = mise -C "$(CURDIR)" exec -- cargo
  MBX = mise -C "$(CURDIR)" exec -- env -u RUSTC_WRAPPER mbx
  LOCAL_CARGO = mise -C "$(CURDIR)" exec -- env -u RUSTC_WRAPPER cargo
  ENSURE_SCCACHE = mise -C "$(CURDIR)" exec -- sh "$(CURDIR)/scripts/ensure-sccache-server.sh"
else
  CARGO = cargo
  MBX = env -u RUSTC_WRAPPER mbx
  LOCAL_CARGO = env -u RUSTC_WRAPPER cargo
  ENSURE_SCCACHE = sh "$(CURDIR)/scripts/ensure-sccache-server.sh"
endif

.PHONY: fmt fmt-check clippy clippy-all check-distributions build flash install install-fast run run-existing app-server mock-run mock-existing mock-app-server jaeger dev-deps test test-fast smoke registry-readmes publish-crates publish publish-verify release-brew update-homebrew-tap clean bench-stream-animation clean-target cargo-unlock ensure-sccache prune-incremental

# Wipe the cargo target dir. Incremental builds accumulate session artifacts
# unboundedly (cargo does not GC them on stable); once target/ grows to hundreds
# of thousands of files the filesystem overhead dominates and builds crawl.
# A clean cold rebuild is ~20s, so run this whenever target/ gets bloated.
# Check size: du -sh target ; count files: find target -type f | wc -l
#
# CARGO_TARGET_DIR is normally one directory shared by every worktree and other
# agents' sessions, so `cargo clean` there wipes all of them mid-build. Refuse
# unless FORCE=1; to reclaim only this checkout, prefer `cargo clean -p <crate>`.
clean-target:
	@if pgrep -f "$(CURDIR)/target" >/dev/null 2>&1; then \
		echo "Refusing: cargo/rustc still running for this repo. Check: pgrep -fl '$(CURDIR)/target'" >&2; \
		exit 1; \
	fi
	@case "$(CARGO_TARGET_DIR)" in \
		target|$(CURDIR)/target) ;; \
		*) if [ "$(FORCE)" != "1" ]; then \
			echo "Refusing: $(CARGO_TARGET_DIR) is shared across worktrees; cargo clean would wipe all of them." >&2; \
			echo "Re-run with FORCE=1 if no other session is building, or use: cargo clean -p <crate>" >&2; \
			exit 1; \
		fi ;; \
	esac
	$(CARGO) clean

# Incremental state lives in the shared target dir, one directory per crate per
# checkout path, so deleted or idle worktrees would leave it behind forever.
# Delete crate dirs that no build has touched in INCREMENTAL_MAX_AGE_DAYS; an
# active checkout rewrites its dirs on every build. Cheap; `make build` runs it.
INCREMENTAL_MAX_AGE_DAYS ?= 7
prune-incremental:
	@find "$(CARGO_TARGET_DIR)" -maxdepth 3 -type d -name incremental 2>/dev/null | while read -r dir; do \
		find "$$dir" -mindepth 1 -maxdepth 1 -type d -mtime +$(INCREMENTAL_MAX_AGE_DAYS) -exec rm -rf {} +; \
	done

# Drop stale target locks when no cargo/rustc is using this repo (see `make cargo-unlock-help`).
cargo-unlock:
	@if pgrep -f "$(CURDIR)/target" >/dev/null 2>&1; then \
		echo "Refusing: cargo/rustc still running for this repo. Check: pgrep -fl '$(CURDIR)/target'" >&2; \
		exit 1; \
	fi
	@rm -f "$(CARGO_TARGET_DIR)/debug/.cargo-lock" "$(CARGO_TARGET_DIR)/release/.cargo-lock"
	@echo "Removed $(CARGO_TARGET_DIR)/debug and $(CARGO_TARGET_DIR)/release .cargo-lock files."

cargo-unlock-help:
	@echo "If make build says 'Blocking waiting for file lock on artifact directory':"
	@echo "  1. pgrep -fl 'roder/target|cargo.*roder'   # find the holder (often rust-analyzer)"
	@echo "  2. Wait for it, or stop that job / reload the Cursor window"
	@echo "  3. make cargo-unlock   # only when step 1 shows nothing"
	@echo "rust-analyzer uses target/rust-analyzer (see .vscode/settings.json) to avoid fighting make build."

CARGO_TEST ?= $(shell command -v cargo-nextest >/dev/null 2>&1 && echo "$(CARGO) nextest run" || echo "$(CARGO) test")

# Unit tests only (skips integration `tests/*.rs` binaries such as app-server e2e).
TEST_FAST_ARGS ?= --workspace --lib
# Full workspace test; uses nextest when installed. Enables app-server e2e integration tests.
TEST_ARGS ?= --workspace --features roder-app-server/e2e-tests,roder/full

build: ensure-sccache prune-incremental
	@mkdir -p $(dir $(BINARY))
	$(CARGO) build -p roder --bin roder
	rm -f "$(BINARY)"
	cp "$(CARGO_DEBUG_BIN)" "$(BINARY)"
	@if [ "$$(uname)" = "Darwin" ]; then \
		codesign -f -s - "$(BINARY)" 2>/dev/null || true; \
	fi

# Package the local macOS GUI with app-servers for all supported SSH hosts.
flash:
ifeq ($(shell uname -s),Linux)
	$(CARGO) build --locked --target-dir "$(CARGO_TARGET_DIR)" -p roder-gpui --bin roder-flash -p roder --bin roder
	@echo "Run $(CARGO_TARGET_DIR)/debug/roder-flash or $(CARGO_DEBUG_BIN) flash from your project"
else
	@test "$$(uname -s)" = Darwin || { echo 'make flash requires macOS' >&2; exit 1; }
	python3 -B scripts/test_finish_flash_build.py
	mise -C "$(CURDIR)" exec zig@0.14.1 aqua:rust-cross/cargo-zigbuild@0.23.3 -- \
		env -u RUSTC_WRAPPER bash scripts/build-flash.sh "$(CARGO_TARGET_DIR)"
endif

# Use install-fast for repeated local installs: less optimization, incremental rebuilds.
install: INSTALL_PROFILE := release
install: INSTALL_BUILDER := $(MBX)
# mbx disables Cargo incremental compilation, even for the local profile.
install-fast: INSTALL_PROFILE := local
install-fast: INSTALL_BUILDER := $(LOCAL_CARGO)
install install-fast:
	$(INSTALL_BUILDER) build --profile $(INSTALL_PROFILE) --target-dir "$(CARGO_TARGET_DIR)" -p roder --bin roder
	$(INSTALL) -d "$(BINDIR)"
	$(INSTALL) -m 0755 "$(CARGO_TARGET_DIR)/$(INSTALL_PROFILE)/roder" "$(BINDIR)/$(INSTALL_BIN)"
	@if [ "$(LEGACY_INSTALL_BIN)" != "$(INSTALL_BIN)" ] && [ -e "$(BINDIR)/$(LEGACY_INSTALL_BIN)" ]; then \
		rm -f "$(BINDIR)/$(LEGACY_INSTALL_BIN)"; \
	fi

run: build
	cd "$(WORKSPACE)" && RODER_BACKEND="$(BACKEND)" RODER_PROVIDER="$(PROVIDER)" RODER_MODEL="$(MODEL)" RODER_REASONING="$(REASONING)" "$(CURDIR)/$(BINARY)"

run-existing:
	@test -x "$(BINARY)" || { echo "$(BINARY) does not exist; run 'make build' once first" >&2; exit 1; }
	cd "$(WORKSPACE)" && RODER_BACKEND="$(BACKEND)" RODER_PROVIDER="$(PROVIDER)" RODER_MODEL="$(MODEL)" RODER_REASONING="$(REASONING)" "$(CURDIR)/$(BINARY)"

app-server:
	cd "$(WORKSPACE)" && RODER_BACKEND="$(BACKEND)" RODER_PROVIDER="$(PROVIDER)" RODER_MODEL="$(MODEL)" RODER_REASONING="$(REASONING)" $(CARGO) run --manifest-path "$(CURDIR)/Cargo.toml" -p roder --bin roder -- app-server --listen "$(LISTEN)"

mock-run: build
	cd "$(WORKSPACE)" && RODER_MODEL="$(or $(MODEL),roder/mock/mock)" RODER_REASONING="$(REASONING)" "$(CURDIR)/$(BINARY)"

mock-existing:
	@test -x "$(BINARY)" || { echo "$(BINARY) does not exist; run 'make build' once first" >&2; exit 1; }
	cd "$(WORKSPACE)" && RODER_MODEL="$(or $(MODEL),roder/mock/mock)" RODER_REASONING="$(REASONING)" "$(CURDIR)/$(BINARY)"

mock-app-server:
	cd "$(WORKSPACE)" && RODER_MODEL="$(or $(MODEL),roder/mock/mock)" RODER_REASONING="$(REASONING)" $(CARGO) run --manifest-path "$(CURDIR)/Cargo.toml" -p roder --bin roder -- app-server --listen "$(LISTEN)"

jaeger:
	./jaeger.sh

# rustfmt.toml is stable-only and identical to ComposalAI/vex's, so any
# toolchain formats the same way. Run fmt-check before pushing (CI is off).
fmt:
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all -- --check

# For a short edit loop, set CLIPPY_PACKAGES to the Cargo package names to lint.
ifeq ($(strip $(CLIPPY_PACKAGES)),)
CLIPPY_SCOPE := --workspace
else
CLIPPY_SCOPE := $(foreach package,$(CLIPPY_PACKAGES),-p $(package))
endif

# Cargo's default targets are libraries and binaries.
clippy:
	$(CARGO) clippy $(CLIPPY_SCOPE) --no-deps -- -D warnings

ifneq ($(filter --workspace roder-app-server,$(CLIPPY_SCOPE)),)
CLIPPY_TEST_FEATURES := --features roder-app-server/e2e-tests
endif

clippy-all:
	$(CARGO) clippy $(CLIPPY_SCOPE) --all-targets --no-deps $(CLIPPY_TEST_FEATURES) -- -D warnings

# Lint the minimal, base (released) and full builds of the CLI, and run the
# feature-gated CLI and extension-host tests for minimal and base (`make test`
# covers full).
check-distributions:
	$(CARGO) clippy -p roder --all-targets --no-deps --no-default-features -- -D warnings
	$(CARGO) clippy -p roder --all-targets --no-deps -- -D warnings
	$(CARGO) clippy -p roder --all-targets --no-deps --features full -- -D warnings
	$(CARGO) test -p roder -p roder-extension-host --no-default-features
	$(CARGO) test -p roder -p roder-extension-host

dev-deps:
	$(CARGO) install cargo-nextest --locked

ensure-sccache:
	@$(ENSURE_SCCACHE)

# Frame time and terminal output for each streamed-text animation.
bench-stream-animation:
	$(CARGO) test --release -p roder-tui --lib stream_animation_frame_cost -- --ignored --nocapture

test-fast:
	$(CARGO_TEST) $(TEST_FAST_ARGS)

test:
	$(CARGO_TEST) $(TEST_ARGS)

smoke: test

registry-readmes:
	python3 scripts/check-registry-readmes.py

publish-crates:
	python3 scripts/publish-crates.py

publish:
	./scripts/publish-latest-roder.sh

publish-verify:
	./scripts/verify-latest-roder.sh

release-brew:
	./scripts/release-brew.sh $(VERSION)

update-homebrew-tap:
	./scripts/update-homebrew-tap.sh

clean:
	rm -rf bin
