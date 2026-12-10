---
roder: patch
roder-app-server: patch
roder-gpui: patch
---

# Send large image batches in Flash

Flash and its persistent daemon now split large messages into WebSocket frames so image batches can be sent and reopened within the existing message size limit.
