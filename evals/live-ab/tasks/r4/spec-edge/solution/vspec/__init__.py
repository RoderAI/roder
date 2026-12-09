"""vspec: version strings and constraints of the internal package registry.

The behaviour is specified in docs/SPEC.md.
"""

import functools
import re

__all__ = ["InvalidVersion", "InvalidConstraint", "Version", "parse", "compare", "satisfies",
           "max_satisfying", "sort_versions"]

_IDS = r"[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*"
_VERSION = re.compile(rf"(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:-({_IDS}))?(?:\+({_IDS}))?")
_PARTIAL = re.compile(rf"(\d+|[xX*])(?:\.(\d+|[xX*]))?(?:\.(\d+|[xX*]))?(?:-({_IDS}))?(\+{_IDS})?")
_OPS = ("^", "~", ">=", "<=", "==", "!=", "=", ">", "<")
_FLOOR = ((-1, 0, ""),)  # sorts below every real pre-release


class InvalidVersion(ValueError):
    pass


class InvalidConstraint(ValueError):
    pass


def _leading_zero(number):
    return len(number) > 1 and number[0] == "0"


def _pre_ids(text, error):
    ids = tuple(text.split(".")) if text else ()
    if any(i.isdigit() and _leading_zero(i) for i in ids):
        raise error(f"leading zero in pre-release: {text!r}")
    return ids


def _pre_key(ids):
    """Release sorts above every pre-release; numeric ids below alphanumeric."""
    if not ids:
        return ((2, 0, ""),)
    return tuple((0, int(i), "") if i.isdigit() else (1, 0, i.lower()) for i in ids)


class Version:
    def __init__(self, major, minor, patch, pre=(), build=None, text=None):
        self.major, self.minor, self.patch = major, minor, patch
        self.pre = tuple(pre)
        self.build = build
        self.text = text

    @property
    def revision(self):
        return int(self.build) if self.build is not None and self.build.isdigit() else -1

    def core_key(self):
        return (self.major, self.minor, self.patch, _pre_key(self.pre))

    def key(self):
        return self.core_key() + (self.revision,)

    def __repr__(self):
        return f"Version({self.text!r})"


def parse(text):
    if isinstance(text, Version):
        return text
    if not isinstance(text, str):
        raise InvalidVersion(repr(text))
    body = text.strip()
    if body[:1] in ("v", "V"):
        body = body[1:]
    match = _VERSION.fullmatch(body)
    if not match:
        raise InvalidVersion(text)
    major, minor, patch, pre, build = match.groups()
    if any(part and _leading_zero(part) for part in (major, minor, patch)):
        raise InvalidVersion(text)
    return Version(int(major), int(minor or 0), int(patch or 0), _pre_ids(pre, InvalidVersion), build, text)


def compare(a, b):
    ka, kb = parse(a).key(), parse(b).key()
    return (ka > kb) - (ka < kb)


def sort_versions(versions):
    return sorted(versions, key=lambda v: parse(v).key())


class _Test:
    """One comparator: `lo <= v`, `v < hi`, plus optional exact (in)equality."""

    def __init__(self, lo=None, lo_open=False, hi=None, hi_closed=False, negate=False, never=False, has_pre=False):
        self.lo, self.lo_open, self.hi, self.hi_closed = lo, lo_open, hi, hi_closed
        self.negate, self.never, self.has_pre = negate, never, has_pre

    def __call__(self, key):
        if self.never:
            return False
        ok = True
        if self.lo is not None:
            ok = key > self.lo if self.lo_open else key >= self.lo
        if ok and self.hi is not None:
            ok = key <= self.hi if self.hi_closed else key < self.hi
        return ok != self.negate


def _partial(token):
    """-> (numbers, pre ids): numbers has 0-3 ints (the parts before any wildcard)."""
    body = token[1:] if token[:1] in ("v", "V") else token
    match = _PARTIAL.fullmatch(body)
    if not match or match.group(5):
        raise InvalidConstraint(token)
    parts = [p for p in match.groups()[:3] if p is not None]
    numbers = []
    wild = False
    for part in parts:
        if part in ("x", "X", "*"):
            wild = True
        elif wild or _leading_zero(part):
            raise InvalidConstraint(token)
        else:
            numbers.append(int(part))
    pre = _pre_ids(match.group(4), InvalidConstraint)
    if pre and len(numbers) < 3:
        raise InvalidConstraint(token)
    return numbers, pre


def _lower(numbers, pre=()):
    padded = (list(numbers) + [0, 0, 0])[:3]
    return (*padded, _pre_key(pre))


def _floor(numbers, bump):
    """Exclusive upper bound below every pre-release of the bumped version."""
    padded = (list(numbers) + [0, 0, 0])[:3]
    padded[bump] += 1
    for index in range(bump + 1, 3):
        padded[index] = 0
    return (*padded, _FLOOR)


def _comparator(op, token):
    numbers, pre = _partial(token)
    n = len(numbers)
    has_pre = bool(pre)
    lo = _lower(numbers, pre)
    if n == 3:
        if op in ("", "=", "=="):
            return _Test(lo=lo, hi=lo, hi_closed=True, has_pre=has_pre)
        if op == "!=":
            return _Test(lo=lo, hi=lo, hi_closed=True, negate=True, has_pre=has_pre)
        if op == ">":
            return _Test(lo=lo, lo_open=True, has_pre=has_pre)
        if op == ">=":
            return _Test(lo=lo, has_pre=has_pre)
        if op == "<":
            return _Test(hi=lo, has_pre=has_pre)
        if op == "<=":
            return _Test(hi=lo, hi_closed=True, has_pre=has_pre)
        if op == "^":
            return _Test(lo=lo, hi=_floor(numbers, 0), has_pre=has_pre)
        return _Test(lo=lo, hi=_floor(numbers, 1), has_pre=has_pre)  # "~"
    span_hi = _floor(numbers, n - 1) if n else None
    if op in ("", "=", "=="):
        return _Test(lo=lo if n else None, hi=span_hi)
    if op == "!=":
        return _Test(lo=lo, hi=span_hi, negate=True) if n else _Test(never=True)
    if op == ">":
        if not n:
            return _Test(never=True)
        return _Test(lo=span_hi[:3] + (_pre_key(()),))
    if op == ">=":
        return _Test(lo=lo if n else None)
    if op == "<":
        return _Test(hi=lo) if n else _Test(never=True)
    if op == "<=":
        return _Test(hi=span_hi)
    if op == "^":
        return _Test(lo=lo, hi=_floor(numbers, 0)) if n else _Test()
    return _Test(lo=lo, hi=_floor(numbers, min(n - 1, 1))) if n else _Test()  # "~"


def _hyphen(left, right):
    lo_numbers, lo_pre = _partial(left)
    hi_numbers, hi_pre = _partial(right)
    test = _Test(lo=_lower(lo_numbers, lo_pre) if lo_numbers else None, has_pre=bool(lo_pre or hi_pre))
    if len(hi_numbers) == 3:
        test.hi, test.hi_closed = _lower(hi_numbers, hi_pre), True
    elif hi_numbers:
        test.hi = _floor(hi_numbers, len(hi_numbers) - 1)
    return test


def _split_op(token):
    for op in _OPS:
        if token.startswith(op):
            return op, token[len(op):]
    return "", token


@functools.lru_cache(maxsize=512)
def _alternatives(constraint):
    if not isinstance(constraint, str):
        raise InvalidConstraint(repr(constraint))
    pieces = constraint.split("||")
    alternatives = []
    for piece in pieces:
        tokens = [t for t in re.split(r"[\s,]+", piece.strip()) if t]
        if not tokens:
            if len(pieces) > 1:
                raise InvalidConstraint(constraint)
            alternatives.append([_Test()])
            continue
        tests = []
        index = 0
        while index < len(tokens):
            token = tokens[index]
            if token == "-":
                raise InvalidConstraint(constraint)
            if index + 2 < len(tokens) and tokens[index + 1] == "-":
                if _split_op(token)[0] or _split_op(tokens[index + 2])[0]:
                    raise InvalidConstraint(constraint)
                tests.append(_hyphen(token, tokens[index + 2]))
                index += 3
                continue
            op, rest = _split_op(token)
            if not rest:  # the operator stood alone: its version is the next token
                index += 1
                if index >= len(tokens) or tokens[index] == "-" or _split_op(tokens[index])[0]:
                    raise InvalidConstraint(constraint)
                rest = tokens[index]
            tests.append(_comparator(op, rest))
            index += 1
        alternatives.append(tests)
    return alternatives


def satisfies(version, constraint, include_prerelease=False):
    v = parse(version)
    key = v.core_key()
    for tests in _alternatives(constraint):
        if v.pre and not include_prerelease and not any(t.has_pre for t in tests):
            continue
        if all(test(key) for test in tests):
            return True
    return False


def max_satisfying(versions, constraint, include_prerelease=False):
    _alternatives(constraint)  # an invalid constraint raises even for an empty list
    best = None
    for text in versions:
        v = parse(text)
        if satisfies(v, constraint, include_prerelease) and (best is None or v.key() > best.key()):
            best = v
    return best.text if best is not None else None
