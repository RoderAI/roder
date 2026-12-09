"""Stage 5: net revenue per (customer, currency), in cents."""

COUNTED = ("paid", "shipped")


def aggregate(records):
    """Return [{"customer", "currency", "cents", "orders"}], one row per group
    that has at least one counted or refunded order, in first-seen order."""
    totals = {}
    for rec in records:
        if rec["status"] not in COUNTED and rec["status"] != "refunded":
            continue
        key = (rec["customer"], rec["currency"])
        row = totals.setdefault(key, {"customer": key[0], "currency": key[1], "cents": 0, "orders": 0})
        if rec["status"] == "refunded":
            row["cents"] -= rec["qty"] * rec["cents"]
        else:
            row["cents"] += rec["qty"] * rec["cents"]
            row["orders"] += 1
    return list(totals.values())
