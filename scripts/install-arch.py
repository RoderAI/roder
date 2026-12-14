"""Install or update the latest published Arch builds through pacman."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
from urllib.request import urlopen

REPO = "RoderAI/roder"
TAGS = {"roder": "roder", "roder-flash": "roder-gpui"}


def find_packages(packages, arch):
    found = {}
    for page in range(1, 11):
        url = f"https://api.github.com/repos/{REPO}/releases?per_page=50&page={page}"
        with urlopen(url, timeout=30) as response:
            releases = json.load(response)
        for release in releases:
            if release["draft"] or release["prerelease"]:
                continue
            for name in packages:
                if name in found:
                    continue
                match = re.fullmatch(rf"{TAGS[name]}/v(\d+\.\d+\.\d+)", release["tag_name"])
                if not match:
                    continue
                filename = f"{name}-{match[1]}-1-{arch}.pkg.tar.zst"
                for asset in release["assets"]:
                    if asset["name"] == filename and asset["state"] == "uploaded":
                        found[name] = (release["tag_name"], filename, asset["digest"])
        if len(found) == len(packages):
            return found
        if len(releases) < 50:
            break
    raise SystemExit(f"No {arch} release found for {', '.join(sorted(packages - found.keys()))}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("packages", choices=list(TAGS), nargs="+")
    parser.add_argument("--download-only", action="store_true", help="Save verified packages here")
    args = parser.parse_args()
    arch = platform.machine()
    if arch not in ("x86_64", "aarch64") or platform.system() != "Linux":
        parser.error("Requires x86_64 or aarch64 Linux")
    if not args.download_only and not shutil.which("pacman"):
        parser.error("pacman is required")
    with tempfile.TemporaryDirectory() as tmp:
        paths = []
        for tag, filename, digest in find_packages(set(args.packages), arch).values():
            print(f"Downloading {filename}", flush=True)
            path = Path(tmp) / filename
            url = f"https://github.com/{REPO}/releases/download/{tag}/{filename}"
            with urlopen(url, timeout=120) as response, path.open("wb") as out:
                shutil.copyfileobj(response, out)
            with path.open("rb") as source:
                actual = hashlib.file_digest(source, "sha256").hexdigest()
            if digest != f"sha256:{actual}":
                raise SystemExit(f"SHA-256 verification failed for {filename}")
            paths.append(path)
        if args.download_only:
            for path in paths:
                with path.open("rb") as src, Path(path.name).open("xb") as dst:
                    shutil.copyfileobj(src, dst)
        else:
            subprocess.run(["sudo", "pacman", "-U", *paths], check=True)


if __name__ == "__main__":
    main()
