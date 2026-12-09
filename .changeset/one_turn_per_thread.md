---
roder-core: patch
roder: patch
---

# Keep one turn per thread when input races a finishing turn

`start_turn` now re-checks the thread under admission. It waits for a turn that has
already emitted its terminal event to tear down, then joins a turn that is still
running instead of starting a second concurrent turn. Late steers replayed after
a turn finishes go through the same path, so they join the turn the host just
started (with the host's model and settings) rather than spawning a parallel
turn on the finished turn's model.
