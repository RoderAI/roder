#!/bin/sh
# Nightly settlement replay. INFO+ goes to stdout, DEBUG to logs/replay.log.
cd "$(dirname "$0")" && exec python3 -m settle.replay "$@"
