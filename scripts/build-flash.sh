#!/usr/bin/env bash
# Run from the repository root via make flash.
set -euo pipefail

target_dir=$1
case "$(uname -m)" in
    arm64) other_arch=x86_64 ;;
    x86_64) other_arch=aarch64 ;;
    *) echo "Unsupported Mac architecture: $(uname -m)" >&2; exit 1 ;;
esac
other_mac="$other_arch-apple-darwin"
linux_arm=aarch64-unknown-linux-gnu
linux_intel=x86_64-unknown-linux-gnu

# Use the same Rust toolchain for Cargo, Zig builds, and rustup target installs.
toolchain_cargo=$(rustup which cargo)
export PATH="$(dirname "$toolchain_cargo"):$PATH"
# The packager needs tomllib, which the macOS system Python may lack.
python=$(mise which python3)
rustup target add "$other_mac" "$linux_arm" "$linux_intel"

mbx build --locked --target-dir "$target_dir" -p roder-gpui --bin roder-gpui -p roder --bin roder
mbx build --locked --target-dir "$target_dir" -p roder --bin roder --target "$other_mac"
# Let Zig select its linker instead of the workspace's native Linux linker.
RUSTFLAGS='' mbx zigbuild --locked --target-dir "$target_dir" -p roder --bin roder \
    --target "$linux_arm.2.35" --target "$linux_intel.2.35"

mkdir -p bin
stage=$(mktemp -d "bin/.flash-build.XXXXXXXX")
bundle='Roder Flash.app'
trap 'rm -rf "$stage"' EXIT
"$python" scripts/package-gpui-macos.py "$target_dir/debug/roder-gpui" "$stage/$bundle" \
    --server "macos-$other_arch=$target_dir/$other_mac/debug/roder" \
    --server "linux-aarch64=$target_dir/$linux_arm/debug/roder" \
    --server "linux-x86_64=$target_dir/$linux_intel/debug/roder"
codesign --force --sign - "$stage/$bundle"
codesign --verify --deep --strict "$stage/$bundle"
# AppKit still looks up resources in the original bundle while Flash is running.
"$python" scripts/finish_flash_build.py "$stage/$bundle"
