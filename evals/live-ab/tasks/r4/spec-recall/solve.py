"""Reference solution for spec-recall (self-test only), turn by turn."""

import importlib.util
import pathlib
import re
import shutil

HERE = pathlib.Path(__file__).resolve().parent


def _migrate(ws):
    spec = importlib.util.spec_from_file_location("sr_gen", HERE / "gen.py")
    gen = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(gen)
    migration = gen.migration_gen()
    for m in migration.spec(gen.MODULES):
        m = dict(m, shape="migrated")
        (ws / "metrics" / "collectors" / f"{m['module']}.py").write_text(migration.render_legacy(m))
    reg = ws / "metrics" / "registry.py"
    text = reg.read_text()
    text = re.sub(r"\n# Free-form unit strings.*?\n\n\ndef all_collectors", "\n\ndef all_collectors", text, flags=re.S)
    reg.write_text(text.replace("import warnings\n", ""))


def apply(ws, turn=None):
    shutil.copytree(HERE / "solution_t1", ws, dirs_exist_ok=True, ignore=shutil.ignore_patterns("__pycache__"))
    if turn == 1:
        return
    _migrate(ws)
    if turn == 2:
        return
    shutil.copytree(HERE / "solution_t3", ws, dirs_exist_ok=True, ignore=shutil.ignore_patterns("__pycache__"))
