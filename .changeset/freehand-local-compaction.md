---
roder-core: minor
---

# Local compaction covers the whole history and can shrink a long turn

- **Whole head.** Local (non-native) LLM compaction used to send only the oldest 70% of the history before the retained suffix to the summarizer, so the newest 30% of earlier turns was dropped from both the summary and the window. The summarizer now receives every item before the retained suffix.
- **Cut inside the active turn.** The retained window used to be the whole active turn, so compacting a long single turn only added a summary in front of it. When the active turn is larger than a quarter of the compaction threshold, its older tool rounds now move into the summary. The turn's prompt and steering messages stay verbatim, and so do the newest rounds that fit. A cut never separates a tool call from its result. A later compaction in the same turn summarizes the earlier summary and the next older rounds.
- **Overflow retry keeps the task.** When the summary request itself exceeds the provider's prompt limit, the retry no longer drops the oldest half of the history, which removed the original task. It halves the input from the middle instead, up to three times: older tool outputs become size notes first, then older assistant and tool items are left out. Every user message and the newest items stay, and the prompt states what was left out, with counts.
- **Context-limit recovery.** After a provider rejects a turn's request as too large, the second recovery attempt replaces older tool outputs with size notes, or keeps only the last 16 KB of the newest round's outputs, instead of deleting the item before the latest user message.
