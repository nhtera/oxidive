#!/usr/bin/env python3
"""Speed benchmark: run fixed live tasks a few times and print JSON.

    GEMINI_API_KEY=... python3 scripts/bench.py [--runs 2] [--json out.json]

Each task runs through the real planner on this Mac (it moves the mouse).
Reported per task: median seconds, time to first action, think, find and
settle, and whether every run finished. Compare two JSON files to see what
a change bought.
"""
import json
import os
import statistics
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target", "release", "oxidive-core")

TASKS = [
    ("settings_tour", "In System Settings, open Wi-Fi, then Battery, then Displays, one at a time.", "System Settings"),
    ("calculator", "Open Calculator and compute 1234 times 56. Tell me the result in your summary.", "Calculator"),
    ("web_heading", "Open https://example.com in the browser and tell me the main heading on the page.", None),
    ("open_bluetooth", "Open Bluetooth settings.", "System Settings"),
]


# --prewarm: open the planner session before the task, as the command bar does.
EXTRA = ["--prewarm"] if "--prewarm" in sys.argv else []


def quit_app(name):
    subprocess.run(["osascript", "-e", f'tell application "{name}" to quit'], capture_output=True, timeout=10)


def run_once(task):
    t0 = time.time()
    out = subprocess.run([BIN, "run", "--task", task, "--mode", "act", "--speed", "fast", "--yes-holds", "--max-actions", "30"] + EXTRA,
                         capture_output=True, text=True, timeout=240).stdout
    first_action = None
    done = None
    for line in out.splitlines():
        try:
            ev = json.loads(line)
        except ValueError:
            continue
        if ev.get("ev") == "state" and ev.get("state") == "acting" and first_action is None:
            first_action = ev.get("elapsed_ms")
        if ev.get("ev") == "done":
            done = ev
    wall = time.time() - t0
    if not done:
        return {"ok": False, "wall_s": round(wall, 1)}
    return {
        "ok": done.get("outcome") == "done",
        "secs": done.get("secs"),
        "first_action_ms": first_action,
        "actions": done.get("actions"),
        "think_ms": done.get("think_ms"),
        "find_ms": done.get("find_ms"),
        "settle_ms": done.get("settle_ms"),
    }


def main():
    runs = int(sys.argv[sys.argv.index("--runs") + 1]) if "--runs" in sys.argv else 2
    out_path = sys.argv[sys.argv.index("--json") + 1] if "--json" in sys.argv else None
    report = {"at": time.strftime("%Y-%m-%dT%H:%M:%S"), "runs": runs, "tasks": {}}
    for key, task, app in TASKS:
        results = []
        for _ in range(runs):
            if app:
                quit_app(app)
                time.sleep(1)
            results.append(run_once(task))
        ok = [r for r in results if r.get("ok")]
        med = lambda k: round(statistics.median([r[k] for r in ok if r.get(k) is not None]), 1) if ok else None
        report["tasks"][key] = {"passed": f"{len(ok)}/{runs}", "secs": med("secs"), "first_action_ms": med("first_action_ms"),
                                "think_ms": med("think_ms"), "find_ms": med("find_ms"), "settle_ms": med("settle_ms"), "actions": med("actions")}
        print(key, json.dumps(report["tasks"][key]), file=sys.stderr, flush=True)
    text = json.dumps(report, indent=2)
    if out_path:
        with open(out_path, "w") as f:
            f.write(text)
    print(text)


if __name__ == "__main__":
    main()
