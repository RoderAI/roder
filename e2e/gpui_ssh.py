"""Drive Flash tabs and a real loopback OpenSSH session with isolated Roder daemons."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import shlex
import shutil
import signal
import socket
import subprocess
import tempfile

from gpui_resume import act as perform, call, key, until


def run(binary, cli, root, keydir):
    def script(path, body):
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o700)

    for name in ("host", "client"):
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", root/name], check=True)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    for name in ("bin", "remote-home", "remote workspace", "older-assets"):
        (root/name).mkdir()
    remote = root/"remote workspace"
    config = root/"local-config"
    remote_config = root/"remote-config"
    home = root/"remote-home"
    store = home/".local/share/roder/flash-server"
    second_config = root/"second-config"
    native = "macos-aarch64" if platform.machine() == "arm64" else "macos-x86_64"
    packaged = binary.parents[1]/"Resources/flash-servers"
    current_hash = json.loads((packaged/"manifest.json").read_text())[native]["sha256"]
    older = root/"previous-roder"
    shutil.copy2(cli, older)
    subprocess.run(["codesign", "--force", "--sign", "-", "--identifier", "sh.roder.test.previous", older], check=True)
    with older.open("rb") as src:
        old_hash = hashlib.file_digest(src, "sha256").hexdigest()
    assert old_hash != current_hash
    with older.open("rb") as src, gzip.open(root/"older-assets"/f"{native}.gz", "wb", compresslevel=1) as out:
        shutil.copyfileobj(src, out)
    (root/"older-assets/manifest.json").write_text(json.dumps({native: {"sha256": old_hash}}))
    script(root/"remote-command", f"""export HOME={shlex.quote(str(home))}
export PATH=/usr/bin:/bin RODER_CONFIG_DIR={shlex.quote(str(remote_config))}
export RODER_MODEL=roder/mock/mock RODER_MOCK_RESPONSE_DELAY_MS=5000
exec /bin/sh -c "$SSH_ORIGINAL_COMMAND" """)
    (keydir/"authorized_keys").write_text(f'restrict,command="{root}/remote-command" ' + (root/"client.pub").read_text())
    (root/"sshd-config").write_text(f"""Port {port}
ListenAddress 127.0.0.1
HostKey {root}/host
PidFile {root}/sshd.pid
AuthorizedKeysFile {keydir}/authorized_keys
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
""")
    (root/"known_hosts").write_text(f"[127.0.0.1]:{port} " + (root/"host.pub").read_text())
    (root/"ssh-config").write_text(f"""Host flash-test
 HostName 127.0.0.1
 Port {port}
 IdentityFile {root}/client
 IdentitiesOnly yes
 UserKnownHostsFile {root}/known_hosts
""")
    script(root/"bin/ssh", f'exec /usr/bin/ssh -F {shlex.quote(str(root/"ssh-config"))} "$@"')
    env = dict(os.environ, PATH=str(root/"bin") + os.pathsep + os.environ["PATH"])
    target = "flash-test:" + str(remote)
    processes = []
    def start(directory=config, old=True):
        client_env = env.copy()
        if old:
            client_env["RODER_FLASH_SERVER_DIR"] = str(root/"older-assets")
        process = subprocess.Popen([binary, "--config-dir", directory, "--model", "roder/mock/mock"], cwd=root, env=client_env)
        processes.append(process)
        win = until(lambda: call("list_windows", pid=process.pid)["windows"], "Flash window")[0]
        window = dict(pid=process.pid, window_id=win["window_id"])
        # Prime the native accessibility tree after the first window frame.
        def accessible():
            state = call("get_window_state", **window, include_screenshot=False)["tree_markdown"]
            if 'AXButton "Switch projects, threads or SSH hosts"' in state:
                return True
            key(window, "Left")
            return False
        until(accessible, "first accessible Flash frame")
        return process, window
    def tree():
        return call("get_window_state", **window, include_screenshot=False)["tree_markdown"]
    def wait(text):
        def visible():
            if text in tree():
                return True
            # AX updates on a new native frame. Left is inert in an empty
            # composer and preserves text in the picker's search field.
            key(window, "Left")
            return False
        until(visible, text)
    def act(window, label, action, **params):
        wait(f'"{label}"')
        perform(window, label, action, **params)
    def saved():
        return json.loads(next(config.glob("desktop/*/tabs.json")).read_text())
    def verify_message(message):
        def delivered(directory):
            return any(message in f.read_text() for f in directory.glob("threads/*/item_events.jsonl"))
        until(lambda: delivered(remote_config), "prompt persisted on SSH host")
        assert not delivered(config)
    server = subprocess.Popen(["/usr/sbin/sshd", "-D", "-e", "-f", root/"sshd-config"])
    try:
        until(lambda: (root/"sshd.pid").exists(), "private SSH server")
        subprocess.run([root/"bin/ssh", "flash-test", "! command -v roder"], check=True)
        assert not store.exists()
        existing = "Existing SSH workspace conversation"
        subprocess.run([cli, "--config-dir", remote_config, "exec", "--skip-git-repo-check",
                        "--model", "roder/mock/mock", existing], cwd=remote, check=True,
                       stdout=subprocess.DEVNULL)
        existing_thread = next(remote_config.glob("threads/*/metadata.json")).parent.name
        process, window = start()
        wait('AXTextField "Message"')
        key(window, "super+t")
        until(lambda: len(saved()["tabs"]) == 2, "second local thread")
        key(window, "super+k")
        act(window, "Search projects, threads, commands, SSH hosts or paste a folder path", "type_text", text=target)
        wait("Connect to " + target)
        key(window, "Return")
        until(lambda: any(t.get("host") == target for t in saved()["tabs"]), "SSH tab attached")
        for shortcut, index in [("super+1", 1), ("ctrl+tab", 2), ("ctrl+shift+tab", 1), ("super+9", 2)]:
            key(window, shortcut)
            until(lambda: saved()["active"] == index, shortcut)
        key(window, "ctrl+a")
        key(window, "p")
        until(lambda: saved()["active"] == 1, "Rex prefix previous project")
        key(window, "super+2")
        until(lambda: saved()["active"] == 2, "return to remote project")
        key(window, "super+b")
        act(window, existing, "click")
        until(lambda: saved()["tabs"][saved()["active"]]["thread"] == existing_thread,
              "selected the existing remote CLI thread")
        message = "Verify SSH session delivery"
        act(window, "Message", "type_text", text=message)
        key(window, "Return")
        verify_message(message)
        endpoint = next(remote_config.glob("desktop/*/*/endpoint.json"))
        remote_pid = json.loads(endpoint.read_text())["pid"]
        assert json.loads(endpoint.read_text())["build"] == old_hash
        cached = store/f"roder-{old_hash}"
        installed = cached.stat()
        assert installed.st_mode & 0o777 == 0o700
        remote_thread = saved()["tabs"][saved()["active"]]["thread"]
        # Drop only this fixture's SSH subprocess, keeping both hosts and the UI alive.
        def ssh_children():
            result = subprocess.run(["pgrep", "-P", str(process.pid), "-x", "ssh"], capture_output=True, text=True)
            return [int(pid) for pid in result.stdout.splitlines() if "app-server --ssh-attach" in
                    subprocess.run(["ps", "-p", pid, "-o", "command="], capture_output=True, text=True).stdout]
        child, = ssh_children()
        os.kill(child, signal.SIGTERM)
        until(lambda: any(pid != child for pid in ssh_children()), "replacement SSH connection")
        wait('AXButton "Send"')
        second = "Verify prompt after SSH transport reconnect"
        act(window, "Message", "type_text", text=second)
        key(window, "Return")
        verify_message(second)
        assert cached.stat().st_mtime_ns == installed.st_mtime_ns
        tabs_file = next(config.glob("desktop/*/tabs.json"))
        other_tabs = second_config/tabs_file.relative_to(config)
        other_tabs.parent.mkdir(parents=True)
        shutil.copy2(tabs_file, other_tabs)
        first_window = window
        other, window = start(second_config, old=False)
        wait(second)
        until(lambda: (endpoint.parent/"server-update-deferred").exists(), "busy update deferred")
        with (store/f"roder-{current_hash}").open("rb") as src:
            assert hashlib.file_digest(src, "sha256").hexdigest() == current_hash
        assert json.loads(endpoint.read_text())["build"] == old_hash
        other.terminate()
        other.wait(timeout=15)
        window = first_window
        pending = "Complete this turn while both Flash clients are closed"
        wait('AXButton "Send"')
        act(window, "Message", "click")
        act(window, "Message", "type_text", text=pending)
        key(window, "Return")
        verify_message(pending)
        history = remote_config/"threads"/remote_thread/"events.jsonl"
        def turn_ids(kind):
            events = map(json.loads, history.read_text().splitlines())
            return [e["turn_id"] for e in events if e["kind"] == kind]
        active_turn = turn_ids("turn.started")[-1]
        assert active_turn not in turn_ids("turn.completed")
        process.terminate()
        process.wait(timeout=15)
        def upgraded():
            try:
                return json.loads(endpoint.read_text()).get("build") == current_hash
            except FileNotFoundError:
                return False
        until(upgraded, "deferred daemon update activated")
        assert active_turn in turn_ids("turn.completed")
        process, window = start(old=False)
        wait(pending)
        wait(second)
        assert saved()["tabs"][saved()["active"]]["thread"] == remote_thread
        assert json.loads(endpoint.read_text())["pid"] == remote_pid
        after = "Verify the updated remote daemon accepts new turns"
        act(window, "Message", "type_text", text=after)
        key(window, "Return")
        verify_message(after)
        key(window, "super+shift+w")
        until(lambda: len(saved()["tabs"]) == 2, "close SSH project")
        key(window, "super+k")
        wait("Connect to " + target)
        print("Passed cold SSH install, cache reuse, tunnel reconnection, offline turn completion, daemon upgrade and thread restoration.")
    finally:
        for process in processes:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=15)
        for directory in (config, second_config, remote_config):
            for endpoint in directory.glob("desktop/*/*/endpoint.json"):
                os.kill(json.loads(endpoint.read_text())["pid"], signal.SIGINT)
                until(lambda: not endpoint.exists(), "fixture daemon shutdown")
        server.terminate()
        server.wait(timeout=15)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("cli", type=Path)
    options = parser.parse_args()
    # sshd StrictModes requires a user-owned parent outside the shared temp directory.
    with tempfile.TemporaryDirectory(prefix="flash-ssh-", dir="/tmp") as d, tempfile.TemporaryDirectory(prefix=".flash-ssh-key-", dir=Path.home()) as k:
        run(options.binary.resolve(), options.cli.resolve(), Path(d), Path(k))
