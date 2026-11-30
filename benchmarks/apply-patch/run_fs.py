"""Benchmark the first-party Codex CLI and Roder's local tool on disk."""

import argparse
from collections import Counter
from dataclasses import dataclass
import json
import os
from pathlib import Path
import shutil
from statistics import median, quantiles
import subprocess
import tempfile
from time import perf_counter_ns


HERE = Path(__file__).resolve().parent
RODER = HERE.parents[1]


@dataclass
class Workload:
    name: str
    before: dict[str, bytes]
    after: dict[str, bytes]
    patch: bytes


def git(*args):
    return subprocess.check_output(["git", "-C", str(RODER), *args])


def build_roder(target):
    target = target.resolve()
    with tempfile.TemporaryDirectory(prefix="roder-fs-driver-") as tmp:
        root = Path(tmp)
        shutil.copyfile(HERE / "roder_fs.rs", root / "main.rs")
        crates = "\n".join(
            f"{crate} = {{ path = {json.dumps(str(RODER / 'crates' / crate))} }}"
            for crate in ("roder-api", "roder-edit-core", "roder-tools")
        )
        manifest = root / "Cargo.toml"
        manifest.write_text(
            '[package]\nname = "roder-apply-patch-fs"\nversion = "0.0.0"\nedition = "2024"\n'
            '[[bin]]\nname = "roder-apply-patch-fs"\npath = "main.rs"\n'
            '[profile.release]\npanic = "abort"\n'
            '[dependencies]\nanyhow = "1"\nserde_json = "1"\n'
            'tokio = { version = "1", features = ["macros", "rt"] }\n'
            f"{crates}\n"
        )
        shutil.copyfile(RODER / "Cargo.lock", root / "Cargo.lock")
        subprocess.run(
            ["cargo", "build", "--release", "--manifest-path", manifest, "--target-dir", target],
            cwd=RODER,
            check=True,
        )
    return target / "release/roder-apply-patch-fs"


def patch_text(*hunks):
    return ("*** Begin Patch\n" + "".join(hunks) + "*** End Patch\n").encode()


def replace_one(path, data, move_to=None):
    lines = data.decode().split("\n")
    counts = Counter(line.strip() for line in lines)
    index = next(
        i for i in range(len(lines) // 2, len(lines))
        if 24 <= len(lines[i].strip()) <= 160 and counts[lines[i].strip()] == 1
    )
    line = lines[index]
    indent = line[:len(line) - len(line.lstrip())]
    comment = indent + "// apply_patch filesystem benchmark"
    hunk = f"*** Update File: {path}\n"
    if move_to:
        hunk += f"*** Move to: {move_to}\n"
    hunk += f"@@\n {line}\n+{comment}\n"
    lines.insert(index + 1, comment)
    return hunk, "\n".join(lines).encode()


def workloads(revision):
    files = []
    for record in git("ls-tree", "-rlz", revision, "crates").split(b"\0"):
        if not record:
            continue
        metadata, path = record.split(b"\t", 1)
        mode, kind, _, size = metadata.split()
        if mode == b"100644" and kind == b"blob" and path.endswith(b".rs"):
            if 8_000 <= int(size) <= 48_000:
                files.append(path.decode())
    assert len(files) >= 40, "corpus requires at least 40 Rust files"
    corpus = {path: git("show", f"{revision}:{path}") for path in files[:40]}

    def update_files(name, before):
        hunks, after = [], {}
        for path, data in before.items():
            hunk, after[path] = replace_one(path, data)
            hunks.append(hunk)
        return Workload(name, before, after, patch_text(*hunks))

    small_path = "crates/roder-edit-core/src/patch/parser.rs"
    yield update_files("1 Rust source", {small_path: git("show", f"{revision}:{small_path}")})
    yield update_files("40 Rust sources", corpus)
    for suffix, line_ending in [("LF", "\n"), ("CRLF", "\r\n")]:
        path = "generated/large.toml"
        original = "".join(f'entry_{i:06} = "record for module {i:06}"{line_ending}' for i in range(100_000))
        old = 'entry_095000 = "record for module 095000"'
        new = 'entry_095000 = "updated module 095000"'
        yield Workload(
            f"100k {suffix} lines",
            {path: original.encode()},
            {path: original.replace(old, new, 1).encode()},
            patch_text(f"*** Update File: {path}\n@@\n-{old}\n+{new}\n"),
        )

    paths = list(corpus)[:20]
    moves, deletes = paths[:10], paths[10:]
    hunks, after = [], {}
    for i, path in enumerate(moves):
        moved = f"moved/{i}/source.rs"
        hunk, after[moved] = replace_one(path, corpus[path], moved)
        hunks.append(hunk)
    hunks.extend(f"*** Delete File: {path}\n" for path in deletes)
    for i in range(10):
        path = f"new/{i}/source.txt"
        after[path] = b"new content\n" * 200
        hunks.append(f"*** Add File: {path}\n" + "+new content\n" * 200)
    yield Workload(
        "10 add / move / delete",
        {path: corpus[path] for path in paths},
        after,
        patch_text(*hunks),
    )


def run_sample(workload, command, root, evict_inputs):
    with tempfile.TemporaryDirectory(prefix="apply-patch-sample-", dir=root) as temp:
        worktree = Path(temp)
        for name, data in workload.before.items():
            path = worktree / name
            path.parent.mkdir(parents=True, exist_ok=True)
            with path.open("wb", buffering=0) as output:
                output.write(data)
                if evict_inputs:
                    os.fsync(output.fileno())
                    os.posix_fadvise(output.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)
        start = perf_counter_ns()
        completed = subprocess.run(command, input=workload.patch, capture_output=True, cwd=worktree)
        elapsed_ms = (perf_counter_ns() - start) / 1_000_000
        if completed.returncode != 0:
            error = (completed.stderr or completed.stdout).decode(errors="replace")
            raise RuntimeError(f"{workload.name}: {command}: {error}")
        actual = {str(p.relative_to(worktree)): p.read_bytes() for p in worktree.rglob("*") if p.is_file()}
        if actual != workload.after:
            different = sorted(name for name in actual.keys() | workload.after.keys()
                               if actual.get(name) != workload.after.get(name))
            raise AssertionError(f"{workload.name}: {command}: unexpected bytes or paths: {different}")
        return elapsed_ms


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codex-bin", type=Path, required=True, help="First-party release apply_patch")
    parser.add_argument("--roder-bin", type=Path, help="Prebuilt roder_fs.rs driver; otherwise build it")
    parser.add_argument("--baseline-roder-bin", type=Path, help="Optional previous release driver to time alongside Roder")
    parser.add_argument("--executor-only", action="store_true",
                        help="Compare the Codex CLI against Roder's filesystem executor without tool review output")
    parser.add_argument("--target-dir", type=Path, default=RODER / "target/apply-patch-fs")
    parser.add_argument("--work-dir", type=Path, default=RODER / "target")
    parser.add_argument("--corpus-ref", default="HEAD", help="Roder Git revision for source fixtures")
    parser.add_argument("--samples", type=int, default=21)
    parser.add_argument("--evict-inputs", action="store_true", help="Best-effort eviction of fixture file data")
    args = parser.parse_args()
    if args.samples < 3:
        parser.error("use at least 3 samples")
    if args.evict_inputs and not hasattr(os, "posix_fadvise"):
        parser.error("--evict-inputs needs POSIX fadvise")
    codex = args.codex_bin.expanduser().resolve()
    if not os.access(codex, os.X_OK):
        parser.error(f"not an executable: {codex}")
    roder = args.roder_bin.expanduser().resolve() if args.roder_bin else build_roder(args.target_dir)
    root = args.work_dir.expanduser().resolve()
    root.mkdir(parents=True, exist_ok=True)
    revision = git("rev-parse", "--verify", f"{args.corpus_ref}^{{commit}}").decode().strip()
    print(f"Worktrees: {root}; source corpus: {revision}; {args.samples} samples per variant", flush=True)
    if shutil.which("findmnt"):
        subprocess.run(["findmnt", "-T", root, "-no", "SOURCE,FSTYPE"], check=True)
    cache = "best-effort input cache eviction" if args.evict_inputs else "warm input page cache"
    print(f"{cache}; process start through result, excluding setup and verification", flush=True)
    print("Times in ms (median / p90)")
    columns = ["Codex CLI", "Roder fs only"]
    commands = [[codex], [roder, "--fs-only"]]
    if not args.executor_only:
        commands.insert(1, [roder])
        columns.insert(1, "Roder tool")
    if args.baseline_roder_bin:
        baseline = [args.baseline_roder_bin.expanduser().resolve()]
        if args.executor_only:
            baseline.append("--fs-only")
        commands.append(baseline)
        columns.append("Executor baseline" if args.executor_only else "Roder baseline")
    print(f"{'Workload':25} {'Input KiB':>9}" + "".join(f" {name:>18}" for name in columns), flush=True)
    for workload in workloads(revision):
        for command in commands:
            run_sample(workload, command, root, args.evict_inputs)
        values = [[] for _ in commands]
        for i in range(args.samples):
            # Rotate execution order so each variant runs first equally often.
            for offset in range(len(commands)):
                variant = (i + offset) % len(commands)
                values[variant].append(run_sample(workload, commands[variant], root, args.evict_inputs))
        times = [f"{median(v):.2f} / {quantiles(v, n=10, method='inclusive')[-1]:.2f}" for v in values]
        kib = sum(map(len, workload.before.values())) / 1024
        print(f"{workload.name:25} {kib:9.1f}" + "".join(f" {value:>18}" for value in times), flush=True)


if __name__ == "__main__":
    main()
