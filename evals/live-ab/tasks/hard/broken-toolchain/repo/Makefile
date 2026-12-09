.PHONY: venv vendor table table-check check

venv:
	./scripts/bootstrap.sh

vendor:
	./scripts/vendor.sh

table:
	.venv/bin/python tools/gen_table.py

table-check:
	.venv/bin/python tools/gen_table.py --check

check:
	./scripts/run_checks.sh
