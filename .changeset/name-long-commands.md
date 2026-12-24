---
roder: minor
roder-tui: minor
roder-api: minor
roder-gpui: patch
---

# Name long commands, and other display fixes

- Rows for long shell commands no longer show just **Run**. Commands over 500 characters lost their text
  before they reached the screen.
- Thinking blocks no longer end with extra blank lines.
- The rows in the context popup now add up to the total. Input read from cache is listed separately,
  since it is part of the other rows.
- If the chosen web search provider has no API key, Roder says at startup and in the menu that search
  is off.
