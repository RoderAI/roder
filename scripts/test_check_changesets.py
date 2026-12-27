#!/usr/bin/env python3
"""Tests for the breaking-bump rule in check-changesets.py."""

import importlib.util
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location(
    "check_changesets", Path(__file__).with_name("check-changesets.py")
)
check_changesets = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check_changesets)

DEPENDENCIES = {"core": set(), "tools": {"core"}, "cli": {"core", "tools"}}


class MissingDependentsTest(unittest.TestCase):
    def missing(self, **bumps: str) -> dict[str, list[str]]:
        pending = {name: {bump} for name, bump in bumps.items()}
        return check_changesets.missing_dependents(pending, DEPENDENCIES)

    def test_breaking_bump_needs_every_direct_dependent(self) -> None:
        self.assertEqual(self.missing(core="major"), {"tools": ["core"], "cli": ["core"]})
        self.assertEqual(self.missing(core="major", tools="patch"), {"cli": ["core"]})
        self.assertEqual(self.missing(core="major", tools="patch", cli="patch"), {})

    def test_compatible_bumps_need_nothing(self) -> None:
        self.assertEqual(self.missing(core="minor", tools="patch"), {})

    def test_workspace_dependencies_are_read(self) -> None:
        dependencies = check_changesets.load_dependencies(check_changesets.load_package_dirs())
        self.assertIn("roder-api", dependencies["roder-core"])
        self.assertIn("roder-core", dependencies["roder"])


if __name__ == "__main__":
    unittest.main()
