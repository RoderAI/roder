#!/usr/bin/env bash
# Run from the repository root via make flash.
set -euo pipefail

target_dir=$1
case "$(uname -m)" in
    arm64) other_arch=x86_64 ;;
    x86_64) other_arch=aarch64 ;;
    *) echo "Unsupported Mac architecture: $(uname -m)" >&2; exit 1 ;;
esac
command -v cargo-zigbuild >/dev/null || {
    echo "Install the SSH cross-compiler with: cargo install --locked cargo-zigbuild" >&2
    exit 1
}
other_mac="$other_arch-apple-darwin"
linux_arm=aarch64-unknown-linux-gnu
linux_intel=x86_64-unknown-linux-gnu
rustup target add "$other_mac" "$linux_arm" "$linux_intel"

cargo build --locked --target-dir "$target_dir" -p roder-gpui --bin roder-gpui -p roder --bin roder
cargo build --locked --target-dir "$target_dir" -p roder --bin roder --target "$other_mac"
# Let Zig select its linker instead of the workspace's native Linux linker.
RUSTFLAGS='' cargo zigbuild --locked --target-dir "$target_dir" -p roder --bin roder \
    --target "$linux_arm.2.35" --target "$linux_intel.2.35"

mkdir -p bin
stage=$(mktemp -d "bin/.flash-build.XXXXXXXX")
bundle='Roder Flash.app'
trap 'rm -rf "$stage"' EXIT
python3 scripts/package-gpui-macos.py "$target_dir/debug/roder-gpui" "$stage/$bundle" \
    --server "macos-$other_arch=$target_dir/$other_mac/debug/roder" \
    --server "linux-aarch64=$target_dir/$linux_arm/debug/roder" \
    --server "linux-x86_64=$target_dir/$linux_intel/debug/roder"
codesign --force --sign - "$stage/$bundle"
codesign --verify --deep --strict "$stage/$bundle"
# Publish in one rename, including when replacing a populated app directory.
python3 - "$stage/$bundle" "bin/$bundle" <<'PYTHON'
import ctypes
import errno
import os
import sys

source, destination = map(os.fsencode, sys.argv[1:])
try:
    os.rename(source, destination)
except OSError as error:
    if error.errno not in (errno.ENOTEMPTY, errno.EEXIST):
        raise
    libc = ctypes.CDLL(None, use_errno=True)
    if libc.renamex_np(source, destination, 0x2) != 0:  # Darwin RENAME_SWAP
        code = ctypes.get_errno()
        raise OSError(code, os.strerror(code))
PYTHON
printf 'Built %s/bin/%s\n' "$PWD" "$bundle"
