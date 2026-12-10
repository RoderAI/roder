"""Drive Flash tabs and a real loopback OpenSSH session with isolated Roder daemons."""
import argparse
import json
import os
from pathlib import Path
import shlex
import signal
import socket
import subprocess
import tempfile

from gpui_resume import act, call, key, until


def run(binary, cli, root, keydir):
    def script(path, body):
        path.write_text("#!/bin/sh\n" + body + "\n")
        path.chmod(0o700)

    for name in ("host", "client"):
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", root/name], check=True)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    for name in ("bin", "remote-bin", "remote workspace"):
        (root/name).mkdir()
    remote = root/"remote workspace"
    config = root/"local-config"
    remote_config = root/"remote-config"
    script(root/"remote-bin/roder", f'exec {shlex.quote(str(cli))} --config-dir {shlex.quote(str(remote_config))} "$@" --model roder/mock/mock')
    script(root/"remote-command", f'export PATH={shlex.quote(str(root/"remote-bin"))}:/usr/bin:/bin\nexec /bin/sh -c "$SSH_ORIGINAL_COMMAND"')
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
    def start():
        process = subprocess.Popen([binary, "--config-dir", config, "--model", "roder/mock/mock"], cwd=root, env=env)
        processes.append(process)
        win = until(lambda: call("list_windows", pid=process.pid)["windows"], "Flash window")[0]
        return process, dict(pid=process.pid, window_id=win["window_id"])
    def tree():
        return call("get_window_state", **window, include_screenshot=False)["tree_markdown"]
    def wait(text):
        until(lambda: text in tree(), text)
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
        existing = "Existing SSH workspace conversation"
        subprocess.run([cli, "--config-dir", remote_config, "exec", "--skip-git-repo-check",
                        "--model", "roder/mock/mock", existing], cwd=remote, check=True,
                       stdout=subprocess.DEVNULL)
        existing_thread = next(remote_config.glob("threads/*/metadata.json")).parent.name
        process, window = start()
        wait('AXTextField "Message"')
        key(window, "super+t")
        until(lambda: len(saved()["tabs"]) == 2, "second tab")
        for shortcut, index in [("super+1", 0), ("ctrl+tab", 1), ("ctrl+shift+tab", 0), ("super+9", 1)]:
            key(window, shortcut)
            until(lambda: saved()["active"] == index, shortcut)
        key(window, "ctrl+a")
        key(window, "p")
        until(lambda: saved()["active"] == 0, "Rex prefix previous tab")
        key(window, "super+k")
        act(window, "Search tabs or SSH hosts", "type_text", text=target)
        wait("Connect to " + target)
        key(window, "Return")
        until(lambda: any(t.get("host") == target for t in saved()["tabs"]), "SSH tab attached")
        act(window, "Threads", "click")
        act(window, existing, "click")
        until(lambda: saved()["tabs"][saved()["active"]]["thread"] == existing_thread,
              "selected the existing remote CLI thread")
        message = "Verify SSH session delivery"
        act(window, "Message", "type_text", text=message)
        key(window, "Return")
        verify_message(message)
        endpoint = next(remote_config.glob("desktop/*/*/endpoint.json"))
        remote_pid = json.loads(endpoint.read_text())["pid"]
        remote_thread = saved()["tabs"][saved()["active"]]["thread"]
        # Drop only this fixture's SSH subprocess, keeping both hosts and the UI alive.
        def ssh_children():
            result = subprocess.run(["pgrep", "-P", str(process.pid), "-x", "ssh"], capture_output=True, text=True)
            return [int(line) for line in result.stdout.splitlines()]
        child, = ssh_children()
        os.kill(child, signal.SIGTERM)
        until(lambda: any(pid != child for pid in ssh_children()), "replacement SSH connection")
        wait('AXButton "Send"')
        second = "Verify prompt after SSH transport reconnect"
        act(window, "Message", "type_text", text=second)
        key(window, "Return")
        verify_message(second)
        process.terminate()
        process.wait(timeout=15)
        process, window = start()
        wait(second)
        assert saved()["tabs"][saved()["active"]]["thread"] == remote_thread
        assert json.loads(endpoint.read_text())["pid"] == remote_pid
        key(window, "super+w")
        until(lambda: len(saved()["tabs"]) == 2, "close SSH tab")
        key(window, "super+k")
        wait("Connect to " + target)
        print("Passed tab navigation, SSH-only prompt delivery, tunnel reconnection, remote thread restoration and recent hosts.")
    finally:
        for process in processes:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=15)
        for directory in (config, remote_config):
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
