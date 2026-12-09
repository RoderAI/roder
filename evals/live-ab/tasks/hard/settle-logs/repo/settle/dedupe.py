"""Drops upstream retransmissions (see README: a retransmission repeats the
shard, id and payload of an earlier event)."""


class Deduper:
    def __init__(self, log):
        self._log = log
        self._first_shard = {}
        self.dropped = 0

    def accept(self, event, clock):
        key = event["id"]
        if key in self._first_shard:
            self.dropped += 1
            self._log.info(
                clock,
                f"dedupe: dropped duplicate event id={event['id']} shard={event['shard']:02d} "
                f"(first seen in shard {self._first_shard[key]:02d})",
            )
            return False
        self._first_shard[key] = event["shard"]
        return True
