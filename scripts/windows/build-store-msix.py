"""Wrap a verified Windows Flash ZIP in an unsigned Microsoft Store MSIX."""

import argparse
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib
import zipfile


def makeappx():
    sdk = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits" / "10" / "bin"
    tools = sdk.glob("10.0.*/x64/makeappx.exe")
    latest = max(
        tools,
        key=lambda tool: tuple(map(int, tool.parents[1].name.split("."))),
        default=None,
    )
    if latest is None:
        raise FileNotFoundError(f"Install the Windows SDK with MakeAppx under {sdk}")
    return latest


def store_version(version):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError(f"Expected a stable Flash release version, got {version}")
    major, minor, patch = map(int, version.split("."))
    # Microsoft requires a nonzero first component and reserves the fourth.
    components = (major + 1, minor, patch, 0)
    if max(components) > 65535:
        raise ValueError(f"Flash {version} exceeds the MSIX version range")
    return ".".join(map(str, components))


def pack(archive, output):
    template = Path(__file__).resolve().parent / "store"
    with tempfile.TemporaryDirectory() as temporary:
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(temporary)
        stage = Path(temporary) / "Roder-Flash"
        executable = stage / "bin/roder-flash.exe"
        cargo_manifest = template.parents[2] / "crates/roder-gpui/Cargo.toml"
        version = tomllib.loads(cargo_manifest.read_text(encoding="utf-8"))["package"]["version"]
        actual = subprocess.check_output([executable, "--version"], text=True).strip()
        if actual != f"roder-flash {version}":
            raise ValueError(f"Expected roder-flash {version} in the archive, got {actual}")
        manifest = (template / "AppxManifest.xml").read_text(encoding="utf-8")
        (stage / "AppxManifest.xml").write_text(
            manifest.replace("__PACKAGE_VERSION__", store_version(version)), encoding="utf-8"
        )
        shutil.copytree(template / "Assets", stage / "Assets")
        subprocess.run([makeappx(), "pack", "/d", stage, "/p", output, "/o"], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    pack(args.archive, args.output)
