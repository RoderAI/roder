# Live A/B: base vs new vs meter

Runs per arm: base 15, new 15, meter 15. The latest record of each (arm, task, rep) is used.

## Pass rate

| Arm | passed / runs | rate | timed out |
| --- | ---: | ---: | ---: |
| base | 15 / 15 | 100% | 0 |
| new | 15 / 15 | 100% | 0 |
| meter | 15 / 15 | 100% | 0 |

| Comparison | pooled 2x2 (pass/fail) | Fisher exact p | pairs | B only / A only passed | exact sign p |
| --- | --- | ---: | ---: | ---: | ---: |
| new (B) vs base (A) | base 15/0, new 15/0 | 1.0000 | 15 | 0 / 0 | 1.0000 |
| meter (B) vs base (A) | base 15/0, meter 15/0 | 1.0000 | 15 | 0 / 0 | 1.0000 |
| meter (B) vs new (A) | new 15/0, meter 15/0 | 1.0000 | 15 | 0 / 0 | 1.0000 |

## Passes per task

| Task | base | new | meter |
| --- | ---: | ---: | ---: |
| r4/opaque-tool | 3/3 | 3/3 | 3/3 |
| r4/spec-edge | 3/3 | 3/3 | 3/3 |
| r4/spec-recall | 3/3 | 3/3 | 3/3 |
| r4/stage-recall | 3/3 | 3/3 | 3/3 |
| r4/tight-migration | 3/3 | 3/3 | 3/3 |

## Pass rate by compaction

| Arm | compacted: passed / runs | not compacted: passed / runs |
| --- | ---: | ---: |
| base | 15 / 15 | 0 / 0 |
| new | 15 / 15 | 0 / 0 |
| meter | 15 / 15 | 0 / 0 |

## Metrics

| Metric | base mean +- SD | new mean +- SD | meter mean +- SD | new - base: diff +- SD (p) | meter - base: diff +- SD (p) | meter - new: diff +- SD (p) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| wall time (s) | 269.5 +- 139.1 | 309.7 +- 145.4 | 306.4 +- 134.8 | 40.2 +- 38.8 (0.002) | 36.9 +- 39.9 (0.003) | -3.334 +- 52.0 (0.823) |
| model calls | 18.3 +- 13.6 | 21.6 +- 13.1 | 20.5 +- 13.3 | 3.267 +- 3.900 (0.007) | 2.200 +- 3.707 (0.042) | -1.067 +- 3.973 (0.363) |
| tool calls | 18.1 +- 13.5 | 22.4 +- 14.4 | 24.4 +- 16.4 | 4.267 +- 3.936 (0.001) | 6.267 +- 6.734 (0.000) | 2.0 +- 4.660 (0.135) |
| input tokens | 268,084 +- 210,877 | 266,518 +- 172,493 | 252,574 +- 165,696 | -1,566 +- 69,641 (0.937) | -15,510 +- 68,777 (0.422) | -13,944 +- 50,255 (0.311) |
| uncached input tokens | 66,919 +- 36,431 | 39,429 +- 20,627 | 43,080 +- 17,544 | -27,490 +- 22,818 (0.000) | -23,839 +- 24,530 (0.001) | 3,652 +- 10,521 (0.197) |
| cached share of input | 0.716 +- 0.057 | 0.839 +- 0.051 | 0.797 +- 0.079 | 0.123 +- 0.060 (0.000) | 0.080 +- 0.071 (0.001) | -0.042 +- 0.050 (0.001) |
| output tokens | 6,200 +- 3,270 | 6,184 +- 3,238 | 5,679 +- 2,630 | -15.3 +- 808.4 (0.943) | -520.9 +- 1,139 (0.118) | -505.7 +- 909.2 (0.039) |
| peak prompt tokens | 17,812 +- 657.6 | 15,127 +- 744.5 | 15,215 +- 783.3 | -2,685 +- 1,124 (0.000) | -2,596 +- 1,146 (0.000) | 88.3 +- 768.2 (0.672) |
| compactions | 2.600 +- 1.454 | 4.800 +- 1.699 | 4.800 +- 1.821 | 2.200 +- 1.014 (0.000) | 2.200 +- 1.082 (0.000) | 0.0 +- 1.309 (1.000) |
| tool errors after first compaction | 1.333 +- 2.350 | 1.733 +- 2.282 | 1.933 +- 2.404 | 0.400 +- 0.910 (0.183) | 0.600 +- 0.986 (0.062) | 0.200 +- 0.676 (0.453) |
| tool results with is_error | 1.867 +- 2.949 | 1.733 +- 2.282 | 1.933 +- 2.404 | -0.133 +- 1.125 (0.828) | 0.067 +- 1.100 (1.000) | 0.200 +- 0.676 (0.453) |
| longest failure streak | 0.600 +- 0.632 | 0.667 +- 0.488 | 0.733 +- 0.594 | 0.067 +- 0.594 (1.000) | 0.133 +- 0.640 (0.688) | 0.067 +- 0.594 (1.000) |
| failure-streak continuations | 0.0 +- 0.0 | 0.0 +- 0.0 | 0.0 +- 0.0 | 0.0 +- 0.0 (1.000) | 0.0 +- 0.0 (1.000) | 0.0 +- 0.0 (1.000) |
| failure notices / continuation prompts | 0.0 +- 0.0 | 0.0 +- 0.0 | 0.0 +- 0.0 | 0.0 +- 0.0 (1.000) | 0.0 +- 0.0 (1.000) | 0.0 +- 0.0 (1.000) |
| timed out | 0.0 +- 0.0 | 0.0 +- 0.0 | 0.0 +- 0.0 | 0.0 +- 0.0 (1.000) | 0.0 +- 0.0 (1.000) | 0.0 +- 0.0 (1.000) |

## Runs

| Task | Rep | Arm | pass | failed parts | wall s | timed out | compactions (turn) | prompt before -> after first | peak prompt | errors after compaction | longest streak | notices |
| --- | ---: | --- | --- | --- | ---: | --- | --- | ---: | ---: | ---: | ---: | ---: |
| r4/opaque-tool | 1 | base | yes | - | 92 | - | 1 (1) | 18096 -> 12402 | 18096 | 0 | 1 | 0 |
| r4/opaque-tool | 1 | new | yes | - | 179 | - | 4 (1,1,1,1) | 9232 -> 9596 | 14235 | 1 | 1 | 0 |
| r4/opaque-tool | 1 | meter | yes | - | 174 | - | 4 (1,1,1,1) | 9232 -> 9917 | 14658 | 1 | 1 | 0 |
| r4/opaque-tool | 2 | base | yes | - | 114 | - | 1 (1) | 17504 -> 12456 | 17504 | 0 | 1 | 0 |
| r4/opaque-tool | 2 | new | yes | - | 133 | - | 3 (1,1,1) | 9232 -> 9676 | 14124 | 1 | 1 | 0 |
| r4/opaque-tool | 2 | meter | yes | - | 184 | - | 4 (1,1,1,1) | 9232 -> 9620 | 14150 | 2 | 2 | 0 |
| r4/opaque-tool | 3 | base | yes | - | 143 | - | 2 (1,1) | 19051 -> 12882 | 19051 | 0 | 1 | 0 |
| r4/opaque-tool | 3 | new | yes | - | 141 | - | 3 (1,1,1) | 9232 -> 9750 | 13793 | 1 | 1 | 0 |
| r4/opaque-tool | 3 | meter | yes | - | 142 | - | 3 (1,1,1) | 9232 -> 9753 | 14441 | 1 | 1 | 0 |
| r4/spec-edge | 1 | base | yes | - | 330 | - | 3 (1,1,1) | 15636 -> 13138 | 17451 | 2 | 1 | 0 |
| r4/spec-edge | 1 | new | yes | - | 300 | - | 4 (1,1,1,1) | 9249 -> 9529 | 15118 | 0 | 0 | 0 |
| r4/spec-edge | 1 | meter | yes | - | 443 | - | 6 (1,1,1,1,1,1) | 9249 -> 9556 | 15406 | 0 | 0 | 0 |
| r4/spec-edge | 2 | base | yes | - | 325 | - | 2 (1,1) | 15370 -> 13632 | 18636 | 0 | 0 | 0 |
| r4/spec-edge | 2 | new | yes | - | 379 | - | 6 (1,1,1,1,1,1) | 9249 -> 9643 | 14848 | 0 | 0 | 0 |
| r4/spec-edge | 2 | meter | yes | - | 308 | - | 3 (1,1,1) | 9249 -> 12001 | 15468 | 1 | 1 | 0 |
| r4/spec-edge | 3 | base | yes | - | 299 | - | 3 (1,1,1) | 15344 -> 13132 | 16574 | 0 | 0 | 0 |
| r4/spec-edge | 3 | new | yes | - | 420 | - | 6 (1,1,1,1,1,1) | 9249 -> 9637 | 15195 | 0 | 0 | 0 |
| r4/spec-edge | 3 | meter | yes | - | 357 | - | 4 (1,1,1,1) | 9249 -> 11950 | 17102 | 1 | 1 | 0 |
| r4/spec-recall | 1 | base | yes | - | 402 | - | 5 (2,2,2,3,3) | 15092 -> 12890 | 17047 | 1 | 1 | 0 |
| r4/spec-recall | 1 | new | yes | - | 446 | - | 7 (1,2,2,2,2,3,3) | 9687 -> 10506 | 15489 | 2 | 1 | 0 |
| r4/spec-recall | 1 | meter | yes | - | 400 | - | 6 (1,2,2,2,3,3) | 9687 -> 10064 | 15624 | 2 | 1 | 0 |
| r4/spec-recall | 2 | base | yes | - | 413 | - | 5 (2,2,2,3,3) | 17185 -> 12092 | 17187 | 0 | 0 | 0 |
| r4/spec-recall | 2 | new | yes | - | 430 | - | 6 (1,2,2,2,3,3) | 9687 -> 9986 | 16140 | 1 | 1 | 0 |
| r4/spec-recall | 2 | meter | yes | - | 424 | - | 7 (1,2,2,2,2,3,3) | 9687 -> 10233 | 14879 | 2 | 1 | 0 |
| r4/spec-recall | 3 | base | yes | - | 315 | - | 4 (2,2,3,3) | 17520 -> 12072 | 17906 | 0 | 0 | 0 |
| r4/spec-recall | 3 | new | yes | - | 373 | - | 6 (1,2,2,2,3,3) | 9687 -> 10164 | 14496 | 1 | 1 | 0 |
| r4/spec-recall | 3 | meter | yes | - | 365 | - | 6 (1,2,2,2,3,3) | 9687 -> 10281 | 15203 | 0 | 0 | 0 |
| r4/stage-recall | 1 | base | yes | - | 457 | - | 3 (1,1,1) | 18090 -> 13430 | 18244 | 7 | 2 | 0 |
| r4/stage-recall | 1 | new | yes | - | 461 | - | 6 (1,1,1,1,1,1) | 9263 -> 9740 | 16262 | 6 | 1 | 0 |
| r4/stage-recall | 1 | meter | yes | - | 430 | - | 7 (1,1,1,1,1,1,1) | 9263 -> 10332 | 15751 | 7 | 1 | 0 |
| r4/stage-recall | 2 | base | yes | - | 406 | - | 3 (1,1,1) | 17473 -> 13166 | 18501 | 5 | 1 | 0 |
| r4/stage-recall | 2 | new | yes | - | 473 | - | 7 (1,1,1,1,1,1,1) | 9263 -> 10202 | 15707 | 6 | 1 | 0 |
| r4/stage-recall | 2 | meter | yes | - | 489 | - | 7 (1,1,1,1,1,1,1) | 9263 -> 9989 | 15866 | 6 | 1 | 0 |
| r4/stage-recall | 3 | base | yes | - | 416 | - | 4 (1,1,1,1) | 17820 -> 13168 | 17820 | 5 | 1 | 0 |
| r4/stage-recall | 3 | new | yes | - | 486 | - | 6 (1,1,1,1,1,1) | 9263 -> 10506 | 15965 | 6 | 1 | 0 |
| r4/stage-recall | 3 | meter | yes | - | 448 | - | 7 (1,1,1,1,1,1,1) | 9263 -> 9824 | 15816 | 6 | 1 | 0 |
| r4/tight-migration | 1 | base | yes | - | 97 | - | 1 (1) | 18175 -> 11774 | 18175 | 0 | 0 | 0 |
| r4/tight-migration | 1 | new | yes | - | 145 | - | 3 (1,1,1) | 9287 -> 9971 | 15343 | 0 | 0 | 0 |
| r4/tight-migration | 1 | meter | yes | - | 129 | - | 2 (1,1) | 9287 -> 10232 | 15183 | 0 | 0 | 0 |
| r4/tight-migration | 2 | base | yes | - | 112 | - | 1 (1) | 17593 -> 12639 | 17593 | 0 | 0 | 0 |
| r4/tight-migration | 2 | new | yes | - | 153 | - | 3 (1,1,1) | 9287 -> 9859 | 14809 | 0 | 0 | 0 |
| r4/tight-migration | 2 | meter | yes | - | 146 | - | 3 (1,1,1) | 9287 -> 9723 | 14274 | 0 | 0 | 0 |
| r4/tight-migration | 3 | base | yes | - | 123 | - | 1 (1) | 17393 -> 12432 | 17393 | 0 | 0 | 0 |
| r4/tight-migration | 3 | new | yes | - | 127 | - | 2 (1,1) | 9287 -> 10160 | 15384 | 1 | 1 | 0 |
| r4/tight-migration | 3 | meter | yes | - | 160 | - | 3 (1,1,1) | 9287 -> 9758 | 14411 | 0 | 0 | 0 |

# Additional tables

"Agent calls" are the sampling requests recorded in the thread events (what the
tables above use). Compaction requests are not in the thread events; "incl.
compaction requests" uses the usage that `roder exec --json` reports for the
turn (`exec_json.usage` in the run records), which counts them. Time inside
compaction is the sum of the compaction events' `duration_ms`. Cells are mean
± SD over 15 runs, then the mean paired difference, its relative size and the
two-sided exact paired sign-flip permutation p over the 15 (task, rep) pairs
(uncorrected; 0.000 means p < 0.001, and the smallest attainable p is 0.00006).

## Metrics including compaction requests
| Metric | base | new | meter | new - base (p) | meter - new (p) | meter - base (p) |
|---|--:|--:|--:|--:|--:|--:|
| Pass rate | 1.000 ± 0.000 | 1.000 ± 0.000 | 1.000 ± 0.000 | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) |
| Input tokens, agent calls | 268,084 ± 210,877 | 266,518 ± 172,493 | 252,574 ± 165,696 | -1,566, -1% (0.937; n=15) | -13,944, -5% (0.311; n=15) | -15,510, -6% (0.422; n=15) |
| Input tokens incl. compaction requests | 316,263 ± 224,591 | 335,170 ± 192,043 | 321,185 ± 188,443 | +18,907, +6% (0.327; n=15) | -13,984, -4% (0.426; n=15) | +4,923, +2% (0.780; n=15) |
| Cached share of input (agent calls) | 0.716 ± 0.057 | 0.839 ± 0.051 | 0.797 ± 0.079 | +0.123 (0.000; n=15) | -0.042 (0.001; n=15) | +0.080 (0.001; n=15) |
| Uncached input, agent calls | 66,919 ± 36,431 | 39,429 ± 20,627 | 43,080 ± 17,544 | -27,490, -41% (0.000; n=15) | +3,652, +9% (0.197; n=15) | -23,839, -36% (0.001; n=15) |
| Uncached input incl. compaction requests | 80,256 ± 39,986 | 71,746 ± 32,147 | 76,279 ± 27,693 | -8,511, -11% (0.185; n=15) | +4,533, +6% (0.326; n=15) | -3,977, -5% (0.509; n=15) |
| Peak prompt tokens | 17,812 ± 658 | 15,127 ± 744 | 15,215 ± 783 | -2,685, -15% (0.000; n=15) | +88, +1% (0.672; n=15) | -2,596, -15% (0.000; n=15) |
| Output tokens, agent calls | 6,200 ± 3,270 | 6,184 ± 3,238 | 5,679 ± 2,630 | -15.3, -0% (0.943; n=15) | -506, -8% (0.039; n=15) | -521, -8% (0.118; n=15) |
| Output tokens incl. compaction requests | 10,252 ± 5,244 | 12,653 ± 5,949 | 12,512 ± 5,351 | +2,401, +23% (0.001; n=15) | -141, -1% (0.807; n=15) | +2,260, +22% (0.000; n=15) |
| Model calls (agent) | 18.3 ± 13.6 | 22 ± 13.1 | 21 ± 13.3 | +3.3, +18% (0.007; n=15) | -1.067, -5% (0.363; n=15) | +2.2, +12% (0.042; n=15) |
| Tool calls | 18.1 ± 13.5 | 22 ± 14.4 | 24 ± 16.4 | +4.3, +24% (0.001; n=15) | +2.0, +9% (0.135; n=15) | +6.3, +35% (0.000; n=15) |
| Empty-input polls | 2.9 ± 6.0 | 2.6 ± 5.4 | 2.5 ± 5.0 | -0.267, -9% (0.875; n=15) | -0.067, -3% (1.000; n=15) | -0.333, -12% (0.688; n=15) |
| Wall time (s) | 269 ± 139 | 310 ± 145 | 306 ± 135 | +40, +15% (0.002; n=15) | -3.3, -1% (0.823; n=15) | +37, +14% (0.003; n=15) |
| Time inside compaction (s) | 87 ± 49 | 139 ± 70 | 146 ± 66 | +52, +60% (0.000; n=15) | +7.3, +5% (0.690; n=15) | +59, +68% (0.000; n=15) |
| Wall time net of compaction (s) | 182 ± 93 | 171 ± 81 | 160 ± 72 | -11.7, -6% (0.153; n=15) | -10.6, -6% (0.101; n=15) | -22, -12% (0.008; n=15) |
| Compactions | 2.6 ± 1.454 | 4.8 ± 1.699 | 4.8 ± 1.821 | +2.2, +85% (0.000; n=15) | 0.000, +0% (1.000; n=15) | +2.2, +85% (0.000; n=15) |
| Tool results with is_error | 1.867 ± 2.9 | 1.733 ± 2.3 | 1.933 ± 2.4 | -0.133, -7% (0.828; n=15) | +0.200, +12% (0.453; n=15) | +0.067, +4% (1.000; n=15) |
| Tool errors after first compaction | 1.333 ± 2.4 | 1.733 ± 2.3 | 1.933 ± 2.4 | +0.400, +30% (0.183; n=15) | +0.200, +12% (0.453; n=15) | +0.600, +45% (0.062; n=15) |
| Longest failure streak | 0.600 ± 0.632 | 0.667 ± 0.488 | 0.733 ± 0.594 | +0.067, +11% (1.000; n=15) | +0.067, +10% (1.000; n=15) | +0.133, +22% (0.688; n=15) |
| Failure-limit continuations | 0.000 ± 0.000 | 0.000 ± 0.000 | 0.000 ± 0.000 | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) |
| Failure notices | 0.000 ± 0.000 | 0.000 ± 0.000 | 0.000 ± 0.000 | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) |
| Timed out | 0.000 ± 0.000 | 0.000 ± 0.000 | 0.000 ± 0.000 | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) | 0.000 (1.000; n=15) |

## Per-task means

`in_total` includes compaction requests; `unc` is uncached input of agent calls; `to` counts timeouts.

```
r4/opaque-tool         base   pass 3/3 in_total    155,624 in_agent    129,687 unc   42,007 peak  18,217 wall   116 comp 1.333 calls   9.3 errs 1.000 streak 1 to 0
r4/opaque-tool         new    pass 3/3 in_total    173,246 in_agent    130,838 unc   25,964 peak  14,051 wall   151 comp   3.3 calls  11.3 errs 1.000 streak 1 to 0
r4/opaque-tool         meter  pass 3/3 in_total    175,650 in_agent    126,752 unc   35,446 peak  14,416 wall   166 comp   3.7 calls  10.7 errs 1.333 streak 2 to 0
r4/spec-edge           base   pass 3/3 in_total    204,547 in_agent    151,270 unc   49,467 peak  17,554 wall   318 comp   2.7 calls  10.7 errs 0.667 streak 1 to 0
r4/spec-edge           new    pass 3/3 in_total    289,975 in_agent    208,330 unc   45,172 peak  15,054 wall   366 comp   5.3 calls  17.3 errs 0.000 streak 0 to 0
r4/spec-edge           meter  pass 3/3 in_total    239,449 in_agent    169,643 unc   43,691 peak  15,992 wall   369 comp   4.3 calls  13.3 errs 0.667 streak 1 to 0
r4/spec-recall         base   pass 3/3 in_total    373,346 in_agent    290,802 unc   82,376 peak  17,380 wall   377 comp   4.7 calls    20 errs 0.333 streak 1 to 0
r4/spec-recall         new    pass 3/3 in_total    375,937 in_agent    284,706 unc   36,514 peak  15,375 wall   416 comp   6.3 calls    23 errs 1.333 streak 1 to 0
r4/spec-recall         meter  pass 3/3 in_total    378,629 in_agent    290,211 unc   41,336 peak  15,235 wall   396 comp   6.3 calls    24 errs 1.333 streak 1 to 0
r4/stage-recall        base   pass 3/3 in_total    713,025 in_agent    652,799 unc  126,762 peak  18,188 wall   426 comp   3.3 calls    43 errs 7.3 streak 2 to 0
r4/stage-recall        new    pass 3/3 in_total    665,576 in_agent    574,047 unc   72,671 peak  15,978 wall   473 comp   6.3 calls    45 errs 6.0 streak 1 to 0
r4/stage-recall        meter  pass 3/3 in_total    641,309 in_agent    541,824 unc   70,571 peak  15,811 wall   456 comp   7.0 calls    44 errs 6.3 streak 1 to 0
r4/tight-migration     base   pass 3/3 in_total    134,771 in_agent    115,860 unc   33,982 peak  17,720 wall   110 comp 1.000 calls   8.3 errs 0.000 streak 0 to 0
r4/tight-migration     new    pass 3/3 in_total    171,113 in_agent    134,668 unc   16,823 peak  15,179 wall   142 comp   2.7 calls  11.3 errs 0.333 streak 1 to 0
r4/tight-migration     meter  pass 3/3 in_total    170,891 in_agent    134,438 unc   24,358 peak  14,623 wall   145 comp   2.7 calls  11.3 errs 0.000 streak 0 to 0
```

## Compaction
| Arm | runs that compacted | compactions per run, mean (min-max) | pass among compacted | pass among not compacted | prompt before compaction, median (min-max) | prompt of next call, median | compaction duration s, median (max) | compactions | of which right after call 1 |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| base | 15/15 | 2.6 (1-5) | 15/15 | 0/0 | 17,014 (14,152-19,051) | 12,687 | 32 (56) | 39 | 0 |
| new | 15/15 | 4.8 (2-7) | 15/15 | 0/0 | 14,014 (9,232-16,262) | 10,750 | 29 (50) | 72 | 15 |
| meter | 15/15 | 4.8 (2-7) | 15/15 | 0/0 | 13,938 (9,232-17,102) | 10,940 | 31 (58) | 72 | 15 |

## Cache lag (consecutive main-thread calls in one turn; not reused = previous prompt - this call's cached)
| Arm | Pairs, no compaction between | Mean share reused | Not reused median | Not reused mean | > 1,000 not reused | Pairs across a compaction | their not-reused median |
|---|--:|--:|--:|--:|--:|--:|--:|
| base | 219 | 0.826 | 1,514 | 2,383 | 100% | 35 | 7,959 |
| new | 233 | 0.948 | 79 | 628 | 14% | 70 | 5,218 |
| meter | 216 | 0.932 | 104 | 809 | 23% | 71 | 5,319 |
