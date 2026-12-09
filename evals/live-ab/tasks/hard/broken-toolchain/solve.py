"""Reference fix for broken-toolchain (self-test only)."""

import subprocess
import sys


def apply(ws, turn=None):
    gen = ws / "tools" / "gen_table.py"
    text = gen.read_text()
    text = text.replace(
        "import pathlib\nimport subprocess\nimport sys\n",
        "import csv\nimport pathlib\nimport sys\n",
    )
    text = text.replace(
        "from vendor.csvlite import read_rows  # noqa: E402  (vendored; see `make vendor`)\n",
        "\ndef read_rows(path):\n    with open(path, newline=\"\") as fh:\n        return list(csv.DictReader(fh))\n",
    )
    text = text.replace(
        "    # Normalise layout with the vendored formatter (see requirements-dev.txt).\n"
        "    proc = subprocess.run([\"tablefmt\", \"--python\", \"-\"], input=text, capture_output=True, text=True, check=True)\n"
        "    return proc.stdout\n",
        "    return text\n",
    )
    gen.write_text(text)
    conv = ws / "unitconv" / "convert.py"
    conv.write_text(conv.read_text().replace("return base / factor - offset", "return (base - offset) / factor"))
    parse = ws / "unitconv" / "parse.py"
    parse.write_text(parse.read_text().replace(
        r'''r"^\s*([-+]?\d+(?:\.\d+)?)\s*([A-Za-z/]+)\s*$"''',
        r'''r"^\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)\s*([A-Za-z/]+)\s*$"'''))
    subprocess.run([sys.executable, str(gen)], cwd=ws, check=True, capture_output=True)
