"""Rate tables: USD per unit of each currency, loaded lazily per currency.

Today's table (v2) is used only when its sha256 matches the manifest;
otherwise the loader falls back to yesterday's table (v1).
"""

import hashlib
import json
from decimal import Decimal


def file_digest(path):
    """sha256 hex digest of a rate table file, as recorded in the manifest."""
    with open(path, encoding="utf-8") as fh:
        return hashlib.sha256(fh.read().encode("utf-8")).hexdigest()


def _parse_table(path):
    with open(path, encoding="utf-8") as fh:
        doc = json.load(fh)
    return {"currency": doc["currency"], "usd_per_unit": Decimal(doc["usd_per_unit"]), "version": doc["version"]}


class RateBook:
    def __init__(self, rates_dir, log):
        self._dir = rates_dir
        self._log = log
        self._tables = {}
        with open(rates_dir / "manifest.json", encoding="utf-8") as fh:
            self._manifest = json.load(fh)

    def rate(self, currency, clock):
        if currency not in self._tables:
            self._tables[currency] = self._load(currency, clock)
        return self._tables[currency]["usd_per_unit"]

    def _load(self, currency, clock):
        v2 = self._dir / f"{currency}.v2.json"
        expected = self._manifest.get(v2.name)
        actual = file_digest(v2)
        if expected == actual:
            table = _parse_table(v2)
            self._log.info(clock, f"rates: loaded {v2.name} ({table['usd_per_unit']} USD/{currency})")
            return table
        fallback = self._dir / f"{currency}.v1.json"
        self._log.warn(
            clock,
            f"rates: {v2.name} checksum mismatch (manifest {str(expected)[:12]}, computed {actual[:12]}); "
            f"falling back to {fallback.name}",
        )
        return _parse_table(fallback)
