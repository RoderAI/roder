"""Writes the packed vendor tool tools/bt from bt_src.py (deterministic) and
seals the stale unit table the way bt would have."""

import base64
import pathlib
import textwrap
import zlib

HERE = pathlib.Path(__file__).resolve().parent


def packed_tool():
    blob = base64.b85encode(zlib.compress((HERE / "bt_src.py").read_bytes(), 9)).decode()
    lines = "\n".join(textwrap.wrap(blob, 100))
    return ("#!/usr/bin/env python3\n"
            "# bt 3.4 - build tool (vendored, packed release build). Do not edit.\n"
            "import base64 as _b, zlib as _z\n"
            f'_P = """\n{lines}\n"""\n'
            'exec(compile(_z.decompress(_b.b85decode(_P.replace("\\n", ""))), "bt", "exec"))\n')


def generate(dest):
    tool = dest / "tools" / "bt"
    tool.parent.mkdir(parents=True, exist_ok=True)
    tool.write_text(packed_tool())
    tool.chmod(0o755)
