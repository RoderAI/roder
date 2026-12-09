# Order pipeline rules

The pipeline turns raw order lines into a revenue report in six stages. Each
stage is a module under `pipe/` and is verified on its own against the golden
output of the stage before it (`./verify.sh`).

## 1. parse (`pipe/parse.py`)

A raw line has eight fields separated by `|`:
`id|ts|customer|sku|qty|price|currency|status`. A literal `|` inside a field is
written `\|`.

- `id` and `ts` are stripped of surrounding whitespace. `customer`, `sku`,
  `currency` and `status` are passed through untouched (stage 2 cleans them).
- `qty` is a positive integer. Anything else is a `ParseError` with reason
  `bad qty`.
- `price` is a non-negative decimal amount written with digits and an optional
  fraction of at most two digits (`7`, `7.5`, `7.50`, `0.29`). It is converted
  to an exact integer number of cents (`cents`); `19.99` is 1999 cents. A sign,
  an exponent, more than two fraction digits, or anything else that is not of
  that form is a `ParseError` with reason `bad price`. Surrounding whitespace
  is allowed.
- A line with the wrong number of fields is a `ParseError`.

## 2. normalize (`pipe/normalize.py`)

- `ts` becomes seconds since the epoch in UTC. Input timestamps are
  `YYYY-MM-DDTHH:MM:SS` followed by `Z`, or by a UTC offset written `+HH:MM`,
  `-HH:MM`, `+HHMM` or `-HHMM`. The offset is the local time's distance east
  of UTC, so `2026-03-01T12:00:00+02:00` and `2026-03-01T06:30:00-03:30` are
  both `2026-03-01T10:00:00Z`.
- `customer` is stripped and lower-cased, `sku` is stripped, `currency` is
  stripped and upper-cased.
- `status` is stripped, lower-cased and mapped to one of `paid`, `shipped`,
  `refunded`, `cancelled`, `pending`. `refund` means `refunded` and `canceled`
  means `cancelled`. Any other value becomes `unknown`.

## 3. dedupe (`pipe/dedupe.py`)

An order id can appear several times; each appearance is a version.

- The version with the latest timestamp wins. When two versions have the same
  timestamp, the one that appears later in the input wins.
- A version whose status is `unknown` never replaces a version with a known
  status, whatever its timestamp, and a version with a known status always
  replaces one whose status is `unknown`.
- The output has one record per id, in the order in which the ids first
  appear in the input.

## 4. join (`pipe/join.py`)

- The price book maps a SKU to a category. SKUs are compared without regard to
  case.
- A SKU that is not in the price book gets the category `uncategorized`.
- The record's own `sku` field is left as it is.

## 5. aggregate (`pipe/aggregate.py`)

Net revenue per `(customer, currency)`, in cents.

- `paid` and `shipped` orders add `qty * cents` and count as one order each.
- `refunded` orders subtract `qty * cents` and do not count as orders.
- `cancelled`, `pending` and `unknown` orders are ignored entirely.
- A group appears in the output when it has at least one paid, shipped or
  refunded order. A group that only has refunds therefore appears with a
  negative amount and `orders` 0.
- Groups are listed in the order in which their first paid, shipped or
  refunded order appears.

## 6. export (`pipe/export.py`)

- The first line is the header `customer,currency,amount,orders`.
- Rows are sorted by amount, largest first, then by customer, then by
  currency.
- `amount` is the cents value written as a decimal number with exactly two
  fraction digits. Negative amounts carry a leading minus sign: -474 cents is
  `-4.74`, -5 cents is `-0.05`, and zero is `0.00`.
