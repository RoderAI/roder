#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/../.."

mkdir -p evals/harbor/artifacts

image="${RODER_HARBOR_BUILDER_IMAGE:-ubuntu:20.04}"
rust_version="${RODER_HARBOR_RUST_VERSION:-1.100.0}"
platforms="${RODER_HARBOR_BUILDER_PLATFORMS:-linux/amd64 linux/arm64}"

for platform in $platforms; do
  case "$platform" in
    linux/amd64)
      arch=amd64
      ;;
    linux/arm64)
      arch=arm64
      ;;
    *)
      echo "Unsupported RODER_HARBOR_BUILDER_PLATFORMS entry: $platform" >&2
      exit 1
      ;;
  esac

  target_dir="${RODER_HARBOR_BUILDER_TARGET_DIR:-/tmp/roder-harbor-target-$arch}"
  target_volume="${RODER_HARBOR_BUILDER_TARGET_VOLUME:-roder-harbor-target-ubuntu2004-$arch}"
  output="/workspace/evals/harbor/artifacts/roder-linux-$arch"

  docker run --rm \
    --platform "$platform" \
    -e CARGO_TARGET_DIR="$target_dir" \
    -e CARGO_HOME=/usr/local/cargo \
    -e RUSTUP_HOME=/usr/local/rustup \
    -e RODER_HARBOR_RUST_VERSION="$rust_version" \
    -e HOST_UID="$(id -u)" \
    -e HOST_GID="$(id -g)" \
    -v "$PWD:/workspace" \
    -v "roder-harbor-cargo-registry-$arch":/usr/local/cargo/registry \
    -v "roder-harbor-cargo-git-$arch":/usr/local/cargo/git \
    -v "roder-harbor-rustup-$arch":/usr/local/rustup \
    -v "$target_volume":"$target_dir" \
    -w /workspace \
    "$image" \
    bash -lc '
      set -euo pipefail
      export DEBIAN_FRONTEND=noninteractive
      apt-get update
      apt-get install -y --no-install-recommends build-essential ca-certificates clang cmake curl file lld make perl pkg-config libssl-dev
      if ! [ -x /usr/local/cargo/bin/cargo ]; then
        curl --proto "=https" --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RODER_HARBOR_RUST_VERSION"
      else
        /usr/local/cargo/bin/rustup toolchain install "$RODER_HARBOR_RUST_VERSION" --profile minimal >/dev/null 2>&1 || true
        /usr/local/cargo/bin/rustup default "$RODER_HARBOR_RUST_VERSION" >/dev/null 2>&1 || true
      fi
      export PATH=/usr/local/cargo/bin:$PATH
      cargo build --release -p roder --bin roder
      cp "$CARGO_TARGET_DIR/release/roder" "$0.new"
      chmod +x "$0.new"
      chown "$HOST_UID:$HOST_GID" "$0.new"
      mv "$0.new" "$0"
      file "$0"
      (objdump -T "$0" | grep -oE "GLIBC_[0-9.]+" | sort -Vu | tail -n 5 || true)
    ' "$output"

  chmod +x "evals/harbor/artifacts/roder-linux-$arch"
  echo "Wrote evals/harbor/artifacts/roder-linux-$arch"
done
