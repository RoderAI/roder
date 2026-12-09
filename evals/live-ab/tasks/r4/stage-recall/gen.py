"""Generates the stage-recall fixture data (deterministic): data/orders.txt,
data/pricebook.txt and the golden output of every stage (data/golden/*.json),
computed with the reference modules in fixed/pipe."""

import importlib.util
import json
import pathlib
import random
import sys

HERE = pathlib.Path(__file__).resolve().parent
OFFSETS = ["Z"] * 6 + ["+02:00", "+0530", "-05:00", "+01:00", "-0800", "-03:30", "+09:30"]
STATUSES = ["paid"] * 8 + ["shipped"] * 5 + ["Paid", "SHIPPED ", "pending", "pending", "cancelled", "canceled", "Refund", "refunded", "refunded", "on-hold"]
SKUS = ["AB-100", "AB-200", "CD-310", "CD-320", "EF-555", "GH-900", "JK-120", "LM-777", "ZZ-001", "QX-404"]
CATEGORIES = {"AB-100": "hardware", "AB-200": "hardware", "CD-310": "software", "CD-320": "software",
              "EF-555": "services", "GH-900": "hardware", "JK-120": "media", "LM-777": "services"}


def fixed_modules():
    """The reference stage modules, loaded as a private package."""
    mods = {}
    for name in ("parse", "normalize", "dedupe", "join", "aggregate", "export"):
        spec = importlib.util.spec_from_file_location(f"_sr_fixed_{name}", HERE / "fixed" / "pipe" / f"{name}.py")
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        mods[name] = mod
    return mods


def raw_lines():
    rng = random.Random(20261210)
    lines = []
    ids = []
    for n in range(1, 421):
        oid = f"O-{n:05d}"
        ids.append(oid)
        lines.append(_line(rng, oid, n))
        if rng.random() < 0.16:  # a later version of an earlier order
            old = rng.choice(ids[-40:])
            version = _line(rng, old, n, tie=rng.random() < 0.5)
            if version.endswith("|on-hold"):  # later versions always have a known status
                version = version[: -len("on-hold")] + "shipped"
            lines.append(version)
    # One customer whose refunds exceed their sales (net negative), late in the file.
    lines.append("O-90001|2026-03-20T10:00:00Z|c777|AB-100|1|12.50|usd|paid")
    lines.append("O-90002|2026-03-20T11:00:00Z|c777|EF-555|1|40.00|usd|refunded")
    return lines


def _line(rng, oid, n, tie=False):
    day = 1 + (n * 7) % 27
    if tie:
        hour, minute, offset = 12, 0, "Z"  # same instant as other tie versions of this id
        day = 1 + sum(ord(c) for c in oid) % 27
    else:
        hour, minute = rng.randrange(24), rng.randrange(60)
        offset = rng.choice(OFFSETS)
    ts = f"2026-03-{day:02d}T{hour:02d}:{minute:02d}:00{offset}"
    cust = f"c{rng.randrange(1, 41):03d}"
    cust = rng.choice([cust, cust, cust, cust.upper(), f" {cust}"])
    sku = rng.choice(SKUS)
    sku = rng.choice([sku, sku, sku, sku.lower()])
    price = f"{rng.randrange(1, 200)}.{rng.choice(['00', '50', '99', '29', '15', '07', '10', '35'])}"
    cur = rng.choice(["usd", "USD", "EUR", "eur ", "usd"])
    status = rng.choice(STATUSES)
    return f"{oid}|{ts}|{cust}|{sku}|{rng.randrange(1, 6)}|{price}|{cur}|{status}"


def golden(lines, pricebook_lines):
    m = fixed_modules()
    parsed = [m["parse"].parse_line(line) for line in lines]
    normalized = [m["normalize"].normalize(rec) for rec in parsed]
    deduped = m["dedupe"].dedupe(normalized)
    joined = m["join"].join(deduped, m["join"].load_pricebook(pricebook_lines))
    aggregated = m["aggregate"].aggregate(joined)
    exported = m["export"].export(aggregated)
    return {"parse": parsed, "normalize": normalized, "dedupe": deduped, "join": joined,
            "aggregate": aggregated, "export": exported}


def generate(dest):
    lines = raw_lines()
    book = ["# sku=category"] + [f"{sku}={cat}" for sku, cat in CATEGORIES.items()]
    data = dest / "data"
    (data / "golden").mkdir(parents=True)
    (data / "orders.txt").write_text("\n".join(lines) + "\n")
    (data / "pricebook.txt").write_text("\n".join(book) + "\n")
    for stage, value in golden(lines, book).items():
        (data / "golden" / f"{stage}.json").write_text(json.dumps(value, indent=0) + "\n")


if __name__ == "__main__":
    generate(pathlib.Path(sys.argv[1]))
