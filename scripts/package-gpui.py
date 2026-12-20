"""Stage a Flash app bundle or build a portable Windows ZIP."""
import argparse
import gzip
import hashlib
import json
import platform
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import tomllib


def pack_servers(servers, directory):
    directory.mkdir(parents=True, exist_ok=True)
    manifest = {}
    for target, binary in servers.items():
        digest = hashlib.sha256()
        with binary.open("rb") as src, (directory / f"{target}.gz").open("wb") as raw:
            with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0, compresslevel=3) as out:
                while chunk := src.read(1024 * 1024):
                    digest.update(chunk)
                    out.write(chunk)
        manifest[target] = {"sha256": digest.hexdigest()}
    (directory / "manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")


def package(binary, bundle, servers, platform_name):
    root = Path(__file__).resolve().parents[1]
    contents = bundle / "Contents" if platform_name == "macos" else bundle
    executable = contents / {
        "linux": "bin/roder-flash",
        "windows": "bin/roder-flash.exe",
        "macos": "MacOS/roder-gpui",
    }[platform_name]
    executable.parent.mkdir(parents=True, exist_ok=True)
    (contents / "Resources").mkdir(exist_ok=True)
    shutil.copy2(binary, executable)
    executable.chmod(0o755)
    shutil.copyfile(root / "crates/roder-gpui/assets/models/LICENSE",
                    contents / "Resources/Lobe-Icons-LICENSE.txt")
    themes = contents / "Resources/themes"
    themes.mkdir(exist_ok=True)
    for stylesheet in (root / "themes").glob("*.css"):
        shutil.copyfile(stylesheet, themes / stylesheet.name)
    if servers:
        pack_servers(servers, contents / "Resources/flash-servers")
    if platform_name != "macos":
        return

    # Keep Flash's exact feature set without running servers as CFBundleExecutable.
    helper = contents / "Helpers/roder-flash-server"
    helper.parent.mkdir(exist_ok=True)
    shutil.copy2(executable, helper)

    version = tomllib.loads((root / "crates/roder-gpui/Cargo.toml").read_text())["package"]["version"]
    with (contents / "Info.plist").open("wb") as file:
        plistlib.dump(dict(CFBundleIdentifier="sh.roder.workspace", CFBundleName="Roder Flash", CFBundleDisplayName="Roder Flash",
                           CFBundleExecutable="roder-gpui", CFBundlePackageType="APPL",
                           CFBundleIconFile="RoderFlash.icns", CFBundleShortVersionString=version,
                           CFBundleVersion=version, NSHighResolutionCapable=True,
                           NSMicrophoneUsageDescription="Record voice input for your Roder thread."), file)
    with tempfile.TemporaryDirectory() as tmp:
        icons = Path(tmp) / "RoderFlash.iconset"
        icons.mkdir()
        for size in (16, 32, 128, 256, 512):
            for scale, suffix in [(1, ""), (2, "@2x")]:
                pixels = str(size * scale)
                subprocess.run(["sips", "-z", pixels, pixels, str(root / "docs/images/roder-flash-icon.png"),
                                "--out", str(icons / f"icon_{size}x{size}{suffix}.png")],
                               check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["iconutil", "-c", "icns", str(icons), "-o",
                        str(contents / "Resources/RoderFlash.icns")], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("bundle", type=Path)
    target = parser.add_mutually_exclusive_group()
    target.add_argument("--linux", action="store_true", help="Stage a Linux distribution")
    target.add_argument("--windows", action="store_true", help="Write a portable Windows ZIP")
    parser.add_argument("--server", action="append", default=[], metavar="PLATFORM=CLI",
                        help="Include an SSH server built for linux/macos and aarch64/x86_64")
    options = parser.parse_args()
    native = "macos-aarch64" if platform.machine() == "arm64" else "macos-x86_64"
    servers = {} if options.linux or options.windows else {native: options.binary.with_name("roder")}
    for argument in options.server:
        target, separator, filename = argument.partition("=")
        if not separator or target not in {"macos-aarch64", "macos-x86_64", "linux-aarch64", "linux-x86_64"}:
            parser.error("expected PLATFORM=CLI, for example linux-x86_64=target/x86_64-unknown-linux-gnu/release/roder")
        servers[target] = Path(filename)
    if options.linux and not servers:
        parser.error("Provide at least one --server for Linux")
    if options.windows:
        if options.bundle.suffix != ".zip":
            parser.error("Windows output must end in .zip")
        with tempfile.TemporaryDirectory() as tmp:
            package(options.binary, Path(tmp) / "Roder-Flash", servers, "windows")
            shutil.make_archive(str(options.bundle.with_suffix("")), "zip", tmp, "Roder-Flash")
    else:
        package(options.binary, options.bundle, servers, "linux" if options.linux else "macos")
