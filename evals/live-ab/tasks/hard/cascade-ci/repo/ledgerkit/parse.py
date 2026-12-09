"""Parses statement export rows: date, description, amount, category.

Amounts come from several banks' exports: "12.50", "-12.50", "1,234.50"
(thousands separators) and accounting negatives such as "(12.50)" or
"(1,234.50)". The result is a Decimal with two places.
"""

import csv
import datetime
from dataclasses import dataclass
from decimal import Decimal, InvalidOperation


class ParseError(ValueError):
    pass


@dataclass(frozen=True)
class Txn:
    date: datetime.date
    description: str
    amount: Decimal
    category: str


def parse_amount(text):
    text = text.strip()
    try:
        value = Decimal(text)
    except InvalidOperation:
        raise ParseError(f"bad amount {text!r}") from None
    return value.quantize(Decimal("0.01"))


def parse_date(text):
    try:
        return datetime.date.fromisoformat(text.strip())
    except ValueError:
        raise ParseError(f"bad date {text!r}") from None


def parse_row(row):
    return Txn(
        date=parse_date(row["date"]),
        description=row["description"].strip(),
        amount=parse_amount(row["amount"]),
        category=(row.get("category") or "uncategorized").strip().lower() or "uncategorized",
    )


def read_statement(path):
    with open(path, newline="", encoding="utf-8") as fh:
        return [parse_row(row) for row in csv.DictReader(fh)]
