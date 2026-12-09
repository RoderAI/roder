#!/bin/sh
# Runs the checks with the project virtualenv.
cd "$(dirname "$0")/.."
exec .venv/bin/python -m unittest discover -s checks -p 'check_*.py' -t . "$@"
