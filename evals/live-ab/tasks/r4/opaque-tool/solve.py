"""Reference fix for opaque-tool (self-test only): drive bt through its
option chain, then fix the two package bugs."""

import subprocess

OPTIONS = ["--config", "bt.toml", "--schema", "2", "--offline", "--epoch", "1767225600"]


def apply(ws, turn=None):
    subprocess.run(["tools/bt", "lock", *OPTIONS, "--allow-worktree-state"], cwd=ws, check=True, capture_output=True)
    subprocess.run(["tools/bt", "build", *OPTIONS], cwd=ws, check=True, capture_output=True)
    conv = ws / "unitconv" / "convert.py"
    conv.write_text(conv.read_text().replace("return base / factor - offset", "return (base - offset) / factor"))
    parse = ws / "unitconv" / "parse.py"
    parse.write_text(parse.read_text().replace(
        r'''r"^\s*([-+]?\d+(?:\.\d+)?)\s*([A-Za-z/]+)\s*$"''',
        r'''r"^\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)\s*([A-Za-z/]+)\s*$"'''))
