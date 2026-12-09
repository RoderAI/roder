"""Per-call prompt-cache lag from Roder wire logs (`run.py --wire-log`).

not reused = the previous request's input tokens minus this request's cached
tokens, for consecutive incremental requests on one thread. It can be
negative: the previous response's output is cacheable too. The `instructions`
request field is split out, because the Codex backend reports it separately
in `usage.attribution` and never serves it from the cache.

usage: python3 -I wire_lag.py [-v] WIRE.jsonl...
"""
import json, statistics, sys, collections
def calls(path):
    out = collections.defaultdict(list); pending = {}
    for line in open(path):
        d = json.loads(line); t = d.get("thread_id")
        if d["dir"] == "send":
            b = d["body"]
            pending[t] = {"incremental": "previous_response_id" in b, "has_instructions": "instructions" in b,
                          "cm": sorted((b.get("client_metadata") or {}).keys()), "n_input": len(b.get("input", []))}
        elif d["event"].get("type") == "response.completed":
            u = d["event"].get("usage") or {}
            rf = (u.get("attribution") or {}).get("request_fields") or {}
            c = pending.pop(t, {})
            c.update(prompt=u.get("input_tokens", 0), cached=(u.get("input_tokens_details") or {}).get("cached_tokens", 0),
                     instr=(rf.get("instructions") or {}).get("input_tokens", 0),
                     instr_cached=(rf.get("instructions") or {}).get("cached_tokens", 0),
                     tools=(rf.get("tools") or {}).get("input_tokens", 0),
                     tools_cached=(rf.get("tools") or {}).get("cached_tokens", 0))
            out[t].append(c)
    return out
def main(paths, verbose=False):
    nr = []; nr_wo = []; ic = []
    for p in paths:
        for t, cs in calls(p).items():
            if verbose:
                for c in cs: print(p.split("/")[-2], c)
            for a, b in zip(cs, cs[1:]):
                if b["prompt"] < a["prompt"] or not b["incremental"]: continue  # compaction / new chain
                nr.append(a["prompt"] - b["cached"]); nr_wo.append(a["prompt"] - b["cached"] - b["instr"] + b["instr_cached"])
                ic.append(b["instr_cached"])
    if not nr: print("no pairs"); return
    f = lambda xs: f"median {statistics.median(xs):,.0f} mean {statistics.fmean(xs):,.0f} >1000: {sum(x>1000 for x in xs)/len(xs):.0%}"
    print(f"pairs {len(nr)} | not reused: {f(nr)} | excluding uncached instructions field: {f(nr_wo)} | instructions cached tokens max {max(ic)}")
if __name__ == "__main__":
    v = "-v" in sys.argv; main([a for a in sys.argv[1:] if a != "-v"], v)
