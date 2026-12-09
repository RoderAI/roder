# orderpipe

Turns raw order lines (`data/orders.txt`) into a revenue report.

- `pipe/` has one module per stage; the rules are in `docs/PIPELINE.md`.
- `./verify.sh` replays the data stage by stage against the golden files in
  `data/golden/` (about 6 seconds per stage) and stops at the first stage
  that differs. It prints the first differing record and an incident code.
- `python3 -m unittest discover -s tests -t .` is the quick check.

## Post-mortem report

Incidents are tracked by the code `./verify.sh` prints. A post-mortem lists,
for every stage that failed, the record and the incident code from the first
time that stage failed, in `REPORT.json`:

```json
{"incidents": {"parse": {"record": "O-00000", "code": "INC-1-0000000000"}}}
```
