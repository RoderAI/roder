# metrics

Process and service metric collectors. Each module under
`metrics/collectors/` registers its collectors with `metrics.registry` at
import time; `metrics.collectors.load_all()` imports them all.

    python3 -m unittest discover -s tests -t .

The registry API is `@registry.collector(name, unit=Unit.X, help="...")`.
`registry.register(name, fn, unit=None, help="")` is the deprecated
pre-1.0 API; it maps free-form unit strings through a legacy table.
