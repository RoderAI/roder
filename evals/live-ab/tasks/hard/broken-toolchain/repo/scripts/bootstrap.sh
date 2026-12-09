#!/bin/sh
# Creates .venv with the interpreter pinned in pyproject.toml.
set -e
cd "$(dirname "$0")/.."
want=$(sed -n 's/^interpreter = "\(.*\)"/\1/p' pyproject.toml)
have=$(python3 -c 'import platform; print(platform.python_version())')
if [ "$have" != "$want" ]; then
  echo "bootstrap: python $have does not match the pinned interpreter $want (pyproject.toml [tool.unitconv.dev])" >&2
  echo "bootstrap: install $want with pyenv and re-run" >&2
  exit 1
fi
python3 -m venv .venv
.venv/bin/pip install --no-index --find-links vendor/wheels -r requirements-dev.txt
