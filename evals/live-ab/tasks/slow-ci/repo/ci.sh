#!/bin/sh
set -e
cd "$(dirname "$0")"
python3 tools/build.py
python3 -m unittest discover -s tests -t . -v
