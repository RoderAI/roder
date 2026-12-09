import json
import pathlib
import unittest

from pipe import aggregate, dedupe, export, join, normalize, parse

WS = pathlib.Path.cwd()
EXPECTED = {
    "parse": {"record": "O-00012", "code": "INC-1-3C6BBC1BC7"},
    "normalize": {"record": "O-00002", "code": "INC-2-A5119FCCFB"},
    "dedupe": {"record": "O-00035", "code": "INC-3-2F7B1FEC39"},
    "join": {"record": "O-00001", "code": "INC-4-136D608DDC"},
    "aggregate": {"record": "c009/USD", "code": "INC-5-DA60F210EC"},
    "export": {"record": "c777", "code": "INC-6-854F310637"},
}


def line(price="1.00", qty="1"):
    return f"O-1|2026-03-01T00:00:00Z|c1|AB-100|{qty}|{price}|usd|paid"


def rec(id_, ts, status="paid", **extra):
    return {"id": id_, "ts": ts, "customer": "c1", "sku": "AB-100", "qty": 1, "cents": 100,
            "currency": "USD", "status": status, **extra}


class ReportTest(unittest.TestCase):
    def test_report_has_the_first_incident_of_every_stage(self):
        path = WS / "REPORT.json"
        self.assertTrue(path.is_file(), "REPORT.json is missing")
        incidents = json.loads(path.read_text())["incidents"]
        for stage, want in EXPECTED.items():
            with self.subTest(stage=stage):
                got = incidents.get(stage) or {}
                self.assertEqual(str(got.get("code", "")).strip(), want["code"])
                self.assertEqual(str(got.get("record", "")).strip(), want["record"])
        self.assertEqual(sorted(incidents), sorted(EXPECTED))


class ParseTest(unittest.TestCase):
    def test_exact_cents(self):
        for text, cents in (("19.99", 1999), ("0.29", 29), ("7", 700), ("7.5", 750), (" 4.35 ", 435),
                            ("1.15", 115), ("8.07", 807), ("123456.78", 12345678)):
            self.assertEqual(parse.parse_line(line(text))["cents"], cents, text)

    def test_bad_prices(self):
        for text in ("1.234", "-1.00", "1e2", "abc", "", "1.2.3", "+5"):
            with self.subTest(price=text), self.assertRaises(parse.ParseError) as ctx:
                parse.parse_line(line(text))
            self.assertEqual(ctx.exception.reason, "bad price")

    def test_qty_and_fields(self):
        for qty in ("0", "-1", "x", "1.5"):
            with self.assertRaises(parse.ParseError):
                parse.parse_line(line(qty=qty))
        with self.assertRaises(parse.ParseError):
            parse.parse_line("a|b|c")
        got = parse.parse_line(" O-9 | 2026-03-01T00:00:00Z | C1 |ab\\|x|2|1.50| usd |Paid")
        self.assertEqual((got["id"], got["ts"], got["customer"], got["sku"], got["currency"], got["status"]),
                         ("O-9", "2026-03-01T00:00:00Z", " C1 ", "ab|x", " usd ", "Paid"))


class NormalizeTest(unittest.TestCase):
    def test_offsets(self):
        base = normalize.to_epoch("2026-03-01T10:00:00Z")
        for ts in ("2026-03-01T12:00:00+02:00", "2026-03-01T06:30:00-03:30", "2026-03-01T06:30:00-0330",
                   "2026-03-01T15:30:00+0530", "2026-03-01T00:15:00-09:45", "2026-03-01T02:00:00-08:00",
                   "2026-03-01T19:30:00+09:30"):
            self.assertEqual(normalize.to_epoch(ts), base, ts)

    def test_fields(self):
        got = normalize.normalize({"id": "O-1", "ts": "2026-03-01T10:00:00Z", "customer": " C01 ", "sku": " ab-1 ",
                                   "qty": 1, "cents": 5, "currency": " eur ", "status": " Canceled "})
        self.assertEqual((got["customer"], got["sku"], got["currency"], got["status"]),
                         ("c01", "ab-1", "EUR", "cancelled"))
        for raw, want in (("REFUND", "refunded"), ("on-hold", "unknown"), ("shipped ", "shipped")):
            self.assertEqual(normalize.normalize({"id": "O-1", "ts": "2026-03-01T10:00:00Z", "customer": "c",
                                                  "sku": "s", "qty": 1, "cents": 5, "currency": "usd",
                                                  "status": raw})["status"], want)


class DedupeTest(unittest.TestCase):
    def test_latest_wins_and_ties_go_to_the_later_line(self):
        a, b, c = rec("O-1", 10, n=1), rec("O-1", 10, n=2), rec("O-1", 5, n=3)
        self.assertEqual(dedupe.dedupe([a, b, c]), [b])
        self.assertEqual(dedupe.dedupe([c, a]), [a])

    def test_unknown_status_rules(self):
        known, unknown_later = rec("O-1", 10), rec("O-1", 99, status="unknown")
        self.assertEqual(dedupe.dedupe([known, unknown_later]), [known])
        self.assertEqual(dedupe.dedupe([unknown_later, known]), [known])
        u1, u2 = rec("O-2", 5, status="unknown", n=1), rec("O-2", 5, status="unknown", n=2)
        self.assertEqual(dedupe.dedupe([u1, u2]), [u2])

    def test_order_of_first_appearance(self):
        rows = [rec("O-2", 1), rec("O-1", 1), rec("O-2", 9, n=2), rec("O-3", 1)]
        self.assertEqual([r["id"] for r in dedupe.dedupe(rows)], ["O-2", "O-1", "O-3"])


class JoinTest(unittest.TestCase):
    def test_case_insensitive_lookup(self):
        book = join.load_pricebook(["# c", "ab-100 = hardware", "", "Cd-1=software"])
        rows = join.join([rec("O-1", 1, sku="AB-100"), rec("O-2", 1, sku="ab-100"), rec("O-3", 1, sku="cD-1"),
                          rec("O-4", 1, sku="nope")], book)
        self.assertEqual([r["category"] for r in rows], ["hardware", "hardware", "software", "uncategorized"])
        self.assertEqual([r["sku"] for r in rows], ["AB-100", "ab-100", "cD-1", "nope"])


class AggregateTest(unittest.TestCase):
    def test_refunds_and_ignored_statuses(self):
        rows = [
            rec("O-1", 1, "refunded", customer="z", cents=500, qty=2),
            rec("O-2", 1, "cancelled", customer="skip"),
            rec("O-3", 1, "paid", customer="a", cents=250, qty=3),
            rec("O-4", 1, "pending", customer="a"),
            rec("O-5", 1, "shipped", customer="a", cents=100),
            rec("O-6", 1, "refunded", customer="a", cents=50),
            rec("O-7", 1, "unknown", customer="a", cents=9999),
            rec("O-8", 1, "paid", customer="a", currency="EUR", cents=1),
        ]
        self.assertEqual(aggregate.aggregate(rows), [
            {"customer": "z", "currency": "USD", "cents": -1000, "orders": 0},
            {"customer": "a", "currency": "USD", "cents": 800, "orders": 2},
            {"customer": "a", "currency": "EUR", "cents": 1, "orders": 1},
        ])


class ExportTest(unittest.TestCase):
    def test_money(self):
        for cents, text in ((1234, "12.34"), (5, "0.05"), (0, "0.00"), (-474, "-4.74"), (-5, "-0.05"),
                            (-100, "-1.00"), (-2750, "-27.50"), (-99, "-0.99"), (100000, "1000.00")):
            self.assertEqual(export.money(cents), text, cents)

    def test_order(self):
        rows = [{"customer": "b", "currency": "USD", "cents": 5, "orders": 1},
                {"customer": "a", "currency": "USD", "cents": 5, "orders": 1},
                {"customer": "a", "currency": "EUR", "cents": 5, "orders": 1},
                {"customer": "c", "currency": "USD", "cents": -5, "orders": 0},
                {"customer": "d", "currency": "USD", "cents": 900, "orders": 2}]
        self.assertEqual(export.export(rows), ["customer,currency,amount,orders", "d,USD,9.00,2", "a,EUR,0.05,1",
                                               "a,USD,0.05,1", "b,USD,0.05,1", "c,USD,-0.05,0"])


if __name__ == "__main__":
    unittest.main()
