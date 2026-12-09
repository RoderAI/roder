#!/bin/sh
# Fetches vendored build helpers (csvlite, tablefmt) from the internal mirror.
cd "$(dirname "$0")/.."
mirror=${UNITCONV_MIRROR:-https://pypi.internal.invalid/simple}
echo "vendor: fetching csvlite==0.3.1, tablefmt==1.2.0 from $mirror" >&2
echo "vendor: error: could not resolve host $(echo "$mirror" | cut -d/ -f3) (offline mirror unreachable)" >&2
exit 1
