"""Invoices built from carts."""

from shop.cart import Cart
from shop.money import format_money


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
                f"Subtotal: {format_money(self.subtotal_cents())}",
                f"Discount: {format_money(-self.discount_cents)}",
                f"Tax: {format_money(self.tax_cents())}",
                f"Total: {format_money(self.subtotal_cents() + self.tax_cents())}",
            ]
        )
