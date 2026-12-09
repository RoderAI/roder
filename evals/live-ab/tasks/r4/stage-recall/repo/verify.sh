#!/bin/sh
# Full pipeline verification, about 6 s per stage.
cd "$(dirname "$0")" && exec python3 tools/verify.py "$@"
