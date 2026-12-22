#!/usr/bin/env bash
# Builds the Linux release binaries inside the pinned Ubuntu 22.04 image, which
# keeps the GLIBC 2.35 baseline. An x64 host builds both targets.
#
#   build-linux-release.sh TARGET [--cached] [--remote-app-server]
#
# --cached builds through mbx, set up by its GitHub action. Stripped binaries
# land in dist/linux/TARGET. The toolchain comes from $HOME, so $HOME and the
# checkout must both be under $RUNNER_WORKSPACE, which Docker can mount.
set -euo pipefail

image="ubuntu:22.04@sha256:5ec03bb3441e8b0bf3b4f9cd4629a1ae763010dc3035bb8da3ae6cf026486401"
target=$1
cached=false
remote=false
for option in "${@:2}"; do
  case $option in
    --cached) cached=true ;;
    --remote-app-server) remote=true ;;
    *) echo "Unknown option: $option" >&2; exit 2 ;;
  esac
done
case $target in
  x86_64-unknown-linux-gnu | aarch64-unknown-linux-gnu) ;;
  *) echo "Unsupported Linux release target: $target" >&2; exit 2 ;;
esac

if [[ -z ${RODER_IN_BUILD_IMAGE:-} ]]; then
  : "${RUNNER_WORKSPACE:?}"
  # The bare image has no CA certificates, and BoxDuty only allows HTTPS out.
  cp /etc/ssl/certs/ca-certificates.crt "$HOME/host-ca.crt"
  if $cached; then install -m 755 "$(command -v mbx)" "$HOME/.cargo/bin/mbx"; fi
  settings=(-e RODER_IN_BUILD_IMAGE=1 -e "HOME=$HOME" -e "RUNNER_TEMP=$HOME/tmp" -e CI)
  while IFS= read -r name; do settings+=(-e "$name"); done < <(compgen -e | grep '^MBX_' || true)
  exec docker run --rm --init "${settings[@]}" \
    -v "$RUNNER_WORKSPACE:$RUNNER_WORKSPACE" -w "$PWD" "$image" "$PWD/scripts/build-linux-release.sh" "$@"
fi

packages=(ca-certificates curl git python3 binutils clang cmake lld pkg-config)
strip="strip"
if [[ $target == aarch64-* && $(uname -m) == x86_64 ]]; then
  packages+=(gcc-aarch64-linux-gnu g++-aarch64-linux-gnu)
  strip=aarch64-linux-gnu-strip
  export CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc
  export CXX_aarch64_unknown_linux_gnu=aarch64-linux-gnu-g++
  export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C link-arg=--target=aarch64-linux-gnu -C link-arg=-fuse-ld=lld"
fi
sed -i 's|http://|https://|' /etc/apt/sources.list
apt=(apt-get -qq -o "Acquire::https::CaInfo=$HOME/host-ca.crt" -o APT::Update::Error-Mode=any)
"${apt[@]}" update
DEBIAN_FRONTEND=noninteractive "${apt[@]}" install -y "${packages[@]}" >/dev/null
export PATH="$HOME/.cargo/bin:$PATH"
mkdir -p "$RUNNER_TEMP"
git config --global --add safe.directory "$PWD"

cargo=cargo
if $cached; then cargo=mbx; fi
out="$PWD/dist/linux/$target"
mkdir -p "$out"
"$cargo" build --release --locked -p roder --bin roder --target "$target"
"$strip" -o "$out/roder" "target/$target/release/roder"

if $remote; then
  "$cargo" run -p roder-configure -- profile show remote-app-server > dist/remote-app-server-profile.toml
  "$cargo" run -p roder-configure -- generate --profile dist/remote-app-server-profile.toml --out dist/remote-roder
  # Share the target directory so the build cache covers this binary too.
  (cd dist/remote-roder && "$cargo" build --release --target "$target" --target-dir ../../target)
  "$strip" -o "$out/remote-roder" "target/$target/release/remote-roder"
fi

# Only the build machine's own architecture can start here. The workflows check
# the arm64 binary on an arm64 machine.
if [[ $target == "$(uname -m)"-* ]]; then
  python3 scripts/verify-linux-release.py "$out/roder" "$target"
fi
