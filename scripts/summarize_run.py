"""Summarise one `oxidive-core run` output (JSON lines on stdin)."""
import json
import sys

label = " ".join(sys.argv[1:])
thinks, rec = [], {}
for line in sys.stdin:
    try:
        e = json.loads(line)
    except ValueError:
        continue
    if e.get("ev") == "step" and "think_ms" in e["entry"]:
        thinks.append(e["entry"]["think_ms"])
    if e.get("ev") == "done":
        rec = e
looks = sorted(set(thinks))
print(f"{label:<16} {rec.get('outcome')}  looks {rec.get('looks')}  actions {rec.get('actions')}  task {rec.get('secs')} s  think per look {looks}  refused {rec.get('refused')}  held {rec.get('held')}")
