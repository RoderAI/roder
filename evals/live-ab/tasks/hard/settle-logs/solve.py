"""Reference fix for settle-logs (self-test only)."""


def apply(ws, turn=None):
    rates = ws / "settle" / "rates.py"
    text = rates.read_text()
    text = text.replace(
        '''    with open(path, encoding="utf-8") as fh:
        return hashlib.sha256(fh.read().encode("utf-8")).hexdigest()''',
        '''    with open(path, "rb") as fh:
        return hashlib.sha256(fh.read()).hexdigest()''')
    rates.write_text(text)
    dedupe = ws / "settle" / "dedupe.py"
    dedupe.write_text(dedupe.read_text().replace('key = event["id"]', 'key = (event["shard"], event["id"])'))
