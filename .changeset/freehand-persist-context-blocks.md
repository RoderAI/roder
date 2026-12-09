---
roder-api: minor
roder-core: minor
roder-app-server: patch
roder-ext-jsonl-thread-store: patch
roder-ext-mysql-session: patch
roder-ext-postgres-session: patch
---

# Persist per-turn context blocks so each turn's request extends the last

Per-turn context blocks (entry-point hints, invoked skill bodies, memory, knowledge and retrieved documents) are now saved with their turn and replayed in place on later turns, right before that turn's prompt. A new turn's first request therefore starts with the previous turn's whole request, so the provider's cached prefix covers all prior history and Responses WebSocket sessions can send it as an incremental `previous_response_id` request. In a three-turn capture the previous request's tokens that the next request no longer shared fell from 150 to 0, and the first difference moved from input index 1 (turn 2) and 3 (turn 3) to the end of the previous request.

- `UserMessage` gains an optional `context_block` field (`ContextBlockOrigin { id, kind }`) and `UserMessage::context_block(...)`; `UserMessage::is_context_block()` and `TranscriptItem::is_context_block()` report it. The field is omitted from JSON when unset. Struct literals of `UserMessage` must add the field (or use `UserMessage::text` / `UserMessage::with_images`).
- Tagged items are persisted as `TranscriptItemAppended` events with `item_type` `context_block`. They are not shown as user messages: the app-server item stream, `thread/read` turn projection and the JSONL history index skip them, and they never become a thread title or count toward `message_count`.
- Compaction keeps the active turn's context blocks with its prompt in the retained suffix, and local summaries leave context blocks out. Agent forks and the inference router's user-message count skip them.
