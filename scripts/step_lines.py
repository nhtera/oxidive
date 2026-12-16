"""Print each step of an `oxidive-core run` (JSON lines on stdin) on one line."""
import json
import sys

for line in sys.stdin:
    try:
        e = json.loads(line)
    except ValueError:
        if line.strip():
            print(line.strip()[:200])
        continue
    if e.get("ev") == "step":
        s = e["entry"]
        t = s.get("target", {})
        r = s.get("result", {})
        what = r.get("error") or r.get("clicked") or r.get("summary") or ""
        print(f"{s['action']:<9} {json.dumps(s.get('args'))[:70]:<72} think {s.get('think_ms')}  {t.get('how') or ''} off {t.get('aim_off_by')}  | {what[:150]}")
    elif e.get("ev") == "done":
        print(f"== {e['outcome']}: {e['summary'][:120]}  looks {e['looks']} actions {e['actions']} {e['secs']} s, think {e['think_ms']} ms, find {e['find_ms']} ms, settle {e['settle_ms']} ms, refused {e['refused']} held {e['held']} reconnects {e.get('reconnects')}")
