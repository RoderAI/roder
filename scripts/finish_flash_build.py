"""Place a verified development bundle in the first idle slot under bin/."""

import ctypes
import errno
import itertools
import os
from pathlib import Path
import subprocess
import sys


EXECUTABLE = Path("Contents/MacOS/roder-gpui")


def executable_path(pid: int) -> Path | None:
    # A relative launch leaves a relative path in ps, possibly from another cwd.
    libproc = ctypes.CDLL("/usr/lib/libproc.dylib", use_errno=True)
    path = ctypes.create_string_buffer(4096)  # Darwin PROC_PIDPATHINFO_MAXSIZE
    if libproc.proc_pidpath(pid, path, len(path)) <= 0:
        code = ctypes.get_errno()
        # An exited process or an already unlinked daemon from a previous
        # build cannot be using any executable we are about to replace.
        if code in (errno.ESRCH, errno.ENOENT):
            return None
        raise OSError(code, os.strerror(code))
    return Path(os.fsdecode(path.value))


def running_windows(root: Path) -> set[Path]:
    # Use the executable name to find Flash regardless of spaces in argv[0].
    processes = subprocess.check_output(["/bin/ps", "-axww", "-o", "pid=,ucomm="])
    busy = set()
    for line in processes.splitlines():
        fields = line.split()
        if len(fields) != 2 or fields[1] != b"roder-gpui":
            continue
        pid = int(fields[0])
        path = executable_path(pid)
        if path is None or not path.is_relative_to(root):
            continue
        # A local daemon also runs this executable. Only exclude known server
        # launches, keeping the bundle if the command line is unavailable.
        args = subprocess.run(
            ["/bin/ps", "-ww", "-p", str(pid), "-o", "args="],
            stdout=subprocess.PIPE,
        ).stdout.strip()
        if not (args + b" ").startswith(os.fsencode(path) + b" app-server --daemon "):
            busy.add(path)
    return busy


def place_bundle(source: Path) -> Path:
    # The shell stages bin/.flash-build.XXXXXXXX/Roder Flash.app on this volume.
    root = source.parent.parent
    if root.is_symlink():
        raise ValueError(f"Refusing to build into a linked directory at {root}")
    root = root.resolve()
    busy = running_windows(root)
    for slot in itertools.count():
        directory = root if slot == 0 else root / ("preview" if slot == 1 else f"preview-{slot}")
        destination = directory / source.name
        if directory.is_symlink() or destination.is_symlink():
            raise ValueError(f"Refusing to replace a linked Flash build at {destination}")
        if (destination / EXECUTABLE).resolve() not in busy:
            break
    directory.mkdir(exist_ok=True)
    try:
        source.rename(destination)
    except OSError as error:
        if error.errno not in (errno.ENOTEMPTY, errno.EEXIST):
            raise
        # Darwin RENAME_SWAP leaves the old, idle bundle in the shell's staging
        # directory for cleanup. The destination is never partially populated.
        libc = ctypes.CDLL(None, use_errno=True)
        if libc.renamex_np(os.fsencode(source), os.fsencode(destination), 0x2) != 0:
            code = ctypes.get_errno()
            raise OSError(code, os.strerror(code))
    return destination


if __name__ == "__main__":
    print(f"Built {place_bundle(Path(sys.argv[1]))}")
