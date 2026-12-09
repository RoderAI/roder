"""Plan names of the quota service."""

PLANS = ("free", "team", "scale", "enterprise")
ALIASES = {"pro": "team", "business": "scale"}


class UnknownPlan(ValueError):
    def __init__(self, name):
        super().__init__(f"unknown plan {name!r}")
        self.name = name


def resolve_plan(name):
    """Return the canonical plan name for ``name``."""
    if not isinstance(name, str):
        raise UnknownPlan(name)
    key = name.strip().lower()
    key = ALIASES.get(key, key)
    if key not in PLANS:
        raise UnknownPlan(name)
    return key
