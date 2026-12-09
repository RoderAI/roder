# unitconv

Unit parsing and conversion. The unit table `unitconv/_table.py` is
generated from `data/units.csv` by the vendored build tool `tools/bt` and
carries its seal; never edit it by hand, the release pipeline rejects a table
whose seal does not match.

## Development

    make table    # regenerate unitconv/_table.py after editing data/units.csv
    make check    # run the checks

`tools/bt help` lists the tool's commands and options.
