# Side chat

`/side [question]` opens a temporary chat about the current conversation. `/btw` does the same.
The main thread keeps working and never sees what you ask here.

- The side chat starts with your messages and the assistant's replies so far, even while a turn is
  running. It does not see tool output from the main thread, so it reads files again when it needs
  them.
- It uses the thread's model and approval mode. It can read files, list and search them, and use
  the external `web_search` tool. It cannot edit files or run commands.
- Follow-up questions stay in the same side chat.
- `Esc` or `Ctrl+C` closes the panel, stops any answer in progress and deletes the side chat.

| Key | Action |
| --- | --- |
| `Enter` | Send |
| `Ctrl+J`, `Shift+Enter` | New line |
| `PgUp`, `PgDn`, mouse wheel | Scroll |
| `Esc`, `Ctrl+C` | Close and discard |

Side chats need the Roder backend. They are not available on other agent backends, on threads bound
to a remote runner, or in Roder Flash.

Clients can build the same thing with
[`thread/side/start` and `thread/side/end`](app-server/api.md#threadsidestart).
