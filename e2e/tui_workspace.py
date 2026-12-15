"""Exercise terminal workspace features against a loopback model in a private tmux server."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import tempfile
import threading
import time


class Model(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        req = json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        messages = req['messages']
        user = max(i for i, m in enumerate(messages) if m['role'] == 'user')
        prompt = str(messages[user]['content'])
        n = sum(m['role'] == 'tool' for m in messages[user:])
        if 'exercise edits' in prompt and n < 2:
            args = {'path': f'fixture{n}.txt', 'content': f'line {n}\n'}
            delta = {'tool_calls': [{'index': 0, 'id': f'call_{n}', 'type': 'function',
                                    'function': {'name': 'write_file', 'arguments': json.dumps(args)}}]}
        elif 'detach now' in prompt:
            self.server.started.set()
            self.server.release.wait(25)
            delta = {'content': 'Background answer received'}
        elif 'saved followup' in prompt:
            self.server.followups += 1
            delta = {'content': 'Followup delivered once'}
        elif 'long response' in prompt:
            delta = {'content': '\n\n'.join(f'Paragraph {i:03}' for i in range(75))}
        elif 'secondary project' in prompt:
            delta = {'content': 'Secondary project answer'}
        else:
            delta = {'content': 'Fixture answer complete'}
        self.send_response(200)
        self.send_header('Content-Type', 'text/event-stream')
        self.end_headers()
        finish = 'tool_calls' if 'tool_calls' in delta else 'stop'
        for data, reason in [({'role': 'assistant', **delta}, None), ({}, finish)]:
            chunk = {'id': 'chatcmpl-local', 'object': 'chat.completion.chunk', 'model': 'fixture',
                     'created': 1, 'choices': [{'index': 0, 'delta': data, 'finish_reason': reason}]}
            self.wfile.write(f'data: {json.dumps(chunk)}\n\n'.encode())
        self.wfile.write(b'data: [DONE]\n\n')


def exercise(binary, root, out, server):
    config = root / 'config'
    config.mkdir()
    project = root / 'sample'
    project.mkdir()
    (config / 'config.toml').write_text(f'''[providers.fixture]
base_url = "http://127.0.0.1:{server.server_port}/v1"
api_key_env = "FIXTURE_KEY"
protocol = "chat_completions"
models = ["fixture"]
context_window = 65536
''')
    socket = str(root / 'tmux')

    def tmux(*args, check=True):
        return subprocess.run(['tmux', '-S', socket, '-f', '/dev/null', *args], cwd=project,
                              text=True, capture_output=True, check=check).stdout

    def screen():
        return tmux('capture-pane', '-p', '-t', 'test', check=False)

    def expect(label, marker):
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            pane = screen()
            if marker in pane:
                (out / f'{label}.txt').write_text(pane)
                print(label, 'OK', flush=True)
                return pane
            time.sleep(.1)
        (out / f'{label}-failed.txt').write_text(pane)
        raise AssertionError(f'Missing {marker!r} in {label}: {pane[-1600:]}')

    def start(*args, cwd=project):
        tmux('new-session', '-d', '-s', 'test', '-c', str(cwd), '-x', '135', '-y', '40', 'env', '-i',
             f'HOME={root}', f'PATH={os.environ["PATH"]}', 'TERM=xterm-256color', 'LANG=en_US.UTF-8',
             f'RODER_DATA_DIR={config}', 'FIXTURE_KEY=local-test',
             'sh', '-c', 'exec "$@" 2>>"$HOME/client.log"', 'test', str(binary), '--config-dir', str(config),
             '--persistent', '--mode=bypass', '--model', 'roder/fixture/fixture', *args)
        tmux('set-option', '-w', '-t', 'test', 'remain-on-exit', 'on')

    def keys(*args):
        tmux('send-keys', '-t', 'test', *args)
        time.sleep(.25)

    def send(text, enter=True):
        tmux('send-keys', '-t', 'test', '-l', text)
        if enter:
            keys('Enter')
        else:
            time.sleep(.25)

    try:
        other = root / 'secondary'
        other.mkdir()
        start(cwd=other)
        expect('secondary', 'Ask Roder')
        send('secondary project')
        expect('other-answer', 'Secondary project answer')
        keys('C-c')
        expect('other-exit', 'Exit Roder')
        keys('y')
        expect('other-detached', 'Reattach:')
        tmux('rename-session', '-t', 'test', 'other')
        start()
        expect('startup', 'Ask Roder')
        send('unfinished prompt', False)
        keys('C-o')
        expect('switch-draft', 'Threads |')
        keys('Escape')
        expect('switch-cancel', 'unfinished prompt')
        keys('C-g')
        expect('goal', 'Thread goal')
        send('temporary objective', False)
        keys('Escape')
        expect('draft', 'unfinished prompt')
        keys(*(['BSpace'] * len('unfinished prompt')))
        send('exercise edits')
        expect('answer', 'Fixture answer complete')
        expect('fold', 'Worked')
        for i in range(2):
            assert (project / f'fixture{i}.txt').read_text() == f'line {i}\n'
        send('/patches')
        expect('edits', 'fixture0.txt')
        keys('Enter')
        expect('hunk', 'line 0')
        keys('q')
        for cmd, marker in [('workers', 'No Flash project'), ('models', 'Models /'), ('threads', 'Current')]:
            send('/' + cmd)
            expect(cmd, marker)
            keys('Escape')
        send('preserved across switch', False)
        keys('C-o')
        expect('both-projects', 'secondary project')
        send('secondary', False)
        keys('C-p')
        expect('pin', '* secondary project')
        keys('Enter')
        expect('switched', 'Secondary project answer')
        keys('C-o')
        expect('return-picker', 'exercise edits')
        send('exercise', False)
        keys('Enter')
        expect('return-draft', 'preserved across switch')
        keys(*(['BSpace'] * len('preserved across switch')))
        send('/auth claude-code')
        expect('auth', 'claude auth login')
        send('detach now')
        assert server.started.wait(10)
        send('saved followup', False)
        keys('Tab')
        send('draft on detach', False)
        expect('active', 'draft on detach')
        keys('C-c')
        expect('exit', 'Exit Roder')
        keys('y')
        text = expect('detached', 'Reattach:')
        thread = re.search(r'Saved as ([a-zA-Z0-9_-]+)', text).group(1)
        assert f'resume {thread}' in text.replace('\n', '')
        tmux('rename-session', '-t', 'test', 'detached')
        server.release.set()
        start('resume', thread)
        expect('resumed', 'Background answer received')
        expect('restored', 'draft on detach')
        assert 'paused' in expect('queue', 'saved followup')
        assert server.followups == 0
        keys(*(['BSpace'] * len('draft on detach')))
        keys('Enter')
        expect('delivered', 'Followup delivered once')
        send('long response')
        expect('long', 'Paragraph 074')
        tmux('resize-window', '-t', 'test', '-x', '80', '-y', '24')
        keys('Tab', '[')
        expect('jump', 'long response')
        keys('End')
        expect('tail', 'Paragraph 074')
        assert server.followups == 1
        keys('Escape')
        keys('C-g')
        send('Verify terminal workspace')
        expect('goal-saved', 'Goal active: Verify terminal workspace')
        send('/goal pause')
        expect('goal-paused', 'Goal paused')
    finally:
        if (root / 'client.log').exists():
            (out / 'client.log').write_bytes((root / 'client.log').read_bytes())
        server.release.set()
        tmux('kill-server', check=False)
        for endpoint in config.glob('desktop/*/terminal/*/*/endpoint.json'):
            pid = json.loads(endpoint.read_text())['pid']
            cmd = subprocess.run(['ps', '-p', str(pid), '-o', 'command='], capture_output=True, text=True).stdout
            if '--tui-daemon' in cmd and str(binary) in cmd:
                os.kill(pid, signal.SIGINT)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('evidence', type=Path)
    args = parser.parse_args()
    args.evidence.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(('127.0.0.1', 0), Model) as model:
        model.started = threading.Event()
        model.followups = 0
        model.release = threading.Event()
        threading.Thread(target=model.serve_forever, daemon=True).start()
        exercise(args.binary.resolve(), Path(tmp).resolve(), args.evidence, model)
