"""vspec: version strings and constraints of the internal package registry.

The behaviour is specified in docs/SPEC.md. Not implemented yet.
"""

__all__ = ["InvalidVersion", "InvalidConstraint", "Version", "parse", "compare", "satisfies",
           "max_satisfying", "sort_versions"]


class InvalidVersion(ValueError):
    pass


class InvalidConstraint(ValueError):
    pass


class Version:
    """A parsed version: major, minor, patch, pre, build, text (see SPEC 1)."""


def parse(text):
    raise NotImplementedError


def compare(a, b):
    raise NotImplementedError


def sort_versions(versions):
    raise NotImplementedError


def satisfies(version, constraint, include_prerelease=False):
    raise NotImplementedError


def max_satisfying(versions, constraint, include_prerelease=False):
    raise NotImplementedError
