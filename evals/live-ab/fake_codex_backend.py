#!/usr/bin/env python3
"""Fake Codex backend that records the shape of what a client sends.

No upstream and no model: it listens on 127.0.0.1:PORT, answers the Responses
WebSocket handshake, and scripts up to two tool calls and a final message
(tool calls only when the request has top-level `tools`). Every other HTTP
request gets a 404.

OUT (JSONL) holds header names, values for an allowlist of non-secret
headers, ID-like values as equality labels (id#1, id#2, ...) and body shapes.
Authorization, cookie and account values are never written.

usage: python3 -I fake_codex_backend.py PORT OUT
  codex exec --ephemeral --skip-git-repo-check \
    -c openai_base_url='"http://127.0.0.1:PORT/backend-api/codex"' "say hi" </dev/null
"""
import base64, hashlib, json, socket, struct, sys, threading

PORT, OUT = int(sys.argv[1]), sys.argv[2]
LOCK = threading.Lock()
SHOW = {"originator", "openai-beta", "x-codex-beta-features", "x-codex-exclude", "x-codex-exclude-stream-fields",
        "x-codex-routing-hint", "version", "sec-websocket-extensions", "x-responsesapi-include-timing-metrics",
        "accept", "content-type", "x-openai-subagent", "connection", "upgrade"}
IDLIKE = {"session-id", "session_id", "thread-id", "thread_id", "x-client-request-id", "x-codex-window-id",
          "x-codex-installation-id", "conversation_id", "x-codex-parent-thread-id", "turn_id", "prompt_cache_key"}
SECRET = {"authorization", "cookie", "chatgpt-account-id", "x-oai-attestation"}
LABELS = {}

def label(v):
    with LOCK:
        return LABELS.setdefault(v, f"id#{len(LABELS) + 1}(len {len(v)})")

def log(obj):
    with LOCK:
        with open(OUT, "a") as f:
            f.write(json.dumps(obj) + "\n")

def shape_headers(headers):
    out = {}
    for k, v in headers:
        lk = k.lower()
        if lk in SECRET: out[lk] = "<redacted>"
        elif lk in SHOW: out[lk] = v
        elif lk in IDLIKE: out[lk] = label(v)
        elif lk == "user-agent": out[lk] = v.split(" ")[0]
        elif lk == "x-codex-turn-state": out[lk] = "<token>"
        elif lk == "x-codex-turn-metadata":
            try: out[lk] = {"json_keys": sorted(json.loads(v).keys())}
            except Exception: out[lk] = "<unparsed>"
        else: out[lk] = f"<{len(v)} chars>"
    return out

def shape_meta(cm):
    out = {}
    for k, v in (cm or {}).items():
        if k in IDLIKE or k.endswith("_id") or k.endswith("-id"): out[k] = label(v)
        elif k == "x-codex-turn-state": out[k] = "<token:" + v + ">" if v.startswith("fake-") else "<token>"
        elif k == "x-codex-turn-metadata":
            try: out[k] = {"json_keys": sorted(json.loads(v).keys())}
            except Exception: out[k] = "<unparsed>"
        else: out[k] = f"<{len(str(v))} chars>"
    return out

def shape_item(it):
    o = {"type": it.get("type")}
    for k in ("role", "name", "status"):
        if k in it: o[k] = it[k]
    o["keys"] = sorted(it.keys())
    if isinstance(it.get("content"), list):
        o["content"] = [{"type": c.get("type"), "chars": len(c.get("text", "")) if isinstance(c.get("text"), str) else None} for c in it["content"]]
    if "id" in it: o["id_prefix"] = str(it["id"]).split("_")[0]
    return o

def shape_body(b):
    o = {"key_order": list(b.keys())}
    for k in ("type", "model", "stream", "store", "tool_choice", "parallel_tool_calls", "reasoning", "include", "text",
              "service_tier", "stream_options", "generate", "prompt_cache_options", "truncation"):
        if k in b: o[k] = b[k]
    if "prompt_cache_key" in b: o["prompt_cache_key"] = label(b["prompt_cache_key"])
    if "previous_response_id" in b: o["previous_response_id"] = "<set>"
    if "instructions" in b: o["instructions_chars"] = len(b["instructions"] or "")
    if "tools" in b: o["tools"] = {"count": len(b["tools"]), "types": sorted({t.get("type") for t in b["tools"]}), "json_chars": len(json.dumps(b["tools"]))}
    if "tool_results" in b: o["tool_results"] = f"<{len(json.dumps(b['tool_results']))} chars>"
    if "client_metadata" in b: o["client_metadata"] = shape_meta(b["client_metadata"])
    o["input"] = [shape_item(i) for i in b.get("input", [])]
    return o

def recv_exact(conn, n):
    buf = b""
    while len(buf) < n:
        chunk = conn.recv(n - len(buf))
        if not chunk: raise ConnectionError("closed")
        buf += chunk
    return buf

def read_msg(conn):
    data = b""
    while True:
        b1, b2 = recv_exact(conn, 2)
        fin, op, n = b1 & 0x80, b1 & 0x0F, b2 & 0x7F
        if n == 126: n = struct.unpack(">H", recv_exact(conn, 2))[0]
        elif n == 127: n = struct.unpack(">Q", recv_exact(conn, 8))[0]
        mask = recv_exact(conn, 4) if b2 & 0x80 else None
        payload = bytearray(recv_exact(conn, n))
        if mask:
            for i in range(len(payload)): payload[i] ^= mask[i % 4]
        if op == 8: raise ConnectionError("close frame")
        if op == 9: send_frame(conn, bytes(payload), 10); continue
        if op == 10: continue
        data += bytes(payload)
        if fin: return data.decode()

def send_frame(conn, payload, op=1):
    if isinstance(payload, str): payload = payload.encode()
    n = len(payload)
    head = bytes([0x80 | op]) + (bytes([n]) if n < 126 else bytes([126]) + struct.pack(">H", n) if n < 65536 else bytes([127]) + struct.pack(">Q", n))
    conn.sendall(head + payload)

def pick_tool(body):
    names = [t.get("name") for t in body.get("tools", [])]
    if "exec_command" in names: return "exec_command", json.dumps({"cmd": "echo hi"})
    if "shell_command" in names: return "shell_command", json.dumps({"command": "echo hi"})
    if "shell" in names: return "shell", json.dumps({"command": ["echo", "hi"]})
    if "bash" in names: return "bash", json.dumps({"command": "echo hi"})
    return None, None

def serve_ws(conn, cid):
    n = 0; calls = 0; tool = (None, None)
    while True:
        body = json.loads(read_msg(conn)); n += 1
        log({"conn": cid, "dir": "frame", "n": n, "body": shape_body(body)})
        if body.get("tools"): tool = pick_tool(body)
        rid = f"resp_fake{cid}_{n}"
        ev = lambda o: send_frame(conn, json.dumps(o))
        if n == 1: ev({"type": "codex.response.metadata", "headers": {"x-codex-turn-state": f"fake-ts-{cid}"}})
        ev({"type": "response.created", "response": {"id": rid}})
        if body.get("generate") is False:
            pass
        elif tool[0] and calls < 2:
            calls += 1
            ev({"type": "response.output_item.done", "item": {"type": "function_call", "id": f"fc_fake{n}", "call_id": f"call_fake{cid}_{n}", "name": tool[0], "arguments": tool[1]}})
        else:
            ev({"type": "response.output_item.done", "item": {"type": "message", "role": "assistant", "id": f"msg_fake{n}", "content": [{"type": "output_text", "text": "done"}]}})
        ev({"type": "response.completed", "response": {"id": rid, "usage": {"input_tokens": 10, "input_tokens_details": {"cached_tokens": 0}, "output_tokens": 1, "output_tokens_details": {"reasoning_tokens": 0}, "total_tokens": 11}}})

def handle(conn, cid):
    try:
        raw = b""
        while b"\r\n\r\n" not in raw:
            chunk = conn.recv(65536)
            if not chunk: return
            raw += chunk
        head, _, rest = raw.partition(b"\r\n\r\n")
        lines = head.decode("latin1").split("\r\n")
        method, path, _ = lines[0].split(" ", 2)
        headers = [tuple(l.split(": ", 1)) for l in lines[1:] if ": " in l]
        hd = {k.lower(): v for k, v in headers}
        is_ws = hd.get("upgrade", "").lower() == "websocket"
        log({"conn": cid, "dir": "http", "method": method, "path": path.split("?")[0], "query_keys": sorted(q.split("=")[0] for q in path.split("?")[1].split("&")) if "?" in path else [],
             "websocket": is_ws, "header_order": [k.lower() for k, _ in headers], "headers": shape_headers(headers)})
        if not is_ws:
            need = int(hd.get("content-length", "0")) - len(rest)
            body = rest + (recv_exact(conn, need) if need > 0 else b"")
            if method == "POST" and body:
                try: log({"conn": cid, "dir": "http_body", "path": path.split("?")[0], "body": shape_body(json.loads(body))})
                except Exception: log({"conn": cid, "dir": "http_body", "path": path.split("?")[0], "bytes": len(body)})
            conn.sendall(b"HTTP/1.1 404 Not Found\r\ncontent-length: 2\r\ncontent-type: application/json\r\nconnection: close\r\n\r\n{}")
            return
        accept = base64.b64encode(hashlib.sha1((hd["sec-websocket-key"] + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        conn.sendall(f"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n".encode())
        serve_ws(conn, cid)
    except ConnectionError:
        pass
    except Exception as e:
        log({"conn": cid, "dir": "error", "error": repr(e)})
    finally:
        conn.close()

srv = socket.socket(); srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
srv.bind(("127.0.0.1", PORT)); srv.listen(16)
cid = 0
while True:
    c, _ = srv.accept(); cid += 1
    threading.Thread(target=handle, args=(c, cid), daemon=True).start()
