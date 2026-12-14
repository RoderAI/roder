#!/usr/bin/env bash
# Package the same directory shipped in the portable Linux archive.
set -euo pipefail
app=${1:?expected staged Roder-Flash directory}
version=${2:?expected Flash version}
repo=$(cd "$(dirname "$0")/.." && pwd)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Invalid version" >&2; exit 1; }
binary="$app/bin/roder-flash"
test -x "$binary"
test -s "$app/Resources/flash-servers/manifest.json"
# Read ELF e_machine so cross-packaging cannot mislabel a build.
case "$(od -An -tu2 -j18 -N2 --endian=little "$binary" | tr -d ' ')" in
    62) arch=amd64 ;;
    183) arch=arm64 ;;
    *) echo "Unsupported Flash architecture" >&2; exit 1 ;;
esac

root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
chmod 755 "$root"
mkdir -p "$root"/{DEBIAN,usr/{bin,lib,share/applications}}
cp -R "$app" "$root/usr/lib/roder-flash"
ln -s ../lib/roder-flash/bin/roder-flash "$root/usr/bin/roder-flash"
install -Dm644 "$repo/LICENCE" "$root/usr/share/doc/roder-flash/copyright"
install -Dm644 "$repo/docs/images/roder-flash-icon.png" \
    "$root/usr/share/icons/hicolor/1024x1024/apps/roder-flash.png"
cat > "$root/usr/share/applications/sh.roder.workspace.desktop" <<'DESKTOP'
[Desktop Entry]
Name=Roder Flash
Type=Application
Exec=roder-flash
Icon=roder-flash
Terminal=false
Categories=Development;
DESKTOP

cat > "$root/DEBIAN/control" <<CONTROL
Package: roder-flash
Version: $version
Architecture: $arch
Maintainer: Pandelis Zembashis <info@pandelis.me>
Section: devel
Priority: optional
Homepage: https://roder.sh/flash/
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libfontconfig1, libvulkan1, libwayland-client0, libx11-6, ca-certificates
Recommends: mesa-vulkan-drivers | vulkan-icd, openssh-client, xdg-utils
Description: Native workspace for local and remote coding agents
CONTROL
dpkg-deb --root-owner-group -Zgzip -z1 --build "$root" "roder-flash_${version}_${arch}.deb"
