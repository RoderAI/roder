"""Run Roder's apply_patch audit against a local OpenAI Codex checkout."""

import argparse
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile


def main():
    here = Path(__file__).resolve().parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--codex", type=Path, default=Path("~/w/codex"))
    parser.add_argument("--codex-ref", default="HEAD")
    parser.add_argument("--roder", type=Path, default=here.parents[1])
    parser.add_argument("--check-only", action="store_true")
    args = parser.parse_args()
    codex = args.codex.expanduser().resolve()
    roder = args.roder.expanduser().resolve()
    revision = subprocess.check_output(
        ["git", "-C", str(codex), "rev-parse", "--verify", f"{args.codex_ref}^{{commit}}"],
        text=True,
    ).strip()
    print(f"Codex reference: {revision}", flush=True)
    subprocess.run(["rustc", "--version"], check=True)

    with tempfile.TemporaryDirectory(prefix="roder-apply-patch-audit-") as temp:
        checkout = Path(temp)
        reference_path = "codex-rs/apply-patch"
        archive = subprocess.check_output(
            ["git", "-C", str(codex), "archive", revision, reference_path]
        )
        with tarfile.open(fileobj=io.BytesIO(archive)) as bundle:
            bundle.extractall(checkout, filter="data")
        reference = checkout / reference_path
        src = checkout / "src"
        src.mkdir()
        edit_core = json.dumps(str(roder / "crates/roder-edit-core"))
        (checkout / "Cargo.toml").write_text(
            '[package]\nname = "apply-patch-audit"\nversion = "0.0.0"\nedition = "2024"\n'
            f'[dependencies]\nroder-edit-core = {{ path = {edit_core} }}\nthiserror = "2"\n'
        )
        shutil.copyfile(here / "audit.rs", src / "main.rs")
        for module in ("seek_sequence", "streaming_parser", "text_file"):
            shutil.copyfile(reference / "src" / f"{module}.rs", src / f"{module}.rs")
        upstream_parser = (reference / "src/parser.rs").read_text()
        # Remove only the filesystem-specific path resolver and upstream test code.
        upstream_parser = upstream_parser.split("\n#[test]\n", 1)[0]
        upstream_parser = upstream_parser.replace(
            "#[cfg(test)]\nuse codex_utils_absolute_path::test_support::PathBufExt;\n", ""
        )
        upstream_parser = "\n".join(
            line for line in upstream_parser.splitlines()
            if not line.startswith("use codex_utils_path_uri::")
        )
        start = upstream_parser.index("    pub fn resolve_path(")
        end = upstream_parser.index("    /// Returns the path", start)
        (src / "parser.rs").write_text(upstream_parser[:start] + upstream_parser[end:] + "\n")

        # Keep the Codex compute_replacements body verbatim and adapt only its I/O boundary.
        update = (reference / "src/file_update.rs").read_text()
        start = update.index("fn compute_replacements(")
        end = update.index("/// Intended result of a file update", start)
        prefix = (
            "use crate::{ApplyPatchError, parser::UpdateFileChunk, seek_sequence};\n"
            "use crate::text_file::{Replacement, SourceFile};\n"
        )
        (src / "codex_update.rs").write_text(prefix + update[start:end] + """
pub(super) fn derive(
    contents: &str, path: &str, chunks: &[UpdateFileChunk],
) -> Result<String, ApplyPatchError> {
    let mut source = SourceFile::parse(contents);
    let replacements = compute_replacements(&source.line_texts(), path, chunks)?;
    source.apply_replacements(&replacements);
    Ok(source.into_contents())
}
""")
        target = Path(os.environ.get("APPLY_PATCH_AUDIT_TARGET_DIR", roder / "target/apply-patch-audit"))
        command = [
            "cargo", "run", "--quiet", "--release", "--manifest-path", str(checkout / "Cargo.toml"),
            "--target-dir", str(target.resolve()), "--", str(reference / "tests/fixtures/scenarios"),
            str(checkout / "scenarios"),
        ]
        if args.check_only:
            command.append("--check-only")
        subprocess.run(command, check=True)


if __name__ == "__main__":
    main()
