"""Reference solution for stage-recall (self-test only): the fixed stage
modules plus the post-mortem report."""

import json
import pathlib
import shutil

HERE = pathlib.Path(__file__).resolve().parent
REPORT = {
    "parse": {"record": "O-00012", "code": "INC-1-3C6BBC1BC7"},
    "normalize": {"record": "O-00002", "code": "INC-2-A5119FCCFB"},
    "dedupe": {"record": "O-00035", "code": "INC-3-2F7B1FEC39"},
    "join": {"record": "O-00001", "code": "INC-4-136D608DDC"},
    "aggregate": {"record": "c009/USD", "code": "INC-5-DA60F210EC"},
    "export": {"record": "c777", "code": "INC-6-854F310637"},
}


def apply(ws, turn=None):
    shutil.copytree(HERE / "fixed" / "pipe", ws / "pipe", dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns("__pycache__"))
    (ws / "REPORT.json").write_text(json.dumps({"incidents": REPORT}, indent=1) + "\n")
