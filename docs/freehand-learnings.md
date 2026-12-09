# FreeHand Learnings

This note records what Roder took from Microsoft's FreeHand paper
([arXiv:2612.02442](https://arxiv.org/abs/2612.02442)), what it measured before
and after, and what it deliberately left alone.

## What FreeHand Is

FreeHand is a deliberately minimal coding-agent harness. It gives the model one
bash tool with a model-chosen timeout (default 120 s, up to 86,400 s), a runtime
prompt of roughly 200 words (about 0.35K tokens of static prefix), and an
append-only history kept in the provider's native format. Each round the harness
adds one descriptive status line (turn index, active context, cumulative tokens
with the cached share, cost and elapsed time) that reports state and gives no
advice, and it keeps large content on disk behind a short pointer instead of in
context. The paper compares this against production harnesses and reports that
large static prefixes and prescriptive presets cost both accuracy and money: for
example, adding Codex's prompt and tools cost 2.5 to 3.8 points and 53 to 68% more
spend, and a fixed 30 s command timeout cost 334 polling calls and $70 on a task
that otherwise took 42 calls and $2.28.

## Audit: Roder Against The Paper's Harness Table

Static prefix is instructions plus tool schemas plus injected pre-prompt context
for a first request. Roder figures use the `o200k_base` tokenizer; the paper does
not state its tokenizer, so treat the comparison as approximate.

| Harness | Static prefix | Tools |
| --- | ---: | ---: |
| Codex | 15.1K | 23 |
| Gemini CLI | 9.5K | 16 |
| Claude Code | 8.5K | 22 |
| DeepSeek | 6.5K | 34 |
| OpenCode | 5.2K | 10 |
| Pi | 1.2K | 4 |
| FreeHand | 0.35K | 1 |
| Roder before (GPT/patch profile, empty workspace) | 6.6K | 41 |
| Roder before (roder repo as workspace, 17 skills) | 8.3K | 41 |
| Roder after (GPT/patch profile, empty workspace) | 6.4K | 37 |
| Roder after (roder repo as workspace, 17 skills) | 7.7K | 37 |
| Roder after (`[tools] allowlist = ["shell"]`) | 0.77K | 2 |
| Roder round 2 (GPT/patch profile, empty workspace) | 5.0K | 35 |
| Roder round 2 (roder repo as workspace, 17 skills) | 6.3K | 35 |

Before this work Roder advertised more tools than any harness in the table. The
audit also found:

- every user turn changed the request at `input[0]` (the per-turn entry-point
  hint led the request), so nothing after it could hit the prompt cache;
- the goal continuation text rendered live token counts into the developer
  instructions, changing the cached prefix on every round of a goal;
- command tools always slept for the full yield, discarded partial output on a
  shell timeout, and never showed the model its timeout or the 600 s clamp;
- spilled tool outputs kept a 6,000-character excerpt in context and were
  re-sent every round, while only 5 of 512 spills in local traces were ever
  followed up with an artifact read;
- truncation and prune notices gave advice ("rerun the tool with narrower
  filters") rather than facts, and the line cap dropped the tail of long output,
  where build and test errors usually are.

## How The Numbers Were Measured

- **Request captures.** The real `roder` binary ran `roder exec --mode bypass`
  against a loopback OpenAI-compatible endpoint that records every request body
  and answers "ok". Each run used an isolated `HOME`, `RODER_CONFIG_DIR` and
  `RODER_DATA_DIR`, a custom Responses provider pointing at the loopback endpoint
  (`model = "roder/capture/gpt-6.1-sol"`, `edit_tool = "patch"`,
  `context_window = 500000`) and analytics off. Bodies were tokenized with
  tiktoken `o200k_base` over their compact JSON. "Before" is the parent commit of
  this work; "after" is the integrated tree.
- **Multi-turn prefix.** Three turns (`roder exec`, then `roder exec resume --last`
  twice) against the same capture endpoint in a workspace with skills. The shared
  prefix is the longest common prefix of the serialized `instructions`, `tools`
  and `input` of consecutive requests.
- **Spill growth.** A scripted fake Responses endpoint made the model call
  `exec_command` with `seq 1 20000` six times; the metric is per-round growth of
  the whole request body (bytes/4). This endpoint uses a provider without an
  edit-tool profile, so it advertises the edit tools as well.
- **Command tools.** A small Rust probe linked against `roder-tools` called the
  `shell`, `exec_command` and `unified_exec` tools directly and timed them.
- **Offline evals.** `roder eval run evals/fixtures --offline` (and
  `--profile eval`), compared fixture by fixture against the same runs on the
  parent commit. These use a deterministic fake provider, so they check that
  behaviour did not regress; they say nothing about model quality.

## Iteration 1 Results (Integrated Tree)

| Metric | Before | After |
| --- | ---: | ---: |
| Default tools advertised (GPT/patch profile) | 41 | 37 |
| Tool schema tokens (default) | 5,692 | 5,430 |
| Base instructions tokens (default tool set) | 868 | 866 |
| Built-in skills index tokens (roder-config only) | 80 | 62 |
| Static prefix, default empty workspace | 6,640 | 6,358 (-4.2%) |
| Static prefix, shell-only allowlist | 1,069 | 770 (-28%) |
| Instructions tokens, shell-only allowlist | 868 | 544 |
| Eval profile: tools / tool tokens / static prefix | 41 / 5,692 / 6,793 | 39 / 5,681 / 6,759 |
| Skills index, roder repo workspace (17 skills) | 1,673 | 1,249 (-25%) |
| Static prefix, roder repo workspace | 8,339 | 7,651 (-8.3%) |
| Turn 2: tokens that cannot hit the cache | 4,655 of 12,584 | 233 of 11,314 |
| Turn 3: tokens that cannot hit the cache | 4,723 of 12,652 | 218 of 11,382 |
| Turn 2 / turn 3 first differing input index | 0 / 0 | 1 / 3 |
| Spill growth per round (`seq 1 20000`, bytes/4) | +1,901 | +1,044 |
| Request size after six spilled rounds (bytes/4) | 20,155 | 14,665 (-27%) |
| `exec_command true` with `yield_time_ms=10000` | 10.0 s | 0.01 s |
| `exec_command true`, default yield | 1.0 s | 0.01 s |
| `shell` timeout: partial output kept | none | all lines, plus a `Timeout:` line |
| `shell` `sleep 30 & echo started` (timeout 3 s) | 3.0 s, timed out, output lost, job killed | 0.22 s, completed, job alive |
| `shell` with `timeout_seconds=86400`: clamp visible to model | no | `Timeout: 600 s (requested 86400 s; max 600 s)` |
| `unified_exec` poll with empty input | error | works |
| Offline evals, interactive (pass/fail/harness error/timeout) | 60/6/6/2 | 60/6/6/2, no fixture changed |
| Offline evals, `--profile eval` | 59/8/6/1 | 59/8/6/1, no fixture changed |
| Offline model-profile evals (`--profiles all`) | 8/8 | 8/8 |

The tool schema saving is smaller than trimming alone gives (-359 tokens): the
command-tool change adds 97 tokens of factual schema text (default yield, early
return, empty-input polling).

## Adopted Improvements

### 1. Command tools return on exit and report timeouts (`roder-tools`)

FreeHand's polling failure showed that a tool which always waits its full timeout
teaches the model to poll. `exec_command`, `write_stdin` and `unified_exec` now
return as soon as the process exits instead of sleeping for the whole yield (the
250 ms settle for trailing output is kept). `unified_exec` can poll with empty
input. `shell` waits for process exit rather than pipe EOF, so `cmd &` no longer
blocks until the timeout and its background job survives. On timeout `shell`
keeps the output captured so far (the last 1 MiB per stream), and its text gains a
`Timeout:` line whenever the call timed out or its timeout was clamped or
shortened by the turn deadline. Measured: see the command-tool rows above (five
runs each when the item was reviewed, three on the integrated tree, all
consistent).

### 2. Per-turn context sits after history (`roder-core`)

FreeHand keeps history append-only. Roder now lays each request out as
`[stable blocks] + [prior turns] + [this turn's blocks] + [user message]`. Stable
blocks are the skills index, other instructions, repository facts and prior
summaries; per-turn blocks are entry-point hints, invoked skill bodies, memory,
knowledge and retrieved documents. A new turn no longer rewrites the request
ahead of the whole history: in the three-turn capture the uncacheable part of
turn 2 fell from 4,655 to 233 tokens and turn 3 from 4,723 to 218. The first
difference is still at index 1 on turn 2, because the previous turn's per-turn
blocks are not persisted; persisting them with a provenance tag is a follow-up.
Real-traffic cache share needs data from after rollout (46.1% turn-first cached
share before, n=195).

### 3. Goal developer instructions stay byte-stable (`roder-core`)

FreeHand keeps numbers out of the static prompt. The goal text in developer
instructions now carries only the budget and a pointer to `get_goal`; it no longer
renders tokens used, tokens remaining or elapsed time. Across five rounds of usage
accounting the real renderer now produces 1 distinct developer string instead of a
new one every round (the old text first differed at character 733). Continuation
messages and the budget-limit steer still carry a snapshot of live usage. The
effect on websocket incremental requests inside a goal (0 of 2,084 before) needs a
goal thread recorded after rollout.

### 4. Test fixtures and eval-only tools leave the default tool list (`roder-tools`, `roder-extension-host`, `roder-core`, `roder-tui`, `roder-ext-claude-code`)

The paper ties prefix size to cost. `echo` is no longer installed by default,
`media_generate_video` (a deterministic offline test tool) is removed, and
`task_ledger_update` and `verification_review` are advertised only under the Eval
runtime profile, where the ledger and verification gate actually run. They stay
registered for dispatch. Default tools: 41 to 37.

### 5. Instruction presets follow the tools and mode in use (`roder-core`, `roder-skills`)

FreeHand's prompt is about 350 tokens and reports that prescriptive presets help
only weaker models. Three changes:

- ultra-capable models (for example gpt-6.2-sol) get the 346-token Codex V2
  agent-control workflow only when delegation is proactive (Ultra effort, ultra
  mode or swarm); otherwise they get the 31-token explicit-request-only line, and
  only when `spawn_agent` is on the request (-346 tokens per request at default
  effort; measured by tokenizing the constants, since no live capture of these
  providers was possible);
- discovery, file-editing and `subscribe_event` guidance moved from the base
  prompt into developer instructions and is added only when those tools are on
  the request (shell-only: 868 to 544 instruction tokens; default tool set
  unchanged);
- the skills index states the `$name` / `${name}` syntax once on the opening tag
  (1,673 to 1,249 tokens for 17 skills).

### 6. Notices state facts and keep the tail (`roder-core`)

FreeHand's feedback reports numbers, never advice. Truncation markers now say
only what was cut, with exact counts. Outputs over 200 lines keep the first 80 and
the last 120 lines. Spilled outputs keep a tail-biased 1,000 + 2,000 character
excerpt instead of 6,000 characters. Pruned outputs become a factual line with the
tool name, bytes and lines. Spill growth fell from +1,901 to +1,044 tokens per
round. The target of 1,000 or fewer was missed: the fixed artifact header, JSON
escaping of newlines and the function call item push a 3,000-character excerpt
just over it. Over the local thread corpus the counterfactual re-send of spilled
excerpts falls from 130.5M to 70.6M tokens (-46%).

### 7. Opt-in per-round meter (`roder-core`, `roder-config`, `roder`)

This is FreeHand's central mechanism, adapted to stay cache-safe. With
`[context] meter = true`, the last tool result of each tool round gets one line
such as `[meter] round 7 ctx 184K/500K thread in 2.4M 93% cached turn 14m`. It
lives only in the turn's in-memory transcript, is stripped before compaction,
and never reaches storage, so later turns never see it. On the integrated tree the
line costs 23 to 25 tokens in the spill capture, and all six consecutive
meter-on requests were exact prefix extensions of the previous one. With the
meter off, a scripted three-round turn produced byte-identical requests to the
parent commit (checked when the item was reviewed). On a real 2,709-round thread
the estimated prompt overhead is about 2.0 to 2.1% of prompt tokens, almost all
of it cache reads. It has no cost field, because Roder has no price source. It is
off by default because FreeHand's gains come together with self-management of
context, which Roder does not have yet.

## Round 2

Round 2 took six items from the iteration 1 follow-ups and audit, each reviewed
on its own and then integrated. All numbers below were re-measured on the
integrated tree with a release build, against a release build of the parent
commit (base) and a build of iteration 1, using the methods above. Two methods
were re-run on a different workspace than in iteration 1, so their base and
iteration 1 columns differ from the table above: the three-turn capture uses a
small workspace with an `AGENTS.md` and two skills, and the spill capture runs
with the meter off.

| Metric | Base | Iteration 1 | Round 2 |
| --- | ---: | ---: | ---: |
| Default tools advertised (GPT/patch profile) | 41 | 37 | 35 |
| Tool schema tokens (default) | 5,692 | 5,430 | 4,101 |
| Instructions tokens (default) | 868 | 866 | 832 |
| Static prefix, default empty workspace | 6,640 | 6,358 | 4,995 (-25% vs base) |
| Static prefix, shell-only allowlist | 1,069 | 770 | 770 |
| Eval profile: tools / tool tokens / static prefix | 41 / 5,692 / 6,793 | 39 / 5,681 / 6,759 | 37 / 4,352 / 5,396 |
| Static prefix, roder repo workspace | 8,339 | 7,651 | 6,288 (-25% vs base) |
| Turn 2 / turn 3: tokens that cannot hit the cache | 1,888 / 1,968 | 233 / 230 | 224 / 221 |
| Turn 2 / turn 3: previous request tokens not reused | 1,805 / 1,888 | 150 / 150 | 1 / 1 (closing `]`) |
| Turn 2 / turn 3 first differing input index | 0 / 0 | 1 / 3 | 3 / 6 (end of previous request) |
| Turn-first requests eligible for websocket incremental mode | 0 of 2 | 0 of 2 | 2 of 2 |
| Spill growth per round (`seq 1 20000`, bytes/4) | +1,897 | +1,039.5 | +974.5 |
| Spill growth per round (o200k tokens) | ~3,134 | ~1,702 | ~1,609 |
| Request after six spilled rounds (bytes/4) | 19,730 | 14,275 | 12,201 (-38% vs base) |
| Spill artifact for `seq 1 20000` | last 24 KB | last 24 KB | all 108,957 bytes |
| Verification gate, scripted 200-call eval turn | 20 prompts, 150,786 tokens | same | 2 prompts, 828 tokens |
| Failure nudges, 100-failure interactive turn | 20 prompts, 1,080 tokens | same | 1 notice, 24 tokens |
| Meter line, custom Responses provider (500K window) | no meter | `ctx 8K` | `ctx 6K/500K` |
| Tool-guidance names not on the wire (default) | no guidance | 5 of 6 | 0 of 4 |
| Local compactions, custom Responses provider, 16K window, 24 rounds | 0 | 0 | 1 |
| Offline evals, interactive (pass/fail/harness error/timeout) | 60/6/6/2 | 60/6/6/2 | 60/6/6/2, no fixture changed |
| Offline evals, `--profile eval` | 59/8/6/1 | 59/8/6/1 | 59/8/6/1, no fixture changed |
| Offline model-profile evals (`--profiles all`) | 8/8 | 8/8 | 8/8 |

The nudge rows come from `crates/roder-core/tests/nudge_budget.rs` (set
`NUDGE_DUMP_DIR` to dump the injected text), run on the integrated tree and on
an export of iteration 1 with the same test added; iteration 1 did not change
these nudges, so base equals iteration 1. Tokens are `o200k_base`.

### 8. Spilled exec output keeps the whole output (`roder-api`, `roder-tools`, `roder-core`)

FreeHand keeps large content on disk behind a pointer. Before, a spilled
`exec_command` result's artifact held only the 24 KB tail the tool kept for the
model, so the start of a long build log was unreachable. Command tools now pass
their full captured text (up to the 1 MiB buffer) to the runtime under
`TOOL_RESULT_FULL_TEXT_KEY`; the runtime removes it from the result before
hooks, events, storage and the provider see it, and spills it to the artifact.
The spill excerpt head shrank from about 1,000 to 700 characters. When the
model asked for a small `max_output_tokens`, the inline excerpt is the tool's own
short tail, so it never sees more than it asked for (907 characters including
the header and artifact reference, where an unreviewed version gave 3,164).
Spill growth is now +974.5 bytes/4 per round, meeting the 1,000 target.

### 9. Smaller tool schemas and fewer always-on tools (`roder-tools`, `roder-core`, `roder-api`, `roder-ext-plan-mode`)

The largest tool descriptions now state what the tool does, its parameters and
limits, without workflow advice; shared parameter text is worded once; unused
`x-roder` retrieval metadata is no longer sent. `exit_plan_mode` is advertised
only to threads in plan mode (switching mode already changes the developer
instructions, so this costs no extra cache miss), and `media_generate_image`
only when a real image provider is configured. Tool schema tokens fell from
5,430 to 4,101 (-24.5%). Twelve tools, including every command and edit tool,
are byte-identical.

### 10. Bounded verification gate and failure nudges (`roder-core`, `roder-config`, `roder`)

The verification gate used to re-prompt after every unverified answer, and its
prompt grew about 245 characters per tool call; a scripted 200-call eval turn
injected 20 prompts and 150,786 tokens. It now prompts at most twice per turn
with a bounded prompt (first 10 files and gaps, tool counts, latest calls), then
lets the turn end. A failure streak gets one factual notice (`The last 5 tool
calls failed. 5 of 128 allowed tool failures used this turn.`) instead of a
prescriptive prompt every 5 failures. `[reliability] continue_on_failure_limit`
now also applies to interactive turns when set.

### 11. Custom providers' context windows and wire-name guidance (`roder-api`, `roder-core`, provider extensions)

Iteration 1 follow-ups 7 and 8. A custom provider's `context_window` reaches the
runtime whatever its protocol, so the meter shows the window and local
compaction has a threshold (90% of the window unless configured). Tool guidance
now names tools through `InferenceEngine::tool_wire_name`, so it says
`discovery_list` where the model sees `discovery_list`, and no longer names edit
tools the request does not carry. Guidance tokens fell from 174 to 152 (default)
and 140 (GPT/patch profile) when reviewed.

### 12. Per-turn context blocks are persisted (`roder-api`, `roder-core`, stores, `roder-app-server`)

Iteration 1 follow-up 4. Per-turn context blocks are saved with their turn,
tagged with their origin, and replayed in place on later turns, so each
turn-first request starts with the whole previous request. They are hidden from
every user-facing surface (item stream, `thread/read`, history index, titles,
message counts). Compaction keeps the active turn's blocks with its prompt and
leaves blocks out of local summaries. Turn-first requests now share all but the
closing bracket of the previous request and qualify for websocket incremental
mode. Measured on its own, the change makes turn-first requests slightly
larger (8,995 to 9,135 tokens on turn 2, 9,075 to 9,355 on turn 3) because
earlier turns' blocks now stay in history, but that part is cacheable.

### 13. Local compaction summarizes the whole head (`roder-core`)

Local LLM compaction sent only the oldest 70% of the pre-suffix history to the
summarizer, so the newest 30% of earlier turns was dropped from both the summary
and the retained window. The summarizer now sees all of it. In a simulation over
50 local threads (113 compactions), head coverage rose from 76.1% to 100% and
dropped items fell from 2,224 (302K estimated tokens, 15 user messages) to 0.
The summary prompt is about 42% larger.

### Remaining Gaps After Round 2

- **Little live evidence.** The first live paired A/B is in the next section:
  15 pairs with the meter off, where every run passed. The meter, the gate's
  `prompt N of 2` wording and the failure notice were not exercised, and the
  pass rate could not discriminate between the arms.
- **Compaction cannot shrink a single long turn.** The retained suffix starts at
  the latest user message, so within one turn it is the whole turn. With a 16K
  window the custom-provider run compacted once, but the next request grew
  from 24,188 to 26,171 bytes/4 instead of shrinking, because the summary is
  added in front of everything. FreeHand-style long single-turn tasks need a suffix that can cut
  inside a turn, or model-driven context management.
- The compaction overflow retry drops the oldest half of the head, which loses
  the original task, and is slightly more likely now that the summarizer sees
  the whole head.
- The Claude Code backend's allowed-tools list still compares unsanitized names
  (`mcp__roder__discovery.list`); dotted Roder tools may be denied there.
- The context retrieval router still writes `discovery.search` and
  `discovery.read` into per-turn context blocks.
- A Chat provider's window is stored in two runtime maps; merge them.

## Live A/B (Codex gpt-6.2-sol)

The first live, paired comparison. Base is the release build of the parent
commit (`roder-base`, 41 tools). New is the release build of the round 2
integrated tree (`roder-new`, 35 tools). Both used the default config with the
meter off.

**Method.** The harness is `evals/live-ab/` (see its README). It has five
throwaway tasks:

- `bugfix`: an ordinary fix.
- `slow-ci`: `./ci.sh` takes about 45 s.
- `noisy-log`: a 3,000-line, 170 KB test log whose failure is at the end.
- `two-turn`: `exec`, then `exec resume`.
- `refactor`: extract a helper across four files.

Each task ran 3 times on each arm, 30 runs in all, on 2026-12-08 between 06:48
and 07:21 UTC. Each run had its own HOME, config and data dir, and used the
Codex provider with `gpt-6.2-sol` at reasoning `high`, in bypass mode, on a
ChatGPT subscription. Runs went one at a time, in the counterbalanced order
from `schedule.py`. Both arms of a (task, rep) pair ran back to back, and the
arm that went first alternated, so API speed drift hits both arms of a pair
alike. No run timed out, failed to exec or was retried.

A run passes when:

- the visible and hidden tests pass;
- the protected files are unchanged;
- for `refactor`, a structural check passes.

Token counts are what the provider reported. For each model call the harness
takes the last `Usage` event, and the totals match the `turn.completed` usage
from `roder exec --json`.

Each metric gets a two-sided, exact paired sign-flip permutation test over the
15 (task, rep) pairs (2^15 sign assignments). The p-values are not corrected
for the 16 metrics tested. With a Bonferroni threshold of 0.003, only uncached
input and peak prompt hold up.

The tasks differ in size: `slow-ci` uses about 2.5 times the tokens of the
others. The table therefore also gives the geometric mean of the per-pair
new/base ratio, with the same test applied to the log ratios.

Raw data, with no paths, host names or secrets:

- `evals/live-ab/results/live-ab-2026-12-08-runs.jsonl`: one record per run.
- `evals/live-ab/results/live-ab-2026-12-08-calls.jsonl`: per-call prompt,
  cached and completion tokens.
- `evals/live-ab/results/live-ab-2026-12-08-report.md`: the `analyze.py` output.

| Metric (per run) | Base mean ± SD | New mean ± SD | Paired diff ± SD | Change | p | Ratio (geo.) | p (log) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Pass rate | 15/15 | 15/15 | 0 | 0 | 1.0 | - | - |
| Input tokens | 91,135 ± 45,050 | 82,935 ± 50,637 | -8,200 ± 38,442 | -9.0% | 0.45 | 0.88 | 0.073 |
| Cached input tokens | 62,157 ± 37,514 | 60,049 ± 44,449 | -2,108 ± 40,792 | -3.4% | 0.84 | 0.93 | 0.50 |
| Uncached input tokens | 28,978 ± 10,297 | 22,886 ± 8,672 | -6,092 ± 4,086 | **-21.0%** | **0.0002** | 0.78 | 0.0001 |
| Cached share of input | 0.662 ± 0.085 | 0.699 ± 0.067 | +0.038 ± 0.087 | +5.7% | 0.11 | - | - |
| Peak prompt tokens | 14,037 ± 730 | 12,205 ± 777 | -1,832 ± 557 | **-13.0%** | **0.0001** | 0.87 | 0.0001 |
| Output tokens | 1,360 ± 417 | 1,307 ± 446 | -54 ± 223 | -3.9% | 0.36 | 0.95 | 0.31 |
| Model calls | 7.20 ± 3.36 | 7.53 ± 4.21 | +0.33 ± 2.99 | +4.6% | 0.86 | 1.02 | 0.81 |
| Tool calls | 6.40 ± 3.29 | 7.40 ± 4.45 | +1.0 ± 3.5 | +15.6% | 0.33 | 1.10 | 0.38 |
| Empty-input polls (`write_stdin`) | 1.00 ± 2.30 | 1.33 ± 3.46 | +0.33 ± 2.61 | +33% | 1.0 | - | - |
| Tool result chars | 6,682 ± 2,560 | 6,004 ± 2,120 | -678 ± 1,256 | -10.2% | 0.043 | 0.91 | 0.046 |
| Wall time (s) | 69.9 ± 47.8 | 59.2 ± 33.5 | -10.7 ± 17.1 | -15.3% | 0.016 | 0.88 | 0.024 |
| Compactions | 0 | 0 | 0 | - | - | - | - |
| `two-turn` turn-2 first-call cached share (n=3) | 0.748 ± 0.002 | 0.599 ± 0.221 | -0.149 ± 0.223 | - | 0.25 | - | - |

| Task (means over 3 reps) | Input tokens base / new | Uncached base / new | Model calls base / new | Wall s base / new |
| --- | ---: | ---: | ---: | ---: |
| `bugfix` | 61,422 / 52,508 | 18,969 / 15,004 | 5.0 / 5.0 | 38.8 / 31.1 |
| `slow-ci` | 165,571 / 161,209 | 43,288 / 33,636 | 12.7 / 14.0 | 157.9 / 118.6 |
| `noisy-log` | 68,648 / 61,483 | 24,275 / 17,152 | 5.3 / 5.7 | 37.1 / 43.5 |
| `two-turn` | 102,209 / 93,553 | 35,948 / 31,515 | 8.3 / 8.7 | 71.6 / 66.4 |
| `refactor` | 57,825 / 45,922 | 22,412 / 17,122 | 4.7 / 4.3 | 44.2 / 36.4 |

**What it shows.**

- **The smaller static prefix reaches the wire.** Every first request is 1,673
  provider tokens smaller (base 10,848 to 10,898, new 9,175 to 9,225, the same
  on every run). Peak prompt falls by 1,832 ± 557 tokens, and all 15 pairs go
  the same way. This matches the offline static-prefix saving (6,640 to 4,995
  `o200k` tokens).
- **Uncached input falls by 21%.** This is the cost-relevant number, since
  cached input is billed at a discount. It is the most consistent result:
  14 of 15 pairs are lower, and the exception is +2,024 tokens on `two-turn`
  rep 1.
- **Total input falls by 9%, but that is not significant.** The paired
  differences are dominated by `slow-ci`, where the number of model calls
  depends on how often the model polls. One new run polled 13 times (20 model
  calls, 236K input) against 4 for its base pair.
- **Wall time is about 15% lower** (p = 0.016, paired, same time window). It is
  still not established: the p-value is uncorrected, wall time also depends on
  backend latency, and most of the gain comes from `slow-ci` (-39 s per run).
  `noisy-log` was slower on new (+6 s).
- **Behaviour changed only at the edges.** Output tokens, model calls and
  polling did not change measurably. New issued 16% more tool calls (p = 0.33),
  mostly `read_file` in `noisy-log` rep 3 and `two-turn` reps 1 and 2. In base,
  one `bugfix` run used `shell` five times and one `slow-ci` run called
  `verification_review`; new no longer advertises either tool by default.
- **Polling did not change.** The model chose `yield_time_ms = 1000` as its
  median yield on every `slow-ci` run in both arms. The early-return change
  cannot reduce polls when the model asks for one-second yields. This agrees
  with the offline finding that models pass `yield_time_ms=1000` explicitly.

**What it does not show.**

- **Pass rate.** All 30 runs passed. These tasks are too easy to tell the arms
  apart, so this says only that new did not break the basic loop. It is not
  evidence about quality. A pass-rate comparison needs harder tasks and many
  more reps.
- **The meter, the gate and the failure notice.** The meter was off, and the
  verification gate and failure-streak notice did not fire in interactive
  mode. Round 2 items 10 and 11 remain unproven live.
- **The cross-turn cache gain.** The offline capture predicted that a second
  turn would leave about 224 tokens uncached on new versus about 1,900 on base.
  Live, the first request of `two-turn` turn 2 left about 3,000 tokens uncached
  on both arms:
  - base: 3,028, 3,105 and 3,057;
  - new: 3,034, 2,831, and 7,087 in rep 1.

  The next finding explains why.
- **Generality.** The results cover one model (`gpt-6.2-sol` through the Codex
  backend), one machine, 3 reps per task, and small tasks with 4 to 20 model
  calls. FreeHand's compounding effects (long single-turn tasks, compaction,
  spill growth over many rounds) are not reached at this scale.

**New finding: the provider cache lags about one round behind.** Within a
turn, the cached prefix grows in 128-token steps but trails the previous
request. For example, a 20-call `slow-ci` run on new reported these
(prompt, cached) pairs:

| Calls | Prompt | Cached |
| --- | ---: | ---: |
| 1 to 3 | 9,175, 9,371, 9,785 | 3,968, 7,808, 7,808 |
| 9 to 11 | 11,492, 11,580, 11,681 | 10,112, 10,368, 10,624 |

Once a turn is under way, each call reuses all of the previous request except
its last 0.9K to 1.2K tokens. Right after the first call the gap is 1.4K to
2K. Occasionally a call falls back to an earlier cached value (3,968 or the
first plateau), which looks like a cache miss on another backend shard.

Measured as consecutive calls in the same turn, the part of the previous
request that the next call did not get from cache was:

| Arm | Mean share reused | Not reused, median | Not reused, mean | Call pairs |
| --- | ---: | ---: | ---: | ---: |
| Base | 0.748 | 2,007 tokens | 3,048 tokens | 90 |
| New | 0.794 | 1,417 tokens | 2,179 tokens | 95 |

These are tokens the model had already seen, paid for again uncached on every
call. The same lag is consistent with the roughly 3,000 uncached tokens at
the start of turn 2 on both arms.

On the Roder side, the round 2 spill capture (custom Responses provider, six
tool rounds in one turn) shows every request's `input` as a pure extension of
the previous one on both binaries, with identical instructions and tools. So
the lag is either in the Codex provider's request path or on the backend.

Candidates:

- the newest round (reasoning item, tool call and tool result) is serialized
  or rendered differently once it is no longer the tail of the input, for
  example encrypted reasoning;
- the backend does not cache the tail of each request.

A multi-round capture of the Codex provider's request bodies would tell these
apart. Round 3 did this; see item 14.

Cross-run hits on a first request also stop at 3,968 tokens on both arms. That
may be per-run content, such as the workspace path, which includes a timestamp
in this harness.

If the lag is on the client side, closing it would save about 1.4K (new) to
2K (base) uncached tokens per call, the median per call. That is about as much
as the whole static-prefix trim saves per call. It is now the top follow-up
below.

## Round 3

Round 3 took the cache lag from the live A/B and the two compaction gaps left
after round 2. Each item was built on its own, then integrated, tested and
re-measured on a release build (`roder-r3`) with the methods above. The live
A/B with harder tasks and a meter arm is a separate run and is not reported
here.

### 14. Codex requests keep the turn's sticky route (`roder-ext-openai-responses`)

**Finding: the lag is on Roder's side, and sticky routing alone does not
close it.** The Codex backend expects the client to send back an opaque
`x-codex-turn-state` token so that the requests of one turn keep the same
route. The Codex CLI's client
(`codex-rs/core/src/client.rs`) treats this as a contract: take the token the
server reports at the start of a turn, send it on every later request of that
turn (in `client_metadata` on WebSocket `response.create`, as a header on HTTP
and on reconnects), and never send it in another turn.

Roder only looked for the token in the WebSocket handshake response and never
sent it back. Evidence, from a live `bugfix` run with a wire log
(`RODER_RESPONSES_WIRE_LOG`, added in this round) on a round 2 build:

- The handshake response carries no `x-codex-turn-state` header. The token
  arrives in a `codex.response.metadata` event.
- None of the five `response.create` requests carried `client_metadata`.
- Requests 2 to 5 were already incremental (`previous_response_id` plus one
  new item), and `instructions`, `tools`, `prompt_cache_key` and every other
  field were identical on every request. So the lag cannot come from Roder
  re-serializing earlier items differently, which rules out the first
  candidate in the Live A/B section.
- The provider's per-item usage attribution shows the cached prefix moving
  backwards within the turn, which looks like a different backend: the tool schemas
  were cached for 3,968, then 3,712, then 7,808, then all 8,097 tokens, and
  call 5 fell back from 9,856 to 7,808 cached tokens although call 4's whole
  input was a prefix of it.

The backend is not the cause. The Codex CLI's own session logs on this
machine since 2026-12-01 (token counts only) show near-complete reuse on the
same backend and model:

| Client, model | Call pairs in one turn | Previous request not reused, median | Pairs with more than 1,000 not reused |
| --- | ---: | ---: | ---: |
| Codex CLI, `gpt-6.2-sol` | 488 | 141 tokens | 1.4% |
| Codex CLI, `gpt-6.1-sol` | 9,669 | 191 tokens | 0.1% |
| Roder round 2, `gpt-6.2-sol` (live A/B) | 95 | 1,417 tokens | 84% |
| Roder base, `gpt-6.2-sol` (live A/B) | 90 | 2,007 tokens | 100% |

**Fix.** The session keeps the first token the server reports in a turn (from
a metadata event or a handshake header), sends it in `client_metadata` on every
later `response.create` of the same turn and as a handshake header if the
socket reconnects inside the turn, and drops it when the turn ID changes.
Native compaction requests in the turn carry it too. The HTTP fallback path
does not capture or send it yet.

**Live check: the fix alone does not close the lag.** Six paired runs on
2026-12-08 (21:10 to 21:20 UTC), round 2 against round 3, back to back:
`slow-ci` twice with the order swapped, and `bugfix` once. All six passed. The
wire log confirms that round 3 sent the token on every request after the
first of each turn (33 of 33).

| Arm | Call pairs | Mean share reused | Not reused, median | Not reused, mean | Pairs with more than 1,000 not reused | Falls back to 3,968 cached |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Round 2 | 31 | 0.807 | 1,371 | 2,036 | 87% | 3 |
| Round 3 | 33 | 0.834 | 1,179 | 1,815 | 73% | 2 |

The difference is within noise at this size, and the shape is unchanged:
the cache still trails by about one round and still falls back to the 3,968
or 7,808 plateau. So sticky routing is part of the Codex contract that Roder
now meets, but the main cause is something else the Codex CLI sends and
Roder does not. Candidates, none tested yet:

- the rest of Codex's `client_metadata` (session, thread, window and turn
  IDs, installation ID);
- WebSocket handshake headers (`originator`, `x-codex-window-id`,
  `x-codex-beta-features`, account ID);
- the routing-affinity cookies the handshake response sets, which the Codex
  CLI keeps and Roder drops;
- Codex's separate upload of large tool results (`tool_results` on
  `response.create`).

The wire log makes each of these a small, cheap live test.

A side finding from the same attribution data: the 896-token `instructions`
field reported 0 cached tokens on every call, even when every input item after
it was cached. Round 3 left this alone on the belief that the Codex CLI sends
instructions the same way. It does not; round 4 (item 17) found this to be
the main cause of the lag.

### 15. Local compaction can shrink a long single turn (`roder-core`)

The retained window used to be the whole active turn, so compacting inside a
long single turn only put a summary in front of it. Now, when the active turn
is larger than a quarter of the compaction threshold, the cut moves inside the
turn:

- the summarizer sees everything before the turn, the turn's prompt, and the
  turn's older tool rounds;
- the window keeps the turn's context blocks, its prompt and any steering
  messages verbatim, followed by the newest rounds that fit a quarter of the
  threshold (at least the newest round);
- a cut is only placed where every tool call before it has its result, so a
  call is never separated from its output, including parallel calls and
  native calls inside provider envelopes;
- a later compaction in the same turn is allowed (the usual hysteresis still
  applies) and summarizes the previous summary with the next older rounds.

The deterministic fallback summary covers exactly the summarized items when
the cut is inside the turn.

Measured with the scripted 16K-window capture (custom Responses provider,
`context_window = 16384`, meter on, the model runs `seq 1 20000` every round).
Sizes are `o200k` tokens of the whole request body; the capture server never
rejects a request, so the sizes can exceed the window.

| 16K window, one turn | Base | Iteration 1 | Round 2 | Round 3 |
| --- | ---: | ---: | ---: | ---: |
| Local compactions in 24 rounds | 0 | 0 | 1 | 1 |
| Request before the compaction | - | - | 34,648 | 34,640 |
| Next request after it | - | - | 36,995 | 12,892 (-63%) |
| Largest request in 24 rounds | 81,881 | 47,834 | 43,475 | 34,640 (-20% vs round 2) |
| Request at round 24 | 81,881 | 47,834 | 43,475 | 19,382 (-55%) |
| Local compactions in 48 rounds | - | - | 1 | 3 |
| Largest / last request in 48 rounds | - | - | 82,358 / 82,358 | 34,649 / 12,770 |
| Items in the window after compaction | - | - | 40 | 10 |

In round 3 the window after each compaction is the summary, the prompt and
the three newest rounds, with every call paired with its output, and the
task prompt is in both the window and the summary. The summary request is
larger (8,502 tokens instead of 215) because it now covers the turn's older
rounds rather than only earlier turns.

Compaction still triggers late with this output. The threshold uses Roder's
chars/4 estimate, which counts the 34,640-token request as about 15K tokens:
digit-heavy output tokenizes at roughly two characters per token. See the
remaining gaps.

### 16. Overflow retries keep the task (`roder-core`)

When the summary request itself exceeded the provider's prompt limit, the
retry dropped the oldest half of the history, which removes the original task
first. It now halves the summarizer's input from the middle, up to three
times. Older tool outputs become size notes first; if that is not enough,
older assistant, reasoning and tool items are left out, oldest first. Every
user message and previous summary stays, the newest third of the target size
stays complete, and the summary prompt says what was left out, with counts
(`Left out of the history below to fit this request: 9 older tool outputs
replaced by size notes.`). Every attempt is fitted from the original head, so
the counts are exact. Custom Chat providers keep their deterministic
fallback.

The separate context-limit recovery for a turn's own request used to delete
the item just before the latest user message on its second attempt, which
could be any tool result or assistant message in the middle of the turn. It now replaces older
tool outputs with size notes, or, when there are none, keeps the last 16 KB of
the newest round's outputs. Nothing is removed, so calls stay paired.

`compaction::head_coverage_tests::oversized_summary_retry_keeps_the_original_task`
rejects any summary prompt over three quarters of the full head: the retry
fits, contains the first turn's task and states what was left out. With the
old retry, the first task was in the dropped half.

### Round 3 Measurements

All rows were re-run on 2026-12-08 against release builds of base, round 2
and round 3 with the same scripts, except the iteration 1 column, which comes
from earlier captures with the same method. The roder repo row uses today's
workspace, which differs from the one in the earlier tables.

| Metric | Base | Iteration 1 | Round 2 | Round 3 |
| --- | ---: | ---: | ---: | ---: |
| Default tools / tool schema tokens | 41 / 5,692 | 37 / 5,430 | 35 / 4,101 | 35 / 4,101 |
| Static prefix, default empty workspace | 6,640 | 6,358 | 4,995 | 4,995 |
| Static prefix, shell-only allowlist | 1,069 | 770 | 770 | 770 |
| Eval profile: tools / tool tokens / static prefix | 41 / 5,692 / 6,793 | 39 / 5,681 / 6,759 | 37 / 4,352 / 5,396 | 37 / 4,352 / 5,396 |
| Static prefix, roder repo workspace (today) | 8,233 | - | 6,182 | 6,182 |
| Turn 2 / turn 3: tokens that cannot hit the cache | 1,888 / 1,968 | 233 / 230 | 224 / 221 | 224 / 221 |
| Turn 2 / turn 3: previous request tokens not reused | 1,805 / 1,888 | 150 / 150 | 1 / 1 | 1 / 1 |
| Turn-first requests eligible for websocket incremental mode | 0 of 2 | 0 of 2 | 2 of 2 | 2 of 2 |
| Spill growth per round (o200k tokens, 6 rounds) | 3,115 | 1,685 | 1,591 | 1,589 |
| Request after six spilled rounds (bytes/4) | 20,154 | 14,664 | 12,547 | 12,547 |
| 16K window, 24 rounds: next request after compaction (o200k) | no compaction | no compaction | 36,995 | 12,892 |
| 16K window, 24 rounds: largest request (o200k) | 81,881 | 47,834 | 43,475 | 34,640 |
| Summary overflow retry keeps the first task | no | no | no | yes |
| Offline evals, interactive (pass/fail/harness error/timeout) | 60/6/6/2 | 60/6/6/2 | 60/6/6/2 | 60/6/6/2, no fixture changed |
| Offline evals, `--profile eval` | 59/8/6/1 | 59/8/6/1 | 59/8/6/1 | 59/8/6/1, no fixture changed |
| Offline model-profile evals (`--profiles all`) | 8/8 | 8/8 | 8/8 | 8/8 |

Round 3 does not change the request surface: tools, instructions and the
multi-turn layout are identical to round 2, so those rows match exactly. The
spill rows differ from the round 2 table by about 2% because they were re-run
with the meter off on a fresh workspace; base, round 2 and round 3 were run
the same way.

### Remaining Gaps After Round 3

- **The provider cache lag is still open.** Roder leaves a median of about
  1.2K to 1.4K tokens of the previous request uncached on each call, against
  about 140 for the Codex CLI on the same model. The cause is a request
  difference not yet found (item 14 lists the candidates). Round 4 (item 17)
  found and removed the part behind the median.
- **The Codex HTTP fallback does not carry the turn-state token.** Only the
  WebSocket path does. The Codex CLI also sends it as a header on HTTP.
- **Reloading after a mid-turn local compaction lost the retained window.**
  Fixed in round 4 (item 18). The summary is persisted after the turn's
  earlier items, and the next turn replays history from the latest summary, so
  the turn's prompt and the rounds the window kept were not replayed.
- **The compaction threshold uses a chars/4 estimate.** Closed in round 4
  (item 19).
- The overflow and in-turn retention budgets (a quarter of the threshold for
  retained rounds, three halvings for the summary input) are untuned.
- Round 2's remaining gaps on the Claude Code allowed-tools list, the context
  router's tool names and the duplicated Chat window map are still open.

## Live A/B Round 3 (harder tasks, 3 arms)

Same harness and model (`codex/gpt-6.2-sol`, Codex subscription login) as the
round-2 A/B, on five harder tasks under `evals/live-ab/tasks/hard/`:
`settle-logs`, `broken-toolchain`, `cascade-ci`, `wide-migration` and
`three-turn`. Arms: `base` (master `3c59f003`), `new` (round-3 release build,
default config) and `meter` (the same build with `[context] meter = true`).
That is 5 tasks × 3 reps × 3 arms = 45 runs. Within each (task, rep) the three
arms ran back to back in rotated order. The run started 2026-12-08 and
finished early on 2026-12-09 UTC, after the machine slept partway through.

Two runs had infrastructure problems:
- `meter/cascade-ci/rep3` failed in 3 s with a request error and was retried
  once.
- `new/cascade-ci/rep3` passed its check, but the CLI exited non-zero after a
  request error on its final call. It is kept as a pass.

The round-3 build was made before the post-integration review fixes (wire-log
file mode, the zero-threshold retention budget and the cheaper in-turn check).
None of those fixes changes what the model is sent on these tasks.

Per run, mean ± SD over 15 runs per arm. p is a two-sided exact paired
sign-flip permutation test over the 15 (task, rep) pairs, uncorrected; with
Bonferroni over 14 metrics the threshold is about 0.0036.

| Metric | base | new | meter | new − base (p) | meter − new (p) |
|---|--:|--:|--:|--:|--:|
| Pass rate | 15/15 | 15/15 | 15/15 | 0 | 0 |
| Input tokens | 218,564 ± 101,126 | 219,856 ± 112,413 | 241,973 ± 183,810 | +1,292 (0.95) | +22,117 (0.47) |
| Cached share of input | 0.735 ± 0.082 | 0.772 ± 0.073 | 0.763 ± 0.073 | +0.038 (0.15) | −0.009 (0.70) |
| Uncached input tokens | 56,652 ± 31,852 | 45,324 ± 16,830 | 47,848 ± 17,796 | −11,329, −20% (0.064) | +2,525 (0.52) |
| Peak prompt tokens | 24,819 ± 8,533 | 24,307 ± 8,899 | 25,534 ± 13,117 | −512 (0.62) | +1,228 (0.58) |
| Output tokens | 6,131 ± 3,686 | 6,604 ± 4,204 | 6,359 ± 4,406 | +473 (0.14) | −245 (0.42) |
| Model calls | 12.0 ± 3.7 | 12.9 ± 4.3 | 13.1 ± 5.0 | +0.87 (0.40) | +0.27 (0.87) |
| Tool calls | 11.1 ± 3.9 | 12.8 ± 4.7 | 14.3 ± 8.8 | +1.73 (0.16) | +1.53 (0.53) |
| Empty-input polls | 1.07 ± 2.05 | 0.93 ± 2.09 | 0.67 ± 0.98 | −0.13 (0.88) | −0.27 (0.82) |
| Wall time (s) | 163 ± 79 | 167 ± 86 | 165 ± 92 | +3.8 (0.66) | −2.6 (0.72) |
| Compactions | 0 | 0 | 0 | 0 | 0 |
| Failure notices | 0 | 0 | 0 | 0 | 0 |

Per-call cache reuse within a turn (prompt tokens of a call minus that call's
cached tokens, compared against the previous request):

| Arm | Call pairs | Mean share reused | Not reused, median | Not reused, mean | Pairs with > 1,000 not reused |
|---|--:|--:|--:|--:|--:|
| base | 157 | 0.816 | 1,503 | 3,141 | 100% |
| new | 170 | 0.847 | 1,106 | 2,141 | 73% |
| meter | 176 | 0.853 | 1,086 | 2,054 | 69% |

What this shows:

- **The harder tasks still did not separate the arms on success.** All 45
  runs passed. None of these tasks is hard enough for `gpt-6.2-sol` to fail
  within its cap.
- **Uncached input is about 20% lower on `new`, as in round 2** (−21%,
  p = 0.0002 there). Here the variance is larger and p = 0.064, so this round
  alone does not establish it. Uncached input was lower on `new` in four of
  the five tasks; `cascade-ci` was the exception.
- **The per-call cache lag shrank but did not close.** The median not reused
  per call fell from 1,503 tokens (base) to about 1,100 (new and meter), and
  base never reused the whole previous request. That matches the R3-1
  diagnostic runs. The Codex CLI's figure is about 140, so the root cause is
  still open (item 14).
- **The meter has no measurable effect here.** No metric moved between `new`
  and `meter` beyond noise. Total input on `meter` is dominated by one
  `wide-migration` run (760K tokens, 21 calls). Its uncached input is within
  noise of `new`.
- **Not exercised:** no run compacted (peak prompts of 18K–50K are far below
  the 450K limit), and no run hit five consecutive tool failures, so neither
  the round-3 compaction changes nor the failure notice were tested live. Even
  `broken-toolchain` produced at most two consecutive failing tool results.
  Exercising them needs a reduced context window applied fairly to all arms,
  or tasks long enough to reach the real limit.

Cleaned records: `evals/live-ab/results/live-ab-2026-12-09-hard-runs.jsonl`
and `live-ab-2026-12-09-hard-calls.jsonl`.

## Round 4

Three items: the Codex cache lag (17), resume after a local compaction (18)
and the compaction trigger (19). Each was measured on its own build; the
integrated tree is measured in Round 4 Measurements below.

### 17. Codex instructions travel in `input` (`roder-ext-openai-responses`)

**Root cause of the median lag: the Codex backend never serves the top-level
`instructions` field from its prompt cache.** In all 379 call pairs of the
round-3 wire logs, and in the 15 calls of three new round-3 runs,
`usage.attribution.request_fields.instructions` reports 0 cached tokens, while
the tool schemas and input items around it are cached. Roder sent its 896
tokens of stable instructions in that field, so every call paid for them
again. Taking that field out of the round-3 numbers moves the median "not
reused" from 1,103 to 207 tokens.

The Codex CLI stopped using the field on 2026-10-05 (openai/codex commit
`c9253c4977`, "Send base instructions as Responses input messages"): its base
instructions are the first `developer` message of `input`. A capture of Codex
CLI 0.174.0 against a local fake backend (`evals/live-ab/fake_codex_backend.py`,
no model call, shapes only) confirms it. On `gpt-6.2-sol` the request has no
`instructions` and no top-level `tools`; `input` starts with an
`additional_tools` item and the instruction message.

**Fix.** For the Codex provider, the stable instructions (system text,
developer instructions, the native-computer note) are one leading `developer`
input message with the same text, followed by the per-turn context message.
`instructions` is no longer sent to Codex. Other providers are unchanged:
OpenAI, xAI and SuperGrok keep the top-level field, OpenRouter and Fireworks
keep their `system` messages. The compacted window that native compaction
retains skips the leading instruction and per-turn context messages, for every
provider, so a replay after compaction sends each once. Before, the context
message of the compacted turn could stay in the window and be replayed beside
the current one.

**Live check** (2026-12-09, `bugfix` task, `codex/gpt-6.2-sol`, five model
calls per run; "not reused" is the previous request's input tokens minus this
request's cached tokens, so the previous response's output can make it
negative):

| Client | Runs | Call pairs | Not reused, median | Not reused, mean | Pairs with more than 1,000 not reused | Cached share of input |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Roder round 3 | 3 | 12 | 1,371 | 2,190 | 11 (92%) | 0.685 |
| Roder round 4 | 5 | 20 | 91 | 1,397 | 6 (30%) | 0.763 |
| Codex CLI 0.174.0 | 2 | 8 | 85 | 90 | 0 | 0.894 |

All ten runs passed. Round 3 and round 4 ran back to back with the order
swapped; the Codex CLI runs came afterwards with one round-4 run between them.
The Codex CLI's prompt is larger (about 24,500 tokens against 9,200), which is
why its cached share is higher even on equal reuse.

**What is still open: cold routes.** The median now matches the Codex CLI, but
the mean does not. In 6 of 20 round-4 pairs the request reused only an older
prefix: the roughly 3,700 to 3,970 tokens of tool schema that every thread
shares, or an earlier request of the same thread. The pattern looks like the
requests of one socket alternating between backends that each know only the
prefixes they served. It hit round 3 as well (3 of 12 pairs after taking out
the instructions), and it is specific to Roder: the two Codex CLI runs on
either side of an affected Roder run had none.

One follow-up was tested and not kept. A build that also sent the Codex CLI's
session identity (handshake headers `session-id`, `thread-id`,
`x-client-request-id` and `x-codex-routing-hint: model=<model>` in place of
`session_id`, and `session_id`, `thread_id` and `turn_id` in `client_metadata`
on every request) still had 3 of 8 pairs above 1,000 (median 790, mean 1,330,
two runs). That is too few runs to say it changed nothing, but it did not
close the gap, so the change was dropped.

Ruled out so far: re-serialized history (round 3) and the turn-state token
alone (round 3). Tested without a clear effect, on 8 pairs: the session headers
and IDs above. A backend-wide cache problem is unlikely, since the Codex CLI
runs in the same minutes had no misses, but that also rests on 8 pairs.
Cookies are not a candidate for a single socket: the Codex CLI only reuses the
handshake's affinity cookies for child (guardian and sub-agent) sockets.
Differences not yet tested, most plausible first:

- `x-codex-window-id` (`<thread>:<window number>`), sent as a handshake header
  and in `client_metadata`, with `x-codex-turn-metadata` and
  `x-codex-installation-id`;
- the Responses Lite request shape the Codex CLI uses on this model (tools as
  an `additional_tools` input item behind an internal flag);
- the warm-up request (`generate: false`, empty input) the Codex CLI sends
  when the socket opens;
- `reasoning.context: "all_turns"` with no summary, `text.verbosity`,
  `parallel_tool_calls: false`, and the `originator`.

The live budget for this item was 14 runs. Twelve reached the model (the ten
above and the two session-identity runs), and two Codex CLI launches hung
waiting on stdin before sending anything.

`evals/live-ab/wire_lag.py` prints these numbers from the wire logs of
`run.py --wire-log`.

### 18. A turn after a local compaction replays the retained window (`roder-api`, `roder-core`, `roder-ext-anthropic`, `roder-ext-cursor`)

A local summary is persisted after the items it keeps verbatim, and history
replay starts at the latest summary. Three cases lost history this way:

- a compaction in the middle of a turn: the next turn got the summary and
  the rounds saved after it, without the turn's prompt or the rounds the
  window had kept. With a cut inside the turn, those rounds were in neither
  the summary nor the replay;
- a compaction at the start of a turn: later turns lost that turn's prompt
  and context blocks, which are saved before the summary;
- `/compact`: the next turn got the summary alone, without the latest turn,
  although the reported size after compaction counted it.

Two changes:

- The stored compaction record carries the window it kept
  (`ContextCompactionRecord::retained_window`), as the native commit envelope
  already does. Replay rebuilds `[summary] + retained window + [items saved
  after the summary]`. The record inside a live window keeps the field empty,
  so providers and user-facing surfaces see one summary and no new items. The
  window is stored as sent, so tool outputs that pruning shortened in the
  window replay shortened, and every call keeps its result.
- Local compaction leaves the stable context head (skill index, workspace
  instructions, repository facts) in front of the summary instead of
  summarizing it. The next turn sends the head again ahead of the history,
  so without this the two requests differ from the first input item. It also
  means stable instructions stay in the window for the rest of a compacting
  turn, and the summary no longer spends tokens on them.

Measured with the two-turn loopback capture (custom Responses provider,
`context_window = 16384`, 23 scripted `seq 1 20000` rounds with one local
compaction, then `exec resume --last`), round 3 release build against the
round 4 build. Tokens are `o200k` over compact JSON.

| Two-turn capture | Round 3 | Item 18 build |
| --- | ---: | ---: |
| Turn 2 first request: first turn's prompt verbatim | no | yes |
| Turn 2 first request: tool rounds of turn 1's last request | 4 of 8 | 8 of 8 |
| First differing input item against turn 1's last request | 0 of 18 | 19 of 19 (none) |
| Turn 1's last request input tokens not reused by turn 2 | 14,069 | 0 |
| Turn 2 first request | 13,016 | 19,342 |
| Summary request | 8,496 | 8,432 |
| Summary item | 1,158 | 1,093 |
| Request after the compaction | 12,908 | 12,928 |
| Stored compaction event | 5.2 KB | 23.1 KB |
| Thread items shown to clients (`item_events.jsonl` lines) | 226 | 226 |

Turn 2's request is larger because it now carries what turn 1 was working
with; all of it is the previous request, so it is cacheable. The request after
the compaction grew by 20 tokens: the stable head (an 86-token skill index in
this empty workspace) stays, and the summary is 65 tokens smaller. In a
workspace with large stable instructions the window after a compaction is
larger by their size, which is what every turn-first request already carries.
The stored event grows by the retained window, at most about a quarter of
the compaction threshold when the cut is inside the turn. A prompt with
images is stored a second time in that record.

The 48-round single-turn capture from item 15 (16K window, meter on) is
unchanged in shape: three local compactions at the same rounds and the same
largest request on both builds; the last request is 85 bytes/4 larger
(11,554 to 11,639) because the stable head stays in the window.

Offline evals are unchanged fixture by fixture (60/6/6/2 interactive,
59/8/6/1 with `--profile eval`, 8/8 model profiles).

Two things the review of this change found and fixed:

- The Anthropic and Cursor providers dropped every item ahead of a local
  summary. With the stable head leading the history that is the head itself,
  so skill index and workspace instructions were already missing from their
  requests on turns after a compaction, and would have been missing for the
  rest of a compacting turn as well. Both now send the whole window.
- `/compact` stored its summary under the turn id the client sent. The TUI
  sends the same id every time, and stored turns replay in the order they
  started, so a second `/compact` put its summary ahead of the turn it kept:
  with the retained window that turn was replayed twice, tool call ids
  included. A summary stored under a new id also came after the result that
  closes a call a stopped turn left unanswered, so the kept call replayed
  without one. Manual compaction now stores the summary, and reports its
  events, at the end of the thread's latest stored turn.

Not measured: with the turn meter on, tool results saved after the summary
are stored without their meter line (meters are in-memory only), so the next
turn's request stops matching at the first of them. The captures above ran
with the meter off.

Not changed: forked and subagent threads still leave compaction records out
of the seeded history, and a native (provider) compaction still replaces the
window, including the stable head, until the next turn.

### 19. Compaction triggers on reported input tokens (`roder-core`)

The threshold check used four characters per token for the transcript alone.
It now anchors on the prompt tokens the provider reported for the latest
sampling request, which cover the whole request including instructions and
tool schemas, and adds the estimated change in the transcript since. The
change is scaled by what the last growth step cost in reported tokens per
estimated token, kept between 1 and 4. The hysteresis after a compaction and
the budget for rounds kept verbatim use the same calibrated tokens.

A thread with no reported usage keeps the plain estimate: the offline fake
provider, and the first request after a resume. The anchor is taken when a
response completes, and only for the provider and model it was measured
from; after a model switch the plain estimate stands until the next
response. A stream in which any usage event has `context_tokens` set (a
provider that runs its own agent loop, such as Claude Code, which also
reports each inner request without it) does not calibrate. The Chat
Completions prompt budget for custom providers still uses the plain
estimate.

Measured with the 16K-window capture of item 15 (threshold 14,745, 24
rounds of `seq 1 20000`). The capture endpoint now reports `o200k` input
tokens for each request, as a real provider would; sizes are `o200k` tokens
of the request body.

| 16K window, 24 rounds | Round 3 | Round 4 |
| --- | ---: | ---: |
| Request before the first compaction | 34,614 | 13,570 |
| Next request without the compaction (one more round, extrapolated) | about 36.2K | about 15.2K |
| Agent requests over the threshold | 16 of 24 | 0 of 21 |
| Largest request | 34,614 | 13,888 (-60%) |
| Local compactions | 1 | 4 |
| Summary requests, total tokens | 8,458 | 10,375 |
| All requests, total input tokens | 469,909 | 236,647 (-50%) |

The compaction notice in the round 4 run reads `~15K -> ~9K tokens`; the
request it replaced would have been about 15.2K tokens and the next one
sent was 9,012.

With the endpoint reporting no usage, round 4 matches round 3 (first
compaction after a 34,428-token request). With the endpoint reporting
bytes/4, as the round 2 and 3 capture server did, the first compaction comes
after an 18,448-token request, which that endpoint reports as 14,275: the
trigger follows whatever the provider reports. Offline evals are unchanged
(156 outcomes identical to round 3).

Replayed over the wire logs of the live Codex runs (403 consecutive request
pairs from 42 runs), the calibrated estimate of the next request is off by
503 tokens on average against 621 for the last reported size plus the plain
estimate of the growth; the largest over-count is 1,845 tokens and the
largest under-count 5,943. A step's density there runs from about 1.2 to 2.1
reported tokens per estimated token and never reaches the cap of 4.

Not covered: the first request after a resume or a model switch has no
anchor, and one step of unusually dense output can still pass the threshold
by that step's under-count before the next response corrects it.

### Round 4 Measurements (integrated tree)

Items 17 to 19 together, round 4 release build against the round 3 release
build, same methods as the round 3 table. Item 18 and item 19 were each
measured alone above; this table is the re-run on the tree that has both.
Sizes are `o200k` tokens of the request body unless marked.

| Metric | Round 3 | Round 4 |
| --- | ---: | ---: |
| Default tools / tool schema tokens | 35 / 4,101 | 35 / 4,101 |
| Static prefix: default / eval profile / shell-only / roder repo | 4,995 / 5,396 / 770 / 6,182 | 4,995 / 5,396 / 770 / 6,182 |
| 16K window, 24 rounds: request before the first compaction | 34,126 | 13,408 |
| 16K window, 24 rounds: next request after it | 12,889 | 9,034 |
| 16K window, 24 rounds: largest request | 34,126 | 13,854 |
| 16K window, 24 rounds: agent requests over the 14,745 threshold | 16 of 24 | 0 of 21 |
| 16K window, 24 rounds: local compactions | 1 | 4 |
| 16K window, 24 rounds: total input, agent plus summary requests | 464,819 | 236,277 |
| Same, endpoint reports no usage: request before the first compaction | 34,126 | 34,106 |
| Same, endpoint reports bytes/4: request before the first compaction | 34,126 | 18,197 |
| 16K window, 48 rounds, meter on: local compactions | 3 | 9 |
| 16K window, 48 rounds, meter on: largest / last request | 34,652 / 12,783 | 13,965 / 10,709 |
| 16K window, 48 rounds, meter on: total input | 1,004,524 | 468,667 |
| Two-turn resume: first prompt verbatim in turn 2 | no | yes |
| Two-turn resume: tool rounds of turn 1's last request in turn 2 | 4 of 8 | 4 of 4 |
| Two-turn resume: first differing input item | 0 of 18 | 11 of 11 (none) |
| Two-turn resume: turn 1's last request tokens not reused | 14,088 | 0 |
| Two-turn resume: turn 2 first request | 13,039 | 12,347 |
| Offline evals, interactive | 60/6/6/2 | 60/6/6/2, no fixture changed |
| Offline evals, `--profile eval` | 59/8/6/1 | 59/8/6/1, no fixture changed |
| Offline model-profile evals (`--profiles all`) | 8/8 | 8/8 |

- The capture endpoint reports `o200k` input tokens as usage in these rows,
  except where a row says otherwise. The round 3 table used an endpoint that
  reported bytes/4; on that endpoint the two-turn capture gives the same
  result (first differing item 9 of 9, 0 tokens not reused, 3 of 3 rounds,
  turn 2 request 10,885 against 13,017), and the 48-round capture has 6
  compactions with a largest request of 15,170 bytes/4 (round 3: 3 and
  24,589).
- With both items the retained window is smaller than in item 18's table
  (4 rounds, not 8), because compaction now runs before the window has grown
  past the threshold. Turn 2 still extends turn 1's last request item for
  item.
- The static request is unchanged: the default-workspace request body
  differs from round 3 only in `prompt_cache_key`. Item 17 moves the same
  instruction text into `input` for Codex only, which this capture (a custom
  Responses provider) does not exercise; it is covered by unit tests and the
  live runs in item 17.
- The live numbers for item 17 were measured on its own build. The
  integrated build was run live afterwards; see Live A/B Round 4.

### Remaining Gaps After Round 4

- **Cold routes on Codex.** The median cache lag matches the Codex CLI (91
  against 85 tokens), the mean does not (1,397 against 90): 6 of 20 call
  pairs reused only an older prefix. Untested differences are listed in
  item 17. The root cause of the median rests on the backend's own usage
  attribution, so an accounting-only difference cannot be excluded.
- **A threshold below the fixed part of the request compacts at once.** The
  threshold now means the whole request. Set below the instructions and tool
  schemas, it triggers a compaction after the first response and then again
  every 5K tokens of growth (the hysteresis). In a loopback capture with a
  5,000-token window (threshold 4,500, first request 5,456) round 4 made 5
  summary requests in 16 rounds, the first for a 126-token transcript; round
  3 made 2. An `auto_compact_token_limit` chosen for the old estimate needs
  raising by the size of the fixed part (about 9.2K tokens on Codex).
  **Fixed after the round-4 live A/B:** when the part of the request the
  transcript does not account for is over the threshold on its own and the
  transcript is under the 5K hysteresis step, the check now skips
  (`nothing_to_compact`, not emitted as an event). The same capture then
  makes 3 summary requests in 16 rounds (18 requests instead of 20, largest
  request unchanged at 11.0K by bytes/4). Not rerun live: the round-4 live
  figures below are from the build without this skip.
- **Earlier compaction on live providers** is now measured on Codex only
  (Live A/B Round 4: more compactions, all runs passed). Codex and other
  providers with reported usage now compact when the real prompt reaches the
  threshold, which is earlier than before. Native compaction with the new
  Codex request shape ran 144 times in that A/B without an error; its
  requests are cached worse than base's (7.6K of 14.3K tokens against 13.4K
  of 18.5K), cause not investigated.
- **The first request after a resume or a model switch has no anchor** and
  uses the plain estimate until the first response.
- **The turn meter breaks the match across turns.** Meter lines are in-memory
  only, so with the meter on the next turn's request stops matching at the
  first tool result saved after the summary. Reasoned, not measured.
- **Postgres and MySQL thread stores** were not run with the stored retained
  window; the record is stored as JSON, as before.
- `/compact` storing its summary at the end of the latest turn is covered by
  runtime tests; the TUI was not driven.
- The Codex HTTP fallback did not carry the turn-state token on this
  branch. Master has since added it independently (#317, an in-process
  cache keyed by account and thread), along with its own move of
  `instructions` into a leading developer message for Codex and GPT-6.2+
  in the streaming path. After the rebase both are present: this branch's
  placement runs first in the request mapping (and covers native
  compaction), so master's move is a no-op for Codex. The live numbers in
  this document were measured before the rebase and not rerun on the merged
  build.
- The overflow and in-turn retention budgets are still untuned.

## Live A/B Round 4 (failable tasks, reduced window)

Same harness and model (`codex/gpt-6.2-sol`, reasoning high, Codex
subscription login) as rounds 2 and 3, on the five `r4/` tasks under
`evals/live-ab/tasks/r4/` (`stage-recall`, `spec-edge`, `tight-migration`,
`opaque-tool`, `spec-recall`), which were written to fail some of the time
and to outgrow a small window. Arms: `base` (master `3c59f003`), `new` (the
integrated round-4 release build, default config) and `meter` (the same
build with `[context] meter = true`). 5 tasks × 3 reps × 3 arms = 45 runs on
2026-12-09 UTC, 3.7 hours, arms of one (task, rep) back to back in rotated
order. No run needed a retry and none hit an infrastructure error, so 45 of
the 50 allowed runs were used.

Every arm got the same config (`configs/r4-head.toml`, `r4-tables.toml`):

```toml
model_context_window = 24000
auto_compact_token_limit = 8000

[reliability]
continue_on_failure_limit = true
```

**The same number does not mean the same thing in both builds, and that is
the main confound of this round.** Base compares 8,000 with its
four-characters-per-token estimate of the transcript alone; round 4 compares
it with the provider-reported size of the whole request (item 19), and the
first request of these tasks on Codex is already 9.2K to 9.7K tokens. So the
`new` and `meter` arms were over the limit from their first response. The setting was kept
identical because the request was one window for all arms; read the
compaction counts as "what each build does with this config", not as a
like-for-like comparison at one real prompt size.

Per run, mean ± SD over 15 runs per arm. p is a two-sided exact paired
sign-flip permutation test over the 15 (task, rep) pairs, uncorrected; the
smallest attainable p is 0.00006, and Bonferroni over the 16 metrics below
and two comparisons puts the threshold near 0.0016. Compaction requests are
not in the thread events, so "agent calls" excludes them and "all requests"
uses the usage `roder exec --json` reports for the turn, which includes
them.

| Metric | base | new | meter | new − base (p) | meter − new (p) |
|---|--:|--:|--:|--:|--:|
| Pass rate | 15/15 | 15/15 | 15/15 | 0 | 0 |
| Input tokens, agent calls | 268,084 ± 210,877 | 266,518 ± 172,493 | 252,574 ± 165,696 | −1,566 (0.94) | −13,944 (0.31) |
| Input tokens, all requests | 316,263 ± 224,591 | 335,170 ± 192,043 | 321,185 ± 188,443 | +18,907, +6% (0.33) | −13,984 (0.43) |
| Cached share of input, agent calls | 0.716 ± 0.057 | 0.839 ± 0.051 | 0.797 ± 0.079 | +0.123 (0.00006) | −0.042 (0.0010) |
| Uncached input, agent calls | 66,919 ± 36,431 | 39,429 ± 20,627 | 43,080 ± 17,544 | −27,490, −41% (0.0002) | +3,652, +9% (0.20) |
| Uncached input, all requests | 80,256 ± 39,986 | 71,746 ± 32,147 | 76,279 ± 27,693 | −8,511, −11% (0.19) | +4,533, +6% (0.33) |
| Peak prompt tokens | 17,812 ± 658 | 15,127 ± 744 | 15,215 ± 783 | −2,685, −15% (0.00006) | +88 (0.67) |
| Output tokens, agent calls | 6,200 ± 3,270 | 6,184 ± 3,238 | 5,679 ± 2,630 | −15 (0.94) | −506, −8% (0.039) |
| Output tokens, all requests | 10,252 ± 5,244 | 12,653 ± 5,949 | 12,512 ± 5,351 | +2,401, +23% (0.001) | −141 (0.81) |
| Model calls, agent | 18.3 ± 13.6 | 21.6 ± 13.1 | 20.5 ± 13.3 | +3.3, +18% (0.007) | −1.1 (0.36) |
| Tool calls | 18.1 ± 13.5 | 22.4 ± 14.4 | 24.4 ± 16.4 | +4.3, +24% (0.001) | +2.0 (0.13) |
| Empty-input polls | 2.9 ± 6.0 | 2.6 ± 5.4 | 2.5 ± 5.0 | −0.3 (0.88) | −0.1 (1.0) |
| Wall time (s) | 269 ± 139 | 310 ± 145 | 306 ± 135 | +40, +15% (0.002) | −3 (0.82) |
| Time inside compaction (s) | 87 ± 49 | 139 ± 70 | 146 ± 66 | +52, +60% (<0.001) | +7 (0.69) |
| Wall time net of compaction (s) | 182 ± 93 | 171 ± 81 | 160 ± 72 | −12 (0.15) | −11 (0.10) |
| Compactions per run | 2.6 ± 1.5 | 4.8 ± 1.7 | 4.8 ± 1.8 | +2.2, +85% (0.00006) | 0 (1.0) |
| Tool results with `is_error` | 1.9 ± 2.9 | 1.7 ± 2.3 | 1.9 ± 2.4 | −0.1 (0.83) | +0.2 (0.45) |
| Longest failure streak (max over runs) | 2 | 1 | 2 | | |
| Failure notices / failure-limit continuations | 0 | 0 | 0 | 0 | 0 |
| Timed out | 0 | 0 | 0 | 0 | 0 |

Passes per task were 3/3 in every arm and task. Fisher's exact test on the
pooled pass counts and the exact sign test on discordant pairs both give
p = 1 for every pair of arms: there are no discordant pairs.

Compaction (all of it provider-native; 183 compactions in total):

| | base | new | meter |
|---|--:|--:|--:|
| Runs that compacted | 15/15 | 15/15 | 15/15 |
| Pass rate among runs that compacted | 15/15 | 15/15 | 15/15 |
| Compactions per run, mean (range) | 2.6 (1–5) | 4.8 (2–7) | 4.8 (2–7) |
| Compactions right after the first response | 0 | 15 of 72 | 15 of 72 |
| Prompt of the call before a compaction, median (10th–90th pct), excluding those | 17,014 (15,092–18,175) | 14,413 (12,462–15,510) | 14,335 (12,427–15,710) |
| Prompt of the next agent call, median | 12,687 | 11,006 | 11,037 |
| Compaction request: input / cached / output tokens, mean | 18,530 / 13,401 / 1,558 | 14,302 / 7,570 / 1,348 | 14,294 / 7,378 / 1,424 |
| Compaction duration (s), mean | 33.5 | 28.9 | 30.5 |
| First agent call after a compaction: uncached tokens, median | 3,794 | 1,857 | 2,035 |

Per-call cache reuse within a turn (previous prompt minus this call's cached
tokens), for consecutive agent calls with no compaction between them:

| Arm | Call pairs | Mean share reused | Not reused, median | Not reused, mean | Pairs with > 1,000 not reused |
|---|--:|--:|--:|--:|--:|
| base | 219 | 0.826 | 1,514 | 2,383 | 100% |
| new | 233 | 0.948 | 79 | 628 | 14% |
| meter | 216 | 0.932 | 104 | 809 | 23% |
| Codex CLI (item 17) | | | 85 | 90 | |

On `spec-recall`, the first call of turns 2 and 3 was served 88% from cache
on `new` (mean of 6; 1,496 tokens uncached), 79% on `meter` and 63% on
`base` (4,869 uncached).

What this shows:

- **The tasks still do not fail.** 45 of 45 passed, in a 24K window, with
  one to seven native compactions in every run and none timing out (the
  tightest cap, 210 s on `tight-migration`, was met with 50 s to spare in
  the slowest run). With 0 failures in 15 runs the one-sided 95% upper bound
  on an arm's failure rate is 18%, so this round cannot show a pass-rate
  difference in either direction and says nothing on whether round 4 or the
  meter helps or hurts success.
- **Native compaction on Codex did not cost a single task, in either
  build.** 183 compactions, including up to seven in one turn and
  compactions on both sides of a resume, and every run passed. One reason is
  visible in the wire logs: after each compaction the request holds every
  user message verbatim plus one opaque compaction item, so the turn-1 notes
  of `spec-recall` were never at risk (no run wrote them to a file either).
  `stage-recall`, whose incident codes exist only in early tool output, also
  passed 9 of 9 with three to seven compactions. This is the provider's
  compaction; the local compaction of items 15, 16 and 18 is not used on
  Codex and remains untested live.
- **Item 17 shows up live.** The median not reused per call fell from 1,514
  tokens to 79, which is the Codex CLI's figure (85); every base pair left
  more than 1,000 tokens unreused and 14% of `new` pairs did. Cached share of
  agent input rose from 0.72 to 0.84, higher on `new` in all 15 pairs, and
  uncached agent input fell 41% (lower in 14 of 15 pairs). Both survive
  Bonferroni. The mean (628) is still well above the CLI's 90: 14% of pairs
  reused only an older prefix, the cold-route gap of item 17, though lower
  than the 6 of 20 seen on its own build.
- **Item 19 does what it says, and with this config it over-compacts.**
  Peak prompt fell from 17.8K to 15.1K (all 15 pairs). But a limit of 8,000
  is below the size of the first request, so each round-4 run compacted
  right after its first response, when there was nothing to summarize (a
  request of about 10K tokens, 600–900 output tokens and 11–13 s each),
  and then again at a median prompt of 14.4K, about 3.4K above where the
  previous compaction had left it. That is 4.8 compactions per run against 2.6, 52 s more per run
  inside compaction, 15% more wall time and 23% more output tokens.
  Net of compaction time the round-4 arms were not slower (−12 s, p = 0.15).
  The gap listed under Remaining Gaps After Round 4 is now measured: a limit
  chosen for the old estimate needs raising by the fixed part of the
  request.
  The compaction right after the first response is removed by the
  `nothing_to_compact` skip added afterwards (see Remaining Gaps After Round
  4); the second effect, compacting every 5K of growth under a limit this
  low, is unchanged.
- **Counting compaction requests, the token saving is mostly spent.** Total
  input is +6% and uncached input −11% on `new`, neither distinguishable
  from zero. Round-4 compaction requests are also cached worse than base's:
  about 7.6K of 14.3K tokens (the tool schemas and little else) against
  13.4K of 18.5K. Cause not investigated; it is the full re-send of a chain
  that was sent incrementally, and worth a wire comparison.
- **The meter costs a little cache and nothing else measurable.** Cached
  share is 0.042 lower with the meter on (lower in 13 of 15 pairs,
  p = 0.001), the per-call median not reused is 104 against 79, and the
  first call of a resumed turn reuses less (79% against 88%), which fits the
  reasoned gap that in-memory meter lines break the match after a
  compaction or resume. Uncached input is +9% (p = 0.20). Agent output is 8%
  lower (p = 0.039, not significant after correction). Passes, calls, wall
  time and compactions do not differ. The meter line itself was confirmed on
  the wire (`[meter] round 10 ctx 14K/24K ...`), so the model saw the
  reduced window.
- **The failure notice was not exercised.** No run reached five consecutive
  tool failures (longest streak 2, on `opaque-tool` and `stage-recall`), so
  there were no failure-limit continuations and no notices in any arm.
  `opaque-tool` was meant to produce six failures in a row; the model read
  the tool before running it.
- **More tool and model calls on `new`** (+4.3 and +3.3 per run) is
  consistent with re-reading after more frequent compactions; this round
  cannot separate that from the build.

Caveats: 15 pairs per comparison, one model, one day; p-values are
uncorrected unless stated; three tasks contribute most of the tokens
(`stage-recall` alone about 40%); the compaction comparison is confounded by
the threshold's changed meaning, as above; base runs have no wire log, so
base's cache figures come from per-call usage only.

Next for this harness: (1) give round-4 builds a limit of about 17–18K so
they compact at the same real prompt size as base, which isolates the
effect of the build from the effect of the trigger; (2) make the tasks fail:
none of ten hard tasks over two rounds has, so the lever is probably the
model's reasoning effort or a weaker model rather than more task design;
(3) lower `max_consecutive_tool_failures` to 2 or 3 for all arms, or the
notice will stay untested; (4) run a non-Codex provider with a small window
to exercise local compaction and resume (items 15, 16, 18).

Cleaned records: `evals/live-ab/results/live-ab-2026-12-09-r4-runs.jsonl`,
`live-ab-2026-12-09-r4-calls.jsonl` and `live-ab-2026-12-09-r4-report.md`.

## Learnings Not Adopted

| Learning | Why not (yet) |
| --- | --- |
| One bash tool with a 1 to 86,400 s model-chosen timeout | User steers are drained only at round start, so a 24 h call would block steering. Long jobs already detach through `exec_command`. Revisit when steering can interrupt a running tool; meanwhile the clamp is now visible. |
| Collapse `shell`, `exec_command`, `write_stdin` and `unified_exec` into one tool | Codex-trained models depend on `exec_command`/`write_stdin`, and model profiles have no tool-surface field. Needs a multi-round live A/B per model. |
| Raise the default exec yield to about 10 s | Models pass `yield_time_ms=1000` explicitly in 3,055 of 3,101 calls, so the default barely matters. Re-measure chosen yields now that early return exists. |
| Memory as a model-editable file, auto-compaction off by default | Large, needs the meter first, conflicts with Codex native compaction, and turning off the fallback without a self-management tool risks overflow. Threshold compaction can already be disabled with `auto_compact_token_limit = 0`. |
| Harness tier per model | The adopted items are the building blocks; a tier field without live paired evals would be guesswork. |
| Replace prescriptive continuation, verification-gate and deadline nudges with numbers | Mostly Eval-only, deadline prompts already carry seconds, and rewording affects eval scoreability. Needs a paired eval A/B. Round 2 bounded the gate (two prompts per turn) and replaced the repeated failure-streak prompt with one factual notice; the gate prompt itself is still prescriptive. |
| Shrink the 1.6K-token goal continuation preset | A deliberate Codex-parity port whose blocker audit is the only path to the blocked status. Item 3 fixes the cache defect without changing semantics. |
| Cost at list prices in the meter and evals | No price source exists, and Roder never guesses prices. A labelled price table is a separate change. |
| Load repo instructions only in trusted folders | Out of scope here but urgent; see Follow-ups. |
| Spill large output to a shell-greppable file and retire the artifact tools | Conflicts with hiding the artifact store path, and needs sandbox and remote-runner path visibility. Item 6 already shrinks the inline cost. |
| Provider-native tool deferral on by default | Adds `tool_search` round trips, model support varies, and there is no "never defer" core set. Needs eval evidence. |
| Evict old screenshots and images from history | Low measured volume locally (about 3.9M re-send tokens). Worth doing later for computer-use-heavy profiles. |
| Repeated rounds, SD and permutation tests for offline evals | Offline evals use a deterministic fake provider, so repeats measure nothing about the model. The live harness (`evals/live-ab/`) does this instead; see Live A/B. |
| Make hosted `web_search` respect tool allowlists | Needs a design decision about provider-hosted tools. (Hiding `exit_plan_mode` outside plan mode and the fake image provider landed in round 2.) |
| Map Claude Code's native Bash `timeout` and `run_in_background` keys | Speculative: no transcript shows those keys being sent. |

## Follow-ups

1. **Workspace trust gate (urgent, security).** A committed
   `<workspace>/.roder/packages.json` with `extensions_approved = true` reaches
   process-extension launch at startup, workspace hooks run through `sh -lc` on
   SessionStart and UserPromptSubmit, and repo skill text is injected with
   user-role authority, all without any trust prompt. This needs its own PR
   before anything else loads repo instructions (including native `AGENTS.md`).
2. **Provider cache lag.** Round 4 (item 17) closed the median: Codex
   requests no longer use the uncached `instructions` field. Still open: about
   a third of calls in short runs reuse only an older prefix (cold routes),
   which the Codex CLI does not show. Next: test `x-codex-window-id` and the
   other differences listed in item 17 one at a time, and carry the turn-state
   token on the HTTP fallback.
3. **More live paired A/B evals.** The first run (15 pairs, meter off) found
   lower uncached input, a smaller peak prompt and shorter wall time, and no
   difference in pass rate on easy tasks. Still to do:
   - the meter on against off (item 7): done twice (rounds 3 and 4), no
     effect beyond a slightly lower cached share;
   - tasks where the pass rate can differ: rounds 3 and 4 passed 90 of 90
     runs, also in a 24K window with compaction in every run. See the next
     steps at the end of Live A/B Round 4;
   - eval-profile runs that exercise the bounded gate (item 10);
   - more reps for wall time and polling.

   The harness is `evals/live-ab/`.
4. **Harness tier profiles.** Once live evals exist, add a per-model harness tier
   (minimal for frontier models, presets for weaker ones) built from the tool
   allowlists, preset gating and meter, reusing the inference-router tier
   vocabulary.
5. Re-measure real-traffic cache share, goal-window incremental share and spill
   follow-up rates after rollout; round 2 makes turn-first requests eligible for
   websocket incremental mode, which needs confirming on live traffic.
6. Done: local compaction shrinks a long turn and overflow retries keep the
   task (round 3, items 15 and 16), the stored summary carries the window it
   retains (round 4, item 18), and the trigger uses reported input tokens
   (round 4, item 19). Next: see Remaining Gaps After Round 4.
