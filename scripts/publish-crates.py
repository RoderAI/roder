#!/usr/bin/env python3
"""Publish workspace crates to crates.io in dependency order.

Skips versions that are already there. Use --dry-run to package and compile
everything that would be published, without uploading. After that, --no-verify
uploads without compiling again.
"""

from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections import defaultdict, deque
from collections.abc import Iterator
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

CUA_MANIFEST = REPO_ROOT / "crates" / "roder-ext-cua" / "Cargo.toml"
# Git dependencies that are not on crates.io, which refuses such manifests.
GIT_ONLY_DEPENDENCIES = ("cua-driver-core", "platform-macos")


def without_embedded_driver(manifest: str) -> str:
    """roder-ext-cua's manifest without the `embedded-macos` feature."""
    kept = [
        line
        for line in manifest.splitlines(keepends=True)
        if not line.startswith((*GIT_ONLY_DEPENDENCIES, "embedded-macos ="))
    ]
    stripped = "".join(kept).replace('default = ["embedded-macos"]', "default = []")
    if stripped.count("default = []") != 1 or any(
        name in stripped for name in GIT_ONLY_DEPENDENCIES
    ):
        raise RuntimeError("could not remove the embedded macOS driver from roder-ext-cua")
    return stripped


@contextmanager
def crates_io_manifests() -> Iterator[None]:
    """Edit the workspace into its crates.io form, then restore it."""
    lockfile = REPO_ROOT / "Cargo.lock"
    originals = {path: path.read_bytes() for path in (CUA_MANIFEST, lockfile)}
    try:
        CUA_MANIFEST.write_text(without_embedded_driver(CUA_MANIFEST.read_text()))
        # Drops the driver from the lockfile that is packaged with the CLI.
        subprocess.run(["cargo", "update", "--workspace", "--quiet"], cwd=REPO_ROOT, check=True)
        yield
    finally:
        for path, content in originals.items():
            path.write_bytes(content)


def is_publishable_to_crates_io(package: dict[str, object]) -> bool:
    registries = package.get("publish")
    return registries is None or "crates-io" in registries


def publish_order_from_metadata(meta: dict[str, object]) -> list[str]:
    members = {
        package["id"]: package
        for package in meta["packages"]
        if package["id"] in meta["workspace_members"]
        and is_publishable_to_crates_io(package)
    }
    name_to_id = {package["name"]: package_id for package_id, package in members.items()}
    graph: dict[str, set[str]] = defaultdict(set)
    indeg: dict[str, int] = defaultdict(int)

    for package_id, package in members.items():
        indeg.setdefault(package_id, 0)
        for dep in package.get("dependencies", []):
            dep_id = name_to_id.get(dep["name"])
            if dep_id and dep_id != package_id:
                dependents = graph[dep_id]
                if package_id not in dependents:
                    dependents.add(package_id)
                    indeg[package_id] += 1

    queue = deque(
        sorted(
            [package_id for package_id in members if indeg[package_id] == 0],
            key=lambda package_id: members[package_id]["name"],
        )
    )
    order: list[str] = []
    while queue:
        package_id = queue.popleft()
        order.append(members[package_id]["name"])
        for nxt in sorted(graph[package_id], key=lambda pid: members[pid]["name"]):
            indeg[nxt] -= 1
            if indeg[nxt] == 0:
                queue.append(nxt)

    if len(order) != len(members):
        omitted = sorted(
            members[package_id]["name"]
            for package_id in members
            if members[package_id]["name"] not in order
        )
        raise RuntimeError(
            "publish order omitted publishable workspace members "
            f"(dependency cycle or invalid graph): {', '.join(omitted)}"
        )

    return order


def publish_order() -> list[str]:
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1"],
            cwd=REPO_ROOT,
            text=True,
        )
    )
    return publish_order_from_metadata(meta)


def local_versions() -> dict[str, str]:
    meta = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--no-deps", "--format-version", "1"],
            cwd=REPO_ROOT,
            text=True,
        )
    )
    return {package["name"]: package["version"] for package in meta["packages"]}


def published_versions(name: str) -> set[str]:
    # Every workspace crate name has at least four characters.
    url = f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}"
    try:
        with urllib.request.urlopen(url, timeout=30) as response:
            lines = response.read().decode().splitlines()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return set()
        raise
    return {json.loads(line)["vers"] for line in lines}


def publish_package(name: str, verify: bool = True) -> None:
    command = ["cargo", "publish", "-p", name, "--allow-dirty"]
    if not verify:
        command.append("--no-verify")
    while True:
        result = subprocess.run(
            command,
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
        )
        if result.returncode == 0:
            print(result.stdout, end="", flush=True)
            return

        combined = f"{result.stdout}\n{result.stderr}"
        print(combined, end="", flush=True)
        match = re.search(
            r"Please try again after ([A-Za-z]{3}, \d{2} [A-Za-z]{3} \d{4} \d{2}:\d{2}:\d{2} GMT)",
            combined,
        )
        if match:
            retry_at = datetime.strptime(match.group(1), "%a, %d %b %Y %H:%M:%S GMT").replace(
                tzinfo=timezone.utc
            )
            wait_seconds = max(1, int((retry_at - datetime.now(timezone.utc)).total_seconds()) + 1)
            print(
                f"publish-crates: rate limited; sleeping {wait_seconds}s before retrying {name}",
                flush=True,
            )
            time.sleep(wait_seconds)
            continue

        raise subprocess.CalledProcessError(
            result.returncode, result.args, result.stdout, result.stderr
        )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dry-run", action="store_true")
    parser.add_argument("--no-verify", action="store_true")
    args = parser.parse_args()

    versions = local_versions()
    order = publish_order()
    pending = [name for name in order if versions[name] not in published_versions(name)]
    print(f"publish-crates: {len(pending)} to publish, {len(order) - len(pending)} up to date")
    if not pending:
        return 0

    with crates_io_manifests():
        if args.dry_run:
            packages = [flag for name in pending for flag in ("-p", name)]
            return subprocess.run(
                ["cargo", "publish", "--dry-run", "--allow-dirty", *packages], cwd=REPO_ROOT
            ).returncode
        for name in pending:
            print(f"publish-crates: {name} {versions[name]}", flush=True)
            publish_package(name, verify=not args.no_verify)
            time.sleep(2)

    print(f"publish-crates: done ({len(pending)} published)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
