"""Plan names of the quota service."""


class UnknownPlan(ValueError):
    def __init__(self, name):
        super().__init__(f"unknown plan {name!r}")
        self.name = name


def resolve_plan(name):
    """Return the canonical plan name for ``name``."""
    raise NotImplementedError
