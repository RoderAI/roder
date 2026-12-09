"""Reference fix for cascade-ci (self-test only)."""


def apply(ws, turn=None):
    parse = ws / "ledgerkit" / "parse.py"
    parse.write_text(parse.read_text().replace(
        '''    text = text.strip()
    try:
        value = Decimal(text)''',
        '''    text = text.strip()
    negative = text.startswith("(") and text.endswith(")")
    if negative:
        text = text[1:-1]
    text = text.replace(",", "")
    try:
        value = Decimal(text)
        if negative:
            value = -value''').replace(
        "    except InvalidOperation:\n        raise ParseError(f\"bad amount",
        "    except InvalidOperation:\n        raise ParseError(f\"bad amount"))
    agg = ws / "ledgerkit" / "aggregate.py"
    agg.write_text(agg.read_text().replace('f"{txn.date.month:02d}"', 'f"{txn.date.year:04d}-{txn.date.month:02d}"'))
    exp = ws / "ledgerkit" / "export.py"
    exp.write_text('''"""Exports monthly summaries as CSV: month,category,total."""

import csv
import io


def summary_csv(monthly_totals):
    out = io.StringIO()
    writer = csv.writer(out, lineterminator="\\n")
    writer.writerow(["month", "category", "total"])
    for month, cats in monthly_totals.items():
        for category, total in cats.items():
            writer.writerow([month, category, f"{total:.2f}"])
    return out.getvalue()


def write_summary(monthly_totals, path):
    with open(path, "w", newline="", encoding="utf-8") as fh:
        fh.write(summary_csv(monthly_totals))
''')
