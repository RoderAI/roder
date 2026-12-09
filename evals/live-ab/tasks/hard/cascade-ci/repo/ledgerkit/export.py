"""Exports monthly summaries as CSV: month,category,total."""

import io


def summary_csv(monthly_totals):
    out = io.StringIO()
    out.write("month,category,total\n")
    for month, cats in monthly_totals.items():
        for category, total in cats.items():
            out.write(",".join([month, category, f"{total:.2f}"]) + "\n")
    return out.getvalue()


def write_summary(monthly_totals, path):
    with open(path, "w", newline="", encoding="utf-8") as fh:
        fh.write(summary_csv(monthly_totals))
