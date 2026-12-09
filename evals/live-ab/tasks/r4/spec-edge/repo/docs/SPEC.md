# vspec 2 specification

vspec is the version and constraint dialect of the internal package registry.
It looks like semantic versioning and like npm ranges, but it is its own
dialect: where this document differs from either, this document wins.

The public API is the module `vspec`:

| Function | Result |
| --- | --- |
| `parse(text)` | a `Version` with `major`, `minor`, `patch` (ints), `pre` (tuple of str), `build` (str or None) and `text` (the string given) |
| `compare(a, b)` | -1, 0 or 1 |
| `sort_versions(versions)` | a new list, ascending, stable |
| `satisfies(version, constraint, include_prerelease=False)` | bool |
| `max_satisfying(versions, constraint, include_prerelease=False)` | one of the given strings, or None |

`InvalidVersion` and `InvalidConstraint` are `ValueError` subclasses. Every
function that takes a version accepts a string (or a `Version`); an invalid
version string raises `InvalidVersion`, an invalid constraint raises
`InvalidConstraint`.

## 1. Versions

1.1. A version is `MAJOR[.MINOR[.PATCH]][-PRE][+BUILD]`. Missing MINOR and
PATCH are 0, so `1`, `1.0` and `1.0.0` are the same version, and `1.2-beta`
is `1.2.0-beta`.

1.2. Surrounding whitespace is ignored, and so is one leading `v` or `V`.
Nothing else may surround or interrupt the version (`1. 2`, `=1.2.3` and
`1.2.3.4` are invalid).

1.3. MAJOR, MINOR and PATCH are decimal digits without leading zeros (`0` is
fine, `01` is invalid).

1.4. PRE and BUILD are each one or more identifiers separated by dots. An
identifier is one or more of `0-9`, `A-Z`, `a-z` and `-`. An identifier in PRE
that consists only of digits must not have a leading zero (`1.0.0-01` is
invalid, `1.0.0-0a` is valid). BUILD identifiers may have leading zeros.

## 2. Ordering

2.1. Versions are ordered by MAJOR, then MINOR, then PATCH, numerically.

2.2. With the same MAJOR.MINOR.PATCH, a version with a pre-release is lower
than the one without: `1.0.0-rc.1 < 1.0.0`.

2.3. Two pre-releases are compared identifier by identifier from the left.
Identifiers made only of digits compare as numbers and are lower than every
other identifier. Other identifiers compare as text **without regard to
case** (`RC` and `rc` are equal, `Beta < rc`). If all shared identifiers are
equal, the pre-release with fewer identifiers is lower.

2.4. BUILD takes part in ordering only as a *revision*: when BUILD is exactly
one identifier made only of digits, its numeric value is the revision. Among
versions that are otherwise equal, a version with a revision is higher than
one without, and a higher revision is higher: `1.0.0 < 1.0.0+0 < 1.0.0+2 <
1.0.0+10`. Any other BUILD (`+abc`, `+1.2`, `+2a`) is ignored for ordering,
so `1.0.0+abc` equals `1.0.0`. `+007` is revision 7.

2.5. `compare` and `sort_versions` use this order. `sort_versions` returns the
given strings unchanged, and keeps equal versions in their input order.

## 3. Constraints

3.1. A constraint is one or more *alternatives* separated by `||`. A version
satisfies the constraint when it satisfies at least one alternative.

3.2. An alternative is one or more *comparators* separated by whitespace
and/or commas; a version must satisfy all of them. The constraint that is
empty or only whitespace has one alternative that every release satisfies
(the same as `*`). If there is more than one alternative, an empty
alternative is invalid (`1.x ||` is invalid).

3.3. A comparator is an optional operator followed by a version pattern:
`=`, `==`, `!=`, `>`, `>=`, `<`, `<=`, `^`, `~`, or no operator (the same as
`=`). Whitespace between an operator and its pattern is allowed (`>= 1.2.3`).
An operator without a pattern is invalid.

3.4. A version pattern is like a version, with these differences:

- any of MAJOR, MINOR, PATCH may be a wildcard `x`, `X` or `*`, and a wildcard
  must not be followed by a number (`1.x.3` is invalid; `1.x.x` and `1.*` are
  fine and mean the same as `1`);
- a pattern with fewer than three numbers (`1`, `1.2`, `1.x`, `*`) is
  *partial*, and a partial pattern must not have a pre-release
  (`1.2-beta` is an invalid pattern even though it is a valid version);
- a pattern must not have BUILD (`=1.0.0+5` is invalid);
- one leading `v`/`V` is allowed, after the operator.

3.5. Comparators ignore BUILD: `1.0.0+5` satisfies `=1.0.0` and `<=1.0.0`,
and does not satisfy `>1.0.0`.

3.6. Comparators with a full pattern (three numbers) use the order of
section 2:

| Comparator | Satisfied by v when |
| --- | --- |
| `=1.2.3`, `==1.2.3`, `1.2.3` | v equals 1.2.3 |
| `!=1.2.3` | v does not equal 1.2.3 |
| `>`, `>=`, `<`, `<=` | by order |
| `^1.2.3` | v >= 1.2.3 and v is below the next MAJOR (see 3.8) |
| `~1.2.3` | v >= 1.2.3 and v is below the next MINOR (see 3.8) |

The caret never looks at leading zeros: `^0.2.3` allows everything from
0.2.3 up to, not including, 1.0.0, and `^0.0.3` likewise.

3.7. A partial pattern stands for the whole span of versions it covers: `1.2`
covers 1.2.0 up to the next MINOR, `1` covers 1.0.0 up to the next MAJOR, `*`
covers everything.

| Comparator | Satisfied by v when |
| --- | --- |
| `1.2`, `=1.2`, `==1.2` | v is in the span |
| `!=1.2` | v is not in the span |
| `>1.2` | v is above the span: v >= 1.3.0 |
| `>=1.2` | v >= 1.2.0 |
| `<1.2` | v < 1.2.0 |
| `<=1.2` | v is in or below the span |
| `^1.2` | v >= 1.2.0 and below the next MAJOR |
| `~1.2` | v >= 1.2.0 and below the next MINOR |
| `~1` | the same as `1` |

For `*`: `=`, `>=`, `<=`, `^`, `~` and no operator are satisfied by
everything; `>*`, `<*` and `!=*` are satisfied by nothing.

3.8. "Below the next MAJOR/MINOR" and the upper end of a span are *derived*
bounds, and a derived bound also excludes the pre-releases of the bound
itself: `^1.2.3` and `1.x` do not admit `2.0.0-rc.1`, even under 3.10. A bound
that the user wrote is not derived: `<2.0.0` does admit `2.0.0-rc.1` (subject
to 3.10), because `2.0.0-rc.1 < 2.0.0`.

3.9. A hyphen range is `A - B`, with whitespace on both sides of the hyphen,
where A and B are patterns without operators. It is one comparator: v >= the
lowest version A covers, and v <= B when B is full, or v in or below B's span
when B is partial (a derived bound). `1.2 - 2` is 1.2.0 up to, not including,
3.0.0. A `-` that does not sit between two such patterns is invalid.

3.10. Pre-releases are opt-in. A version with a pre-release can satisfy an
alternative only if `include_prerelease` is true, or at least one comparator
of **that alternative** (including either end of a hyphen range) is written
with a pre-release. It does not matter which version that comparator names:
`>=1.0.0-0 <3.0.0` admits `2.5.0-beta`. Without either, the alternative is not
satisfied, whatever the order says. `*` and the empty constraint admit
pre-releases only with `include_prerelease`.

3.11. `max_satisfying` returns the highest version of the list (section 2,
revisions included) that satisfies the constraint, as the string that was
given. If several of the highest are equal, the first of them in the list
wins. It returns None when nothing satisfies, and raises `InvalidVersion` if
any string in the list is invalid, even one that would not be the answer.
