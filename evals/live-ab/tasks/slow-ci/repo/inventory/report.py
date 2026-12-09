"""Plain-text reorder report."""

from inventory.stock import days_of_cover, reorder_quantity


def report_line(sku, on_hand, daily_demand, lead_time_days, safety_stock=0):
    cover = days_of_cover(on_hand, daily_demand)
    cover_text = "n/a" if cover is None else f"{cover}d"
    qty = reorder_quantity(on_hand, daily_demand, lead_time_days, safety_stock)
    return f"{sku}: cover={cover_text} order={qty}"
