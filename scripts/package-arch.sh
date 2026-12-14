#!/usr/bin/env bash
# Run from the repository root. The archive and its GitHub digest must match.
set -euo pipefail
pkg=${1:?package}
version=${2:?version}
arch=${3:?architecture}
archive=${4:?Linux archive}
digest=${5:?SHA-256}
[[ $pkg == roder || $pkg == roder-flash ]]
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $digest =~ ^[a-f0-9]{64}$ ]]
case "$arch" in
    x86_64) machine='Advanced Micro Devices X86-64' ;;
    aarch64) machine=AArch64 ;;
    *) exit 1 ;;
esac
out=$(cd "$(dirname "$archive")" && pwd)
file="$pkg-$version-1-$arch.pkg.tar.zst"
image=archlinux:base-devel@sha256:4ae23828f35c51930f5c86bb48832100e371907cd9762bd1a1ff5dcee6dae062
# Only package existing binaries. No target code is run in this cross-build.
docker run --rm --platform linux/amd64 --network none \
    -v "$PWD:/repo:ro" -v "$out:/out" \
    -e RODER_PACKAGE="$pkg" -e RODER_VERSION="$version" -e RODER_SHA256="$digest" \
    "$image" bash -euc '
        mkdir /work && cd /work
        cp /repo/{LICENCE,packaging/arch/PKGBUILD,packaging/sh.roder.workspace.desktop,docs/images/roder-flash-icon.png} .
        cp "/out/$1" linux.tar.gz
        cp /etc/makepkg.conf build.conf
        echo "CARCH=$2" >> build.conf
        chown -R nobody /work
        runuser -u nobody -- env HOME=/work makepkg --config /work/build.conf --nodeps
        test -s "$3"
        bsdtar -xf "$3" usr
        LC_ALL=C readelf -h "usr/bin/$RODER_PACKAGE" | grep -F "Machine:" | grep -F "$4"
        cp "$3" /out/
        cd /out && sha256sum "$3" > "$3.sha256"
    ' bash "$(basename "$archive")" "$arch" "$file" "$machine"
