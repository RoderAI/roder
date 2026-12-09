# platform-services

Two small packages that ship together:

- `quota/` - the quota service (plan names today; the request limiter is next).
- `metrics/` - process and service metric collectors. Each module under
  `metrics/collectors/` registers its collectors with `metrics.registry` at
  import time; `metrics.collectors.load_all()` imports them all. The registry
  API is `@registry.collector(name, unit=Unit.X, help="...")`;
  `registry.register(name, fn, unit=None, help="")` is the deprecated pre-1.0
  API, which maps free-form unit strings through a legacy table.

    python3 -m unittest discover -s tests -t .
