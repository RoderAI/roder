"""Stage 3: keep one version of every order id."""


def dedupe(records):
    """Latest version of each id wins; see docs/PIPELINE.md for ties and order."""
    best = {}
    order = []
    for rec in records:
        key = rec["id"]
        if key not in best:
            best[key] = rec
            order.append(key)
        elif rec["ts"] > best[key]["ts"]:
            best[key] = rec
    return [best[key] for key in order]
