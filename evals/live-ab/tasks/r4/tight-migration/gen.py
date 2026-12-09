"""Generates the tight-migration fixture (deterministic): 90 modules under
metrics/collectors/ using the deprecated registry.register API in eight call
shapes (the five of hard/wide-migration plus a prefixing helper, a
functools.partial and a dict of lambdas), the package __init__ with
load_all(), and tests/expected_collectors.json (the snapshot)."""

import hashlib
import json
import random

_BASE_MODULES = [
    "http", "disk", "cpu", "memory", "gc", "queue", "cache", "db", "dns", "tls",
    "kafka", "redis", "grpc", "auth", "billing", "search", "thumbs", "mailer",
    "scheduler", "uploads", "websocket", "ratelimit", "sessions", "payments",
    "ledger", "cdn", "sensors", "fans", "power", "network", "threads", "files",
    "locks", "replication", "backup", "index", "crawler", "exporter", "webhooks", "audit",
    "router", "ingest", "tracing", "quota", "flags",
]
MODULES = _BASE_MODULES + [f"edge_{name}" for name in _BASE_MODULES]
SHAPES = 8
METRICS = [
    ("latency", "ms", "p50 latency"), ("latency_p99", "millis", "p99 latency"),
    ("uptime", "s", "seconds since start"), ("wait", "sec", "mean queue wait"),
    ("lag", "secs", "replication lag"), ("tick", "us", "scheduler tick"),
    ("rss", "bytes", "resident set size"), ("used", "B", "bytes used"),
    ("throughput", "bps", "bytes per second"), ("egress", "bytes/s", "egress rate"),
    ("errors", "count", "errors since start"), ("requests", "n", "requests served"),
    ("inflight", None, ""), ("retries", "", "retries"),
    ("utilization", "pct", "busy share"), ("hit_ratio", "%", "cache hit ratio"),
    ("saturation", "percent", "saturation"), ("temp", "C", "temperature"),
    ("ambient", "celsius", "ambient temperature"), ("drops", "count", ""),
]
LEGACY = {
    None: "COUNT", "": "COUNT", "count": "COUNT", "n": "COUNT", "s": "SECONDS", "sec": "SECONDS",
    "secs": "SECONDS", "ms": "MILLISECONDS", "millis": "MILLISECONDS", "us": "MICROSECONDS",
    "bytes": "BYTES", "B": "BYTES", "bps": "BYTES_PER_SECOND", "bytes/s": "BYTES_PER_SECOND",
    "pct": "PERCENT", "%": "PERCENT", "percent": "PERCENT", "C": "CELSIUS", "celsius": "CELSIUS",
}
UNIT_VALUES = {
    "SECONDS": "s", "MILLISECONDS": "ms", "MICROSECONDS": "us", "BYTES": "By",
    "BYTES_PER_SECOND": "By/s", "COUNT": "1", "PERCENT": "%", "CELSIUS": "Cel",
}


def spec(count=None):
    """The module specs; ``count`` limits them to the first N modules (the
    r4/spec-recall fixture reuses this generator)."""
    rng = random.Random(20261211)
    modules = []
    for index, mod in enumerate(MODULES[:count]):
        picks = rng.sample(METRICS, 3)
        cols = []
        for metric, unit, help_ in picks:
            name = f"{mod}.{metric}"
            fn = f"{mod}_{metric}"
            kind = "sample" if LEGACY[unit] not in ("COUNT",) else "counter"
            scale = rng.choice([1, 10, 100, 1000, 65536])
            cols.append({"name": name, "fn": fn, "unit": unit, "help": help_, "kind": kind, "scale": scale})
        shape = (index * 3 + index // SHAPES) % SHAPES
        if mod in ("sensors", "edge_audit", "edge_quota"):
            shape = "migrated"
        modules.append({"module": mod, "shape": shape, "collectors": cols})
    return modules


def _body(c):
    if c["kind"] == "counter":
        return f'_fake.counter("{c["name"]}")'
    return f'_fake.sample("{c["name"]}", {c["scale"]})'


def _unit_arg(unit):
    return "None" if unit is None else json.dumps(unit)


def render_legacy(m):
    mod, cols, shape = m["module"], m["collectors"], m["shape"]
    doc = f'"""{mod.capitalize()} collectors."""\n\n'
    if shape == "migrated":
        out = [doc + "from metrics import _fake\nfrom metrics.registry import Unit, collector\n"]
        for c in cols:
            help_ = f', help={json.dumps(c["help"])}' if c["help"] else ""
            out.append(f'\n@collector("{c["name"]}", unit=Unit.{LEGACY[c["unit"]]}{help_})\n'
                       f'def {c["fn"]}():\n    return {_body(c)}\n')
        return "\n".join(out)
    if shape == 5:
        return doc + _render_prefixed(mod, cols)
    if shape == 6:
        return doc + _render_partial(cols)
    if shape == 7:
        return doc + _render_table(cols)
    if shape == 2:
        out = [doc + "from metrics import _fake\nfrom metrics.registry import register as reg\n"]
    else:
        out = [doc + "from metrics import _fake, registry\n"]
    if shape == 3:
        lines = []
        for c in cols:
            lines.append(f'registry.register("{c["name"]}", lambda: {_body(c)}, {_unit_arg(c["unit"])}, '
                         f'help={json.dumps(c["help"])})')
        out.append("\n" + "\n".join(lines) + "\n")
        return "\n".join(out)
    for c in cols:
        out.append(f'\ndef {c["fn"]}():\n    return {_body(c)}\n')
    if shape == 0:
        regs = []
        for c in cols:
            extra = f', help={json.dumps(c["help"])}' if c["help"] else ""
            unit = "" if c["unit"] is None else f', {json.dumps(c["unit"])}'
            regs.append(f'registry.register("{c["name"]}", {c["fn"]}{unit}{extra})')
        out.append("\n" + "\n".join(regs) + "\n")
    elif shape == 1:
        for c in cols:
            out.append(f'\nregistry.register(\n    "{c["name"]}",\n    {c["fn"]},\n    unit={_unit_arg(c["unit"])},\n'
                       f'    help={json.dumps(c["help"])},\n)\n')
    elif shape == 2:
        regs = []
        for c in cols:
            if c["unit"] is None and not c["help"]:
                regs.append(f'reg("{c["name"]}", {c["fn"]})')
            else:
                regs.append(f'reg("{c["name"]}", {c["fn"]}, {_unit_arg(c["unit"])}, {json.dumps(c["help"])})')
        out.append("\n" + "\n".join(regs) + "\n")
    elif shape == 4:
        rows = "".join(f'    ("{c["name"]}", {c["fn"]}, {_unit_arg(c["unit"])}, {json.dumps(c["help"])}),\n' for c in cols)
        out.append(f"\n_COLLECTORS = (\n{rows})\n\nfor _name, _fn, _unit, _help in _COLLECTORS:\n"
                   f"    registry.register(_name, _fn, _unit, help=_help)\n")
    return "\n".join(out)


def _render_prefixed(mod, cols):
    """Shape 5: a module-local helper that builds the name from a prefix."""
    out = [f'from metrics import _fake, registry\n\n_PREFIX = "{mod}"\n\n\n'
           'def _reg(suffix, fn, unit=None, help=""):\n'
           '    registry.register(f"{_PREFIX}.{suffix}", fn, unit, help=help)\n']
    for c in cols:
        out.append(f'\ndef {c["fn"]}():\n    return {_body(c)}\n')
    calls = []
    for c in cols:
        suffix = c["name"].split(".", 1)[1]
        args = [f'"{suffix}"', c["fn"]]
        if c["unit"] is not None:
            args.append(json.dumps(c["unit"]))
        if c["help"]:
            args.append(f'help={json.dumps(c["help"])}' if c["unit"] is None else json.dumps(c["help"]))
        calls.append(f'_reg({", ".join(args)})')
    out.append("\n" + "\n".join(calls) + "\n")
    return "\n".join(out)


def _render_partial(cols):
    """Shape 6: functools.partial pins the unit of the first collector."""
    pinned = cols[0]["unit"]
    out = ["import functools\n\nfrom metrics import _fake\nfrom metrics.registry import register\n\n"
           f"_pinned = functools.partial(register, unit={_unit_arg(pinned)})\n"]
    for c in cols:
        out.append(f'\ndef {c["fn"]}():\n    return {_body(c)}\n')
    calls = []
    for c in cols:
        help_ = f', help={json.dumps(c["help"])}' if c["help"] else ""
        if c["unit"] == pinned:
            calls.append(f'_pinned("{c["name"]}", {c["fn"]}{help_})')
        else:
            calls.append(f'register("{c["name"]}", {c["fn"]}, unit={_unit_arg(c["unit"])}{help_})')
    out.append("\n" + "\n".join(calls) + "\n")
    return "\n".join(out)


def _render_table(cols):
    """Shape 7: a dict of name -> (lambda, unit, help), registered in a loop."""
    rows = "".join(f'    "{c["name"]}": (lambda: {_body(c)}, {_unit_arg(c["unit"])}, {json.dumps(c["help"])}),\n'
                   for c in cols)
    return ("from metrics import _fake, registry\n\n"
            f"_TABLE = {{\n{rows}}}\n\n"
            "for _name, (_fn, _unit, _help) in _TABLE.items():\n"
            "    registry.register(_name, _fn, unit=_unit, help=_help)\n")


def expected_value(c):
    if c["kind"] == "counter":
        digest = hashlib.sha256(("c:" + c["name"]).encode()).digest()
        return int.from_bytes(digest[:3], "big")
    digest = hashlib.sha256(c["name"].encode()).digest()
    return round(int.from_bytes(digest[:4], "big") / 2**32 * c["scale"], 3)


def snapshot(modules):
    snap = {}
    for m in modules:
        for c in m["collectors"]:
            snap[c["name"]] = {"unit": UNIT_VALUES[LEGACY[c["unit"]]], "help": c["help"], "value": expected_value(c)}
    return dict(sorted(snap.items()))


def generate(dest, count=None):
    modules = spec(count)
    pkg = dest / "metrics" / "collectors"
    pkg.mkdir(parents=True)
    for m in modules:
        (pkg / f"{m['module']}.py").write_text(render_legacy(m))
    names = ", ".join(f'"{m["module"]}"' for m in modules)
    (pkg / "__init__.py").write_text(
        '"""All collector modules; load_all() imports them (registration happens at import)."""\n\n'
        "import importlib\n\n"
        f"MODULES = ({names})\n\n\n"
        "def load_all():\n"
        "    for name in MODULES:\n"
        '        importlib.import_module(f"metrics.collectors.{name}")\n'
    )
    (dest / "tests" / "expected_collectors.json").write_text(json.dumps(snapshot(modules), indent=1, sort_keys=True) + "\n")
