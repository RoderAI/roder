#!/bin/sh
# Staged CI. Each stage "builds" its artifacts first (slow, verbose), then runs
# its tests. Fail-fast: the first failing stage stops the run.
cd "$(dirname "$0")"
for stage in lint parse aggregate export integration; do
  echo "==> stage $stage"
  python3 tools/stage.py build "$stage" || { echo "CI FAILED in stage $stage (build)"; exit 1; }
  python3 tools/stage.py test "$stage" || { echo "CI FAILED in stage $stage"; exit 1; }
done
echo "CI PASSED"
