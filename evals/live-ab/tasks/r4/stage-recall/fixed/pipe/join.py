"""Stage 4: attach the price-book category to every record."""

UNCATEGORIZED = "uncategorized"


def load_pricebook(lines):
    """Lines of "SKU=category"; blank lines and "#" comments are skipped."""
    book = {}
    for line in lines:
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        sku, _, category = line.partition("=")
        book[sku.strip().upper()] = category.strip()
    return book


def join(records, pricebook):
    out = []
    for rec in records:
        row = dict(rec)
        row["category"] = pricebook.get(rec["sku"].strip().upper(), UNCATEGORIZED)
        out.append(row)
    return out
