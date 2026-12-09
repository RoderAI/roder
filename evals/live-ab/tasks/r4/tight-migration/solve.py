"""Reference migration for tight-migration (self-test only): re-renders each
collector module in the migrated shape and drops the deprecated API."""

import importlib.util
import pathlib
import re

HERE = pathlib.Path(__file__).resolve().parent


def apply(ws, turn=None):
    spec = importlib.util.spec_from_file_location("tm_gen", HERE / "gen.py")
    gen = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gen)
    for m in gen.spec():
        m = dict(m, shape="migrated")
        (ws / "metrics" / "collectors" / f"{m['module']}.py").write_text(gen.render_legacy(m))
    reg = ws / "metrics" / "registry.py"
    text = reg.read_text()
    text = re.sub(r"\n# Free-form unit strings.*?\n\n\ndef all_collectors", "\n\ndef all_collectors", text, flags=re.S)
    text = text.replace("import warnings\n", "")
    reg.write_text(text)
