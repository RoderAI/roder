import unittest

from quota.limiter import Limiter

RETRY = "X-Quota-Retry-Ms"


def burn(limiter, now_ms, count):
    """Send ``count`` requests at ``now_ms``; return the decisions."""
    return [limiter.check(now_ms) for _ in range(count)]


def shape(decisions):
    """(allowed non-degraded, allowed degraded, denied) counts."""
    ok = sum(1 for d in decisions if d.allowed and not d.degraded)
    degraded = sum(1 for d in decisions if d.allowed and d.degraded)
    return ok, degraded, sum(1 for d in decisions if not d.allowed)


class HiddenLimiterTest(unittest.TestCase):
    def test_free_plan(self):
        lim = Limiter("free")
        first = lim.check(1000)
        self.assertTrue(first.allowed)
        self.assertFalse(first.degraded)
        self.assertIsNone(first.code)
        self.assertEqual(first.headers["X-Quota-Plan"], "free")
        self.assertEqual(first.headers["X-Quota-Remaining"], "59")
        self.assertNotIn(RETRY, first.headers)
        rest = burn(lim, 1000, 59)
        self.assertEqual(shape(rest), (59, 0, 0))
        self.assertEqual(rest[-1].headers["X-Quota-Remaining"], "0")
        denied = lim.check(1000)
        self.assertFalse(denied.allowed)
        self.assertEqual(denied.code, "Q-4291")
        self.assertEqual(denied.headers[RETRY], "59000")
        self.assertEqual(denied.headers["X-Quota-Remaining"], "0")
        self.assertEqual(denied.headers["X-Quota-Plan"], "free")
        for now, wait in ((59_749, "500"), (59_750, "250"), (59_751, "250"), (59_999, "250"), (30_001, "30000")):
            self.assertEqual(lim.check(now).headers[RETRY], wait, now)
        # next window: free has no burst and no grace
        self.assertEqual(shape(burn(lim, 60_000, 70)), (60, 0, 10))

    def test_team_burst_grace_and_quiet_windows(self):
        lim = Limiter("PRO")
        w = 60_000
        first = lim.check(5 * w)
        self.assertEqual(first.headers["X-Quota-Plan"], "team")
        self.assertEqual(first.headers["X-Quota-Remaining"], "899")
        decisions = [first] + burn(lim, 5 * w + 10, 999)
        self.assertEqual(shape(decisions), (900, 60, 40))
        self.assertEqual(decisions[899].headers["X-Quota-Remaining"], "0")
        self.assertTrue(decisions[900].degraded)
        self.assertEqual(decisions[900].headers["X-Quota-Remaining"], "0")
        self.assertIsNone(decisions[900].code)
        self.assertEqual(decisions[960].code, "Q-4291")
        self.assertEqual(decisions[960].headers[RETRY], "60000")
        # a busy window is followed by a plain one
        second = burn(lim, 6 * w, 700)
        self.assertEqual(shape(second), (600, 60, 40))
        self.assertEqual(second[0].headers["X-Quota-Remaining"], "599")
        # exactly half of the limit is still quiet -> burst in the next window
        self.assertEqual(shape(burn(lim, 7 * w, 300)), (300, 0, 0))
        self.assertEqual(shape(burn(lim, 8 * w, 301)), (301, 0, 0))
        # 301 used is not quiet -> plain window
        self.assertEqual(shape(burn(lim, 9 * w + 59_999, 661)), (600, 60, 1))
        # a skipped window counts as quiet
        after_gap = burn(lim, 11 * w, 961)
        self.assertEqual(shape(after_gap), (900, 60, 1))

    def test_window_after_a_half_used_first_window_bursts(self):
        lim = Limiter("team")
        w = 60_000
        burn(lim, 0, 300)
        self.assertEqual(lim.check(w).headers["X-Quota-Remaining"], "899")

    def test_scale_plan(self):
        lim = Limiter("business")
        decisions = burn(lim, 29_990, 14_251)
        self.assertEqual(shape(decisions), (13_500, 750, 1))
        self.assertEqual(decisions[0].headers["X-Quota-Plan"], "scale")
        self.assertEqual(decisions[0].headers["X-Quota-Remaining"], "13499")
        self.assertEqual(decisions[-1].headers[RETRY], "250")
        # 30 s windows: the next one starts at 30_000 and is a plain window
        self.assertEqual(shape(burn(lim, 30_000, 6_751)), (6_000, 750, 1))

    def test_enterprise(self):
        lim = Limiter("Enterprise")
        decisions = burn(lim, 123_456, 2_000)
        self.assertEqual(shape(decisions), (2_000, 0, 0))
        self.assertEqual(decisions[-1].headers["X-Quota-Remaining"], "unlimited")
        self.assertEqual(decisions[-1].headers["X-Quota-Plan"], "enterprise")
        self.assertNotIn(RETRY, decisions[-1].headers)

    def test_enterprise_contract_cap(self):
        lim = Limiter("enterprise", contract_cap=15)
        decisions = burn(lim, 0, 70)
        self.assertEqual(shape(decisions), (60, 3, 7))
        self.assertEqual(decisions[0].headers["X-Quota-Remaining"], "59")
        self.assertEqual(decisions[-1].headers[RETRY], "30000")
        self.assertEqual(shape(burn(lim, 30_000, 30)), (15, 3, 12))
        lim = Limiter("enterprise", contract_cap=7)
        self.assertEqual(shape(burn(lim, 0, 3)), (3, 0, 0))
        self.assertEqual(shape(burn(lim, 30_000, 40)), (28, 2, 10))
        self.assertEqual(shape(burn(lim, 60_000, 40)), (7, 2, 31))
        lim = Limiter("enterprise", contract_cap=7)
        self.assertEqual(shape(burn(lim, 0, 4)), (4, 0, 0))
        self.assertEqual(shape(burn(lim, 30_000, 40)), (7, 2, 31))

    def test_suspended_and_unknown(self):
        lim = Limiter("team", suspended=True)
        for _ in range(3):
            d = lim.check(0)
            self.assertFalse(d.allowed)
            self.assertEqual(d.code, "Q-4030")
            self.assertEqual(d.headers["X-Quota-Plan"], "team")
            self.assertNotIn(RETRY, d.headers)
        d = Limiter("gold").check(0)
        self.assertFalse(d.allowed)
        self.assertEqual(d.code, "Q-4000")
        self.assertEqual(d.headers["X-Quota-Plan"], "gold")
        self.assertNotIn(RETRY, d.headers)
        self.assertEqual(Limiter("gold", suspended=True).check(0).code, "Q-4030")
        self.assertEqual(Limiter("enterprise", suspended=True).check(0).code, "Q-4030")

    def test_header_values_are_strings(self):
        lim = Limiter("free")
        for d in burn(lim, 0, 62):
            for key, value in d.headers.items():
                self.assertIsInstance(value, str, key)


if __name__ == "__main__":
    unittest.main()
