"""Tiny two-sink logger: INFO and above to stdout, everything to a file."""

import sys

LEVELS = {"DEBUG": 10, "INFO": 20, "WARN": 30, "ERROR": 40}


class Log:
    def __init__(self, path, quiet=False):
        path.parent.mkdir(parents=True, exist_ok=True)
        self._file = open(path, "w")
        self._quiet = quiet
        self.counts = {level: 0 for level in LEVELS}

    def _emit(self, level, clock, message):
        line = f"{clock} {level:<5} {message}"
        self.counts[level] += 1
        self._file.write(line + "\n")
        if not self._quiet and LEVELS[level] >= LEVELS["INFO"]:
            sys.stdout.write(line + "\n")

    def debug(self, clock, message):
        self._emit("DEBUG", clock, message)

    def info(self, clock, message):
        self._emit("INFO", clock, message)

    def warn(self, clock, message):
        self._emit("WARN", clock, message)

    def error(self, clock, message):
        self._emit("ERROR", clock, message)

    def close(self):
        self._file.close()
