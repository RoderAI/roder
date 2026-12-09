# Live A/B: new vs base

15 complete pairs of 15 (task, rep) keys. p: two-sided paired sign-flip permutation test (exact). Change is relative to the baseline mean.

| Metric | base mean +- SD (n) | new mean +- SD (n) | paired diff +- SD (pairs) | change | p |
| --- | ---: | ---: | ---: | ---: | ---: |
| pass rate | 1.0 +- 0.0 (15) | 1.0 +- 0.0 (15) | 0.0 +- 0.0 (15) | +0.0% | 1.0000 |
| wall time (s) | 69.9 +- 47.8 (15) | 59.2 +- 33.5 (15) | -10.7 +- 17.1 (15) | -15.3% | 0.0156 |
| model calls | 7.200 +- 3.364 (15) | 7.533 +- 4.207 (15) | 0.333 +- 2.992 (15) | +4.6% | 0.8594 |
| tool calls | 6.400 +- 3.291 (15) | 7.400 +- 4.453 (15) | 1.0 +- 3.525 (15) | +15.6% | 0.3325 |
| input tokens | 91,135 +- 45,050 (15) | 82,935 +- 50,637 (15) | -8,200 +- 38,442 (15) | -9.0% | 0.4496 |
| cached input tokens | 62,157 +- 37,514 (15) | 60,049 +- 44,449 (15) | -2,108 +- 40,792 (15) | -3.4% | 0.8447 |
| uncached input tokens | 28,978 +- 10,297 (15) | 22,886 +- 8,672 (15) | -6,092 +- 4,086 (15) | -21.0% | 0.0002 |
| cached share of input | 0.662 +- 0.085 (15) | 0.699 +- 0.067 (15) | 0.038 +- 0.087 (15) | +5.7% | 0.1149 |
| output tokens | 1,360 +- 416.5 (15) | 1,307 +- 445.5 (15) | -53.7 +- 222.8 (15) | -3.9% | 0.3610 |
| peak prompt tokens | 14,037 +- 729.6 (15) | 12,205 +- 776.7 (15) | -1,832 +- 557.2 (15) | -13.0% | 0.0001 |
| empty-input polls | 1.0 +- 2.299 (15) | 1.333 +- 3.457 (15) | 0.333 +- 2.610 (15) | +33.3% | 1.0000 |
| write_stdin calls | 1.0 +- 2.299 (15) | 1.333 +- 3.457 (15) | 0.333 +- 2.610 (15) | +33.3% | 1.0000 |
| results still running | 1.0 +- 2.299 (15) | 1.333 +- 3.457 (15) | 0.333 +- 2.610 (15) | +33.3% | 1.0000 |
| tool result chars | 6,682 +- 2,560 (15) | 6,004 +- 2,120 (15) | -678.4 +- 1,256 (15) | -10.2% | 0.0431 |
| compactions | 0.0 +- 0.0 (15) | 0.0 +- 0.0 (15) | 0.0 +- 0.0 (15) | - | 1.0000 |
| turn-2 first-call cached share | 0.748 +- 0.002 (3) | 0.599 +- 0.221 (3) | -0.149 +- 0.223 (3) | -19.9% | 0.2500 |

## Per task (means)

| Task | pass base / new | input_tokens base / new | uncached_input_tokens base / new | model_calls base / new | wall_s base / new |
| --- | ---: | ---: | ---: | ---: | ---: |
| bugfix | 1.0 / 1.0 | 61,422 / 52,508 | 18,969 / 15,004 | 5.0 / 5.0 | 38.8 / 31.1 |
| noisy-log | 1.0 / 1.0 | 68,648 / 61,483 | 24,275 / 17,152 | 5.333 / 5.667 | 37.1 / 43.5 |
| refactor | 1.0 / 1.0 | 57,825 / 45,922 | 22,412 / 17,122 | 4.667 / 4.333 | 44.2 / 36.4 |
| slow-ci | 1.0 / 1.0 | 165,571 / 161,209 | 43,288 / 33,636 | 12.7 / 14.0 | 157.9 / 118.6 |
| two-turn | 1.0 / 1.0 | 102,209 / 93,553 | 35,948 / 31,515 | 8.333 / 8.667 | 71.6 / 66.4 |

## Tool calls per run

- base: exec_command 3.6, apply_patch 1.2, write_stdin 1.0, shell 0.3, glob 0.1, verification_review 0.1, grep 0.1, read_file 0.1
- new: exec_command 3.7, write_stdin 1.3, apply_patch 1.2, read_file 0.9, glob 0.3

Runs that timed out or whose exec failed: none
