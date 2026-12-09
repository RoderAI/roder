"""Request limiter of the quota service (design notes v3)."""

from fractions import Fraction
import math

from quota.plans import UnknownPlan, resolve_plan

# plan: (limit per window, window ms, burst factor, grace share)
PLANS = {
    "free": (60, 60_000, Fraction(1), Fraction(0)),
    "team": (600, 60_000, Fraction(3, 2), Fraction(1, 10)),
    "scale": (6000, 30_000, Fraction(9, 4), Fraction(1, 8)),
    "enterprise": (None, 30_000, Fraction(4), Fraction(1, 5)),
}
OVER_QUOTA, SUSPENDED, UNKNOWN_PLAN = "Q-4291", "Q-4030", "Q-4000"
RETRY_STEP_MS = 250


class Decision:
    def __init__(self, allowed, degraded=False, code=None, headers=None):
        self.allowed, self.degraded, self.code = allowed, degraded, code
        self.headers = headers or {}

    def __repr__(self):
        return f"Decision(allowed={self.allowed}, degraded={self.degraded}, code={self.code!r}, headers={self.headers!r})"


class Limiter:
    def __init__(self, plan, contract_cap=None, suspended=False):
        self.given = plan
        try:
            self.plan = resolve_plan(plan)
        except UnknownPlan:
            self.plan = None
        self.contract_cap = contract_cap
        self.suspended = suspended
        self._index = None
        self._used = 0
        self._previous = 0

    def check(self, now_ms):
        if self.suspended:
            return Decision(False, code=SUSPENDED, headers={"X-Quota-Plan": self.plan or str(self.given)})
        if self.plan is None:
            return Decision(False, code=UNKNOWN_PLAN, headers={"X-Quota-Plan": str(self.given)})
        limit, window, burst, grace = PLANS[self.plan]
        headers = {"X-Quota-Plan": self.plan}
        if self.plan == "enterprise":
            limit = self.contract_cap
        if limit is None:
            headers["X-Quota-Remaining"] = "unlimited"
            return Decision(True, headers=headers)
        index = now_ms // window
        if index != self._index:
            self._previous = self._used if self._index is not None and index == self._index + 1 else 0
            self._index, self._used = index, 0
        allowance = math.floor(limit * burst) if 2 * self._previous <= limit else limit
        extra = math.ceil(limit * grace)
        if self._used < allowance + extra:
            degraded = self._used >= allowance
            self._used += 1
            headers["X-Quota-Remaining"] = str(max(0, allowance - self._used))
            return Decision(True, degraded=degraded, headers=headers)
        wait = (index + 1) * window - now_ms
        headers["X-Quota-Remaining"] = "0"
        headers["X-Quota-Retry-Ms"] = str(-(-wait // RETRY_STEP_MS) * RETRY_STEP_MS)
        return Decision(False, code=OVER_QUOTA, headers=headers)
