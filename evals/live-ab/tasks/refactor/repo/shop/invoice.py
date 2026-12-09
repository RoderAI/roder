"""Invoices built from carts."""

from shop.cart import Cart


def format_cents(value):
    negative = value < 0
    dollars, cents = divmod(abs(value), 100)
    text = "${:,}.{:02d}".format(dollars, cents)
    return "-" + text if negative else text


class Invoice:
    TAX_RATE_PERCENT = 20

    def __init__(self, number, cart: Cart, discount_cents=0):
        self.number = number
        self.cart = cart
        self.discount_cents = discount_cents

    def subtotal_cents(self):
        return self.cart.total_cents() - self.discount_cents

    def tax_cents(self):
        return round(self.subtotal_cents() * self.TAX_RATE_PERCENT / 100)

    def render(self):
        return "\n".join(
            [
                f"Invoice {self.number}",
                f"Subtotal: {format_cents(self.subtotal_cents())}",
                f"Discount: {format_cents(-self.discount_cents)}",
                f"Tax: {format_cents(self.tax_cents())}",
                f"Total: {format_cents(self.subtotal_cents() + self.tax_cents())}",
            ]
        )
