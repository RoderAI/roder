"""Generates the spec-recall fixture: the metrics package of
r4/tight-migration with all 90 collector modules (the turn-2 workload)
next to the hand-written quota package."""

import importlib.util
import pathlib
import shutil

HERE = pathlib.Path(__file__).resolve().parent
MIGRATION = HERE.parent / "tight-migration"
MODULES = None  # all 90; an int takes the first N


def migration_gen():
    spec = importlib.util.spec_from_file_location("sr_migration_gen", MIGRATION / "gen.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def generate(dest):
    shutil.copytree(MIGRATION / "repo" / "metrics", dest / "metrics",
                    ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
    migration_gen().generate(dest, MODULES)
