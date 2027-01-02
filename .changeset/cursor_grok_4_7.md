---
roder: patch
roder-ext-cursor: patch
---

# Fix Grok 4.7 on the Cursor provider

`cursor/grok-4.7` no longer fails with "AI Model Not Found". This affects builds that include the Cursor provider; the released CLI does not.
