"""Exercise a real per-user install, repair, workspace launch and uninstall."""
import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import winreg
import zipfile

from test_flash_windows import check


def verify(setup, archive):
    key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\sh.roder.flash_is1"
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key):
            raise RuntimeError("Test requires a user without an installed Roder Flash")
    except FileNotFoundError:
        pass
    shortcut = Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Roder Flash.lnk"
    if shortcut.exists():
        raise RuntimeError("Refusing to replace an existing Flash shortcut")
    digest = Path(str(setup) + ".sha256").read_text().split()[0]
    assert hashlib.sha256(setup.read_bytes()).hexdigest() == digest
    silent = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        install = root / "Installed Flash"
        command = [setup, *silent, f"/DIR={install}", "/MERGETASKS=!desktopicon"]
        subprocess.run(command, check=True, timeout=180)
        uninstall = next(install.glob("unins*.exe"))
        try:
            assert shortcut.is_file()
            with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as entry:
                version = winreg.QueryValueEx(entry, "DisplayVersion")[0]
            bundle = install / "versions" / version
            (bundle / "Resources/Lobe-Icons-LICENSE.txt").unlink()
            subprocess.run(command, check=True, timeout=180)
            with zipfile.ZipFile(archive) as portable:
                for member in portable.infolist():
                    if not member.is_dir():
                        path = bundle / Path(member.filename).relative_to("Roder-Flash")
                        assert path.read_bytes() == portable.read(member), path
            check(root, False, bundle)
        finally:
            subprocess.run([uninstall, *silent], check=True, timeout=120)
        for _ in range(50):
            if not install.exists() and not shortcut.exists():
                break
            time.sleep(0.2)
        assert not install.exists() and not shortcut.exists()


if __name__ == "__main__":
    verify(Path(sys.argv[1]).resolve(), Path(sys.argv[2]))
