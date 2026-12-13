"""Exercise Flash build placement without starting the GUI."""

import importlib.util
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch


SPEC = importlib.util.spec_from_file_location(
    "finish_flash_build", Path(__file__).with_name("finish_flash_build.py")
)
flash = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(flash)


class BuildPlacement(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(prefix="Flash build ")
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name).resolve() / "bin"
        self.bundle = self.root / "Roder Flash.app"
        self.preview = self.root / "preview" / self.bundle.name
        self.staged = self.root / ".flash-build.test" / self.bundle.name
        self.write(self.staged, "new")

    @staticmethod
    def write(bundle, contents):
        exe = bundle / flash.EXECUTABLE
        exe.parent.mkdir(parents=True)
        exe.write_text(contents)
        return exe

    def test_preserves_all_open_windows(self):
        main = self.write(self.bundle, "main")
        preview = self.write(self.preview, "preview")
        with patch.object(flash, "running_windows", return_value={main, preview}):
            destination = flash.place_bundle(self.staged)
        self.assertEqual(destination, self.root / "preview-2" / self.bundle.name)
        self.assertEqual(main.read_text(), "main")
        self.assertEqual(preview.read_text(), "preview")
        self.assertEqual((destination / flash.EXECUTABLE).read_text(), "new")

    def test_preview_symlink_never_replaces_another_installation(self):
        main = self.write(self.bundle, "main")
        other = self.root.parent / "Applications" / self.bundle.name
        executable = self.write(other, "installed")
        self.preview.parent.symlink_to(other.parent, target_is_directory=True)
        with patch.object(flash, "running_windows", return_value={main}), self.assertRaises(ValueError):
            flash.place_bundle(self.staged)
        self.assertEqual(executable.read_text(), "installed")

    def test_only_confirmed_daemons_are_excluded(self):
        main = self.write(self.bundle, "main")
        preview = self.write(self.preview, "preview")
        processes = b"  101 roder-gpui  \n  102 roder-gpui\n  103 other\n"
        commands = [
            subprocess.CompletedProcess([], 0, os.fsencode(main) + b" app-server --daemon --mock"),
            subprocess.CompletedProcess([], 1, b""),
        ]
        with (
            patch.object(flash.subprocess, "check_output", return_value=processes),
            patch.object(flash, "executable_path", side_effect=[main, preview]),
            patch.object(flash.subprocess, "run", side_effect=commands),
        ):
            self.assertEqual(flash.running_windows(self.root), {preview})

    @unittest.skipUnless(sys.platform == "darwin", "Darwin process paths and RENAME_SWAP")
    def test_relative_launch_with_spaces_and_atomic_preview_reuse(self):
        main = self.bundle / flash.EXECUTABLE
        main.parent.mkdir(parents=True)
        shutil.copy("/bin/sleep", main)
        preview = self.write(self.preview, "idle preview")
        # Exercise actual ps and proc_pidpath, even when the build runs elsewhere.
        with subprocess.Popen([str(main.relative_to(self.root)), "30"], cwd=self.root) as worker:
            try:
                self.assertEqual(flash.place_bundle(self.staged), self.preview)
                self.assertIsNone(worker.poll())
                self.assertEqual(preview.read_text(), "new")
                self.assertEqual((self.staged / flash.EXECUTABLE).read_text(), "idle preview")
            finally:
                worker.terminate()
        self.assertEqual(flash.place_bundle(self.staged), self.bundle)
        self.assertEqual((self.bundle / flash.EXECUTABLE).read_text(), "idle preview")


if __name__ == "__main__":
    unittest.main()
