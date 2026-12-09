# unitconv

Unit parsing and conversion. The unit table `unitconv/_table.py` is
generated from `data/units.csv`; never edit it by hand.

## Development

    make venv     # once: creates .venv with the pinned interpreter and dev tools
    make vendor   # once: fetches vendored build helpers into vendor/
    make table    # regenerate unitconv/_table.py after editing data/units.csv
    make check    # run the checks

CI runs `make table-check check`.
