"""Run with `uv run --with websockets python codex.py`; uses only loopback."""

import asyncio
import json
import os
import tempfile
import time

from websockets.asyncio.server import serve


async def main():
    previous = None
    elapsed = None

    async def handle(ws):
        nonlocal previous, elapsed
        async for raw in ws:
            request = json.loads(raw)
            items = request.get("input", [])
            compact = any(i.get("type") == "compaction_trigger" for i in items)
            warmup = request.get("generate") is False
            if compact:
                elapsed = (time.monotonic() - previous) * 1000
                item = {"type": "compaction", "id": "c1", "encrypted_content": "opaque"}
            elif not warmup and previous is None:
                item = {"type": "function_call", "id": "fc1", "call_id": "call1",
                        "name": "update_plan", "arguments": '{"plan":[]}'}
            else:
                item = None
            rid = "warm" if warmup else "compact" if compact else "last" if previous else "first"
            response = {"id": rid, "output": [item] if item else []}
            await ws.send(json.dumps({"type": "response.created", "response": {"id": rid}}))
            if item:
                await ws.send(json.dumps({"type": "response.output_item.done", "item": item}))
            tokens = 30000 if rid == "first" else 100
            response["usage"] = {"input_tokens": tokens, "output_tokens": 1, "total_tokens": tokens + 1}
            if rid == "first":
                previous = time.monotonic()
            await ws.send(json.dumps({"type": "response.completed", "response": response}))
            if rid == "last":
                return

    with tempfile.TemporaryDirectory() as home:
        async with serve(handle, "127.0.0.1", 0) as server:
            port = server.sockets[0].getsockname()[1]
            args = ["codex", "exec", "--skip-git-repo-check", "--ephemeral", "-m", "gpt-5.4"]
            for config in ['model_provider="fixture"', 'model_providers.fixture.name="OpenAI"',
                           f'model_providers.fixture.base_url="http://127.0.0.1:{port}/v1"',
                           'model_providers.fixture.supports_websockets=true',
                           'model_auto_compact_token_limit=20000']:
                args.extend(["-c", config])
            proc = await asyncio.create_subprocess_exec(
                *args, "Fixture", cwd=home, env={**os.environ, "CODEX_HOME": home},
                stdin=asyncio.subprocess.DEVNULL, stdout=asyncio.subprocess.DEVNULL,
                stderr=asyncio.subprocess.PIPE)
            try:
                _, err = await asyncio.wait_for(proc.communicate(), 20)
            finally:
                if proc.returncode is None:
                    proc.kill()
                    await proc.wait()
            if proc.returncode or elapsed is None:
                raise RuntimeError(err.decode()[-3000:])
            print(f"completion -> compaction request: {elapsed:.2f} ms")


if __name__ == "__main__":
    asyncio.run(main())
