"""Reorder planning."""


def reorder_quantity(on_hand, daily_demand, lead_time_days, safety_stock=0):
    """Units to order now so stock covers demand over the lead time.

    target = daily_demand * lead_time_days + safety_stock
    order  = target - on_hand, never negative
    """
    target = daily_demand * lead_time_days + safety_stock
    return max(0, target - on_hand)


def days_of_cover(on_hand, daily_demand):
    """Whole days the current stock lasts; None when there is no demand."""
    if daily_demand == 0:
        return None
    return on_hand // daily_demand
