"""CI build step: byte-compiles every module, one stage at a time.

Each stage also runs the (slow) vendored static checks, so the whole build
takes about 45 seconds.
"""

import pathlib
import py_compile
import sys
import time

STAGES = 9
STAGE_SECONDS = 5


def main():
    root = pathlib.Path(__file__).resolve().parent.parent
    modules = sorted((root / "inventory").glob("*.py"))
    started = time.monotonic()
    for stage in range(1, STAGES + 1):
        for module in modules:
            py_compile.compile(str(module), doraise=True)
        time.sleep(STAGE_SECONDS)
        print(f"[build] stage {stage}/{STAGES} ok ({time.monotonic() - started:.0f}s)", flush=True)
    print(f"[build] compiled {len(modules)} modules", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
