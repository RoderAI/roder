"""Stage 6: render the aggregate as CSV lines."""

HEADER = "customer,currency,amount,orders"


def money(cents):
    """Cents as a decimal string with two places: 1234 -> "12.34"."""
    sign = "-" if cents < 0 else ""
    return f"{sign}{abs(cents) // 100}.{abs(cents) % 100:02d}"


def export(rows):
    ordered = sorted(rows, key=lambda r: (-r["cents"], r["customer"], r["currency"]))
    lines = [HEADER]
    for row in ordered:
        lines.append(f'{row["customer"]},{row["currency"]},{money(row["cents"])},{row["orders"]}')
    return lines
