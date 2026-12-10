"""Build a macOS application bundle from an already compiled roder-gpui binary."""
import argparse
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import tomllib


def package(binary, bundle):
    root = Path(__file__).resolve().parents[1]
    version = tomllib.loads((root / "crates/roder-gpui/Cargo.toml").read_text())["package"]["version"]
    contents = bundle / "Contents"
    for directory in ("MacOS", "Resources"):
        (contents / directory).mkdir(parents=True, exist_ok=True)
    shutil.copy2(binary, contents / "MacOS/roder-gpui")
    with (contents / "Info.plist").open("wb") as file:
        plistlib.dump(dict(CFBundleIdentifier="sh.roder.workspace", CFBundleName="Roder Flash", CFBundleDisplayName="Roder Flash",
                           CFBundleExecutable="roder-gpui", CFBundlePackageType="APPL",
                           CFBundleIconFile="Roder.icns", CFBundleShortVersionString=version,
                           CFBundleVersion=version, NSHighResolutionCapable=True,
                           NSMicrophoneUsageDescription="Record voice input for your Roder thread."), file)
    with tempfile.TemporaryDirectory() as tmp:
        icons = Path(tmp) / "Roder.iconset"
        icons.mkdir()
        for size in (16, 32, 128, 256, 512):
            for scale, suffix in [(1, ""), (2, "@2x")]:
                pixels = str(size * scale)
                subprocess.run(["sips", "-z", pixels, pixels, str(root / "docs/images/roder-app-icon.png"),
                                "--out", str(icons / f"icon_{size}x{size}{suffix}.png")],
                               check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["iconutil", "-c", "icns", str(icons), "-o",
                        str(contents / "Resources/Roder.icns")], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("bundle", type=Path)
    options = parser.parse_args()
    package(options.binary, options.bundle)
