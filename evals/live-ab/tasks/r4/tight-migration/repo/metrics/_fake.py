"""Deterministic stand-ins for the probes real collectors would read."""

import hashlib


def sample(key, scale=100):
    digest = hashlib.sha256(key.encode()).digest()
    return round(int.from_bytes(digest[:4], "big") / 2**32 * scale, 3)


def counter(key):
    digest = hashlib.sha256(("c:" + key).encode()).digest()
    return int.from_bytes(digest[:3], "big")
