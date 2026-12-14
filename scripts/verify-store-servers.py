"""Verify that the expected SSH server binaries survived the Store packaging step."""

import gzip
import hashlib
import json
from pathlib import Path
import sys
import zipfile

prefix = "Resources/flash-servers/"
expected = {
    "linux-aarch64": Path("servers/flash-ssh-aarch64-unknown-linux-gnu/roder"),
    "linux-x86_64": Path("servers/flash-ssh-x86_64-unknown-linux-gnu/roder"),
    "macos-aarch64": Path("servers/flash-ssh-aarch64-apple-darwin/roder"),
    "macos-x86_64": Path("servers/flash-ssh-x86_64-apple-darwin/roder"),
}
with zipfile.ZipFile(sys.argv[1]) as package:
    manifest = json.loads(package.read(prefix + "manifest.json"))
    if manifest.keys() != expected.keys():
        raise ValueError(f"Unexpected SSH platforms: {sorted(manifest)}")
    for platform, binary in expected.items():
        with binary.open("rb") as source:
            original = hashlib.file_digest(source, "sha256").hexdigest()
        with package.open(prefix + platform + ".gz") as compressed, gzip.GzipFile(fileobj=compressed) as bundled:
            actual = hashlib.file_digest(bundled, "sha256").hexdigest()
        if actual != original or actual != manifest[platform]["sha256"]:
            raise ValueError(f"SSH server checksum mismatch for {platform}")
        print(f"{platform}: {actual}")
