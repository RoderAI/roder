.PHONY: table table-check check

table:
	tools/bt build

table-check:
	tools/bt build --check

check:
	python3 -m unittest discover -s checks -p 'check_*.py' -t .
