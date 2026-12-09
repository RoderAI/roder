---
roder-api: minor
roder-core: minor
roder: patch
roder-app-server: patch
roder-ext-anthropic: patch
roder-ext-claude-code: patch
roder-ext-cursor: patch
---

# A turn after a local compaction starts with the window the compaction kept

A local compaction summary is saved after the items it keeps verbatim (the active turn's context blocks, its prompt and its newest tool rounds), and the next turn replays history from the latest summary. Those kept items were therefore read by no later turn: after a compaction in the middle of a turn, the next turn started from the summary and whatever was saved after it, without the turn's prompt or the rounds the window had kept. The same happened after `/compact`, which dropped the latest turn, and after a compaction at the start of a turn, which dropped that turn's prompt and context blocks for later turns.

- The stored `ContextCompactionRecord` now carries `retained_window`, the items the window kept after the summary. History replay rebuilds the summary, the retained window and the items saved after the summary, in that order. The record inside a live window keeps the field empty, so providers and the item stream still see one summary; thread history, `thread/read` and resume show the same items as before. `ContextCompactionRecord::new(summary)` builds a record without a window. Stores keep the record as JSON, so no schema changes; records written before this change replay as before.
- Local compaction leaves the thread's stable context head (the skill index, workspace instructions and repository facts) in front of the summary instead of summarizing it. The next turn sends that head again ahead of the history, so the request after a compaction and the next turn's first request now start the same way, and stable instructions no longer drop out of the window for the rest of a compacting turn. `Runtime::transcript_for_turn` returns a `TurnTranscript` with the head's length.
- The Anthropic and Cursor providers send every item of the window. They used to drop whatever preceded a local summary, which since the stable head leads the history is that head: skill index and workspace instructions were missing from Anthropic and Cursor requests on every turn after a compaction, and would now also be missing for the rest of the compacting turn.
- `thread/compact` stores its summary, and reports its compaction events, at the end of the thread's latest stored turn instead of under the request's `turnId` (still used when the thread has no stored turn). Stored turns replay in the order they started, so a summary stored under a reused id such as the TUI's was followed by the turn it had kept, which replayed twice; under a new id it came after the result that closes a call a stopped turn left unanswered.

In the two-turn capture (16K window, 23 scripted tool rounds with one local compaction, then `exec resume`), the second turn's first request now holds the summary, the first turn's prompt and all 8 tool rounds of the first turn's last request (4 of 8 before, and no prompt). It extends that request item for item: the first differing input item moved from index 0 to the end (19 of 19), and the previous request's input tokens that the next request did not reuse fell from 14,069 to 0 (o200k). A stored compaction event grew from 5.2 KB to 23.1 KB in that capture, because it now holds the retained window.
