"""Daily sales report."""

from shop.money import format_money


def sales_report(day, invoices):
    lines = [f"Sales for {day}"]
    total = 0
    for inv in invoices:
        amount = inv.subtotal_cents() + inv.tax_cents()
        total += amount
        lines.append(f"  {inv.number}: {format_money(amount)}")
    lines.append(f"  TOTAL: {format_money(total)}")
    return "\n".join(lines)
