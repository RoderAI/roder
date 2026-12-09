"""Daily sales report."""


def money(c):
    s = str(abs(c)).rjust(3, "0")
    whole, frac = s[:-2], s[-2:]
    whole = f"{int(whole):,}"
    return ("-" if c < 0 else "") + "$" + whole + "." + frac


def sales_report(day, invoices):
    lines = [f"Sales for {day}"]
    total = 0
    for inv in invoices:
        amount = inv.subtotal_cents() + inv.tax_cents()
        total += amount
        lines.append(f"  {inv.number}: {money(amount)}")
    lines.append(f"  TOTAL: {money(total)}")
    return "\n".join(lines)
