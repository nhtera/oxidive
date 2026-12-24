#!/usr/bin/env python3
"""Measures the trial switches on this Mac, each on against off.

  trial.py rename   OXIDIVE_RECHECK: clicks a button that keeps changing name
  trial.py taps     OXIDIVE_TAP_MS: taps on a page that polls its keys
  trial.py agent    Oxidive with Claude Code as planner, against Claude Code
                    acting itself through the step tools
  trial.py again    OXIDIVE_AGAIN: a request asked again, planned anew against
                    begun with last time's steps; also on pages that changed

Opens its own Chrome window with an empty profile, and with OXIDIVE_ONLY lets
Oxidive act in that Chrome only. Moves the mouse: nobody else may use the Mac.
"""
import http.server, json, os, shutil, statistics, subprocess, sys, tempfile, threading, time, urllib.parse

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
CORE = os.environ.get("CORE", f"{ROOT}/target/release/oxidive-core")
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
MODEL = os.environ.get("MODEL", "claude-sonnet-5-5")
LOG, STATE = [], {}

TASKS = [
    ("shop.html", "In the Shoe Shop page in Chrome, search for running shoes and add 2 Road Racer 2 to the cart.", "document.getElementById('total').textContent==='238'"),
    ("todo.html", "In the Todos page in Chrome, add the todo milk and mark it done.", "window.todos.length===1&&window.todos[0].done===true"),
    ("recipes.html", "On the Recipes page in Chrome, show Vietnamese recipes that take at most 60 minutes.", "document.querySelectorAll('#l .r').length===2"),
    ("settings.html", "On the Settings page in Chrome, turn on dark mode, set the language to Tiếng Việt, set the display name to Tien and save.", "!!window.saved&&window.saved.dark&&window.saved.lang==='vi'"),
    ("flights.html", "On the Fly Cheap page in Chrome, find flights from Hanoi to Ho Chi Minh City on 24 December 2026.", "document.querySelectorAll('#list .f').length===3"),
]


class Web(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_POST(self):
        o = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if "ok" in o:
            STATE["ok"], STATE["page"] = o["ok"], o["page"]
        elif "taps" in o:
            STATE["taps"] = o["taps"]
        else:
            LOG.append(o["hit"])
        self.send_response(204)
        self.end_headers()

    def do_GET(self):
        name = os.path.basename(self.path.split("?")[0])
        path = next((p for p in (f"{HERE}/{name}", f"{ROOT}/assets/webbench/{name}") if name.endswith(".html") and os.path.isfile(p)), None)
        if not path:
            self.send_error(404)
            return
        body = open(path, encoding="utf-8").read()
        js = urllib.parse.parse_qs(urllib.parse.urlsplit(self.path).query).get("js", [""])[0]
        if js:
            body += f"<script>{js}</script>"
        check = next((c for p, _, c in TASKS if p == name), None)
        if check:
            body += "<script>setInterval(()=>{let ok=false;try{ok=!!(%s)}catch(e){}fetch('/s',{method:'POST',body:JSON.stringify({ok,page:location.search})})},300)</script>" % check
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(body.encode())


class Browser:
    """One Chrome of our own, one page at a time."""

    def __init__(self, port):
        self.port, self.dir, self.p = port, tempfile.mkdtemp(prefix="oxi-trial-"), None

    def open(self, page):
        self.close()
        STATE.clear()
        LOG.clear()
        self.p = subprocess.Popen([CHROME, f"--user-data-dir={self.dir}", "--no-first-run", "--no-default-browser-check", "--force-renderer-accessibility", "--window-size=1100,760", "--window-position=60,60", f"http://127.0.0.1:{self.port}/{page}"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        time.sleep(3.5)
        subprocess.run(["osascript", "-e", f'tell application "System Events" to set frontmost of (first process whose unix id is {self.p.pid}) to true'], capture_output=True)
        time.sleep(0.5)
        return self.p.pid

    def close(self):
        if self.p:
            self.p.terminate()
            self.p.wait()


class Steps:
    """The step tools, called directly: no model."""

    def __init__(self, pid, **env):
        e = {**os.environ, "OXIDIVE_MCP_STEPS": "1", "OXIDIVE_MCP_BACKGROUND": "0", "OXIDIVE_ONLY": str(pid), **env}
        self.p, self.n = subprocess.Popen([CORE, "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, env=e, text=True), 0

    def call(self, name, **args):
        self.n += 1
        self.p.stdin.write(json.dumps({"jsonrpc": "2.0", "id": self.n, "method": "tools/call", "params": {"name": name, "arguments": args}}) + "\n")
        self.p.stdin.flush()
        r = json.loads(self.p.stdout.readline())
        if "error" in r:
            raise RuntimeError(r["error"])
        return json.loads(r["result"]["content"][0]["text"])

    def do(self, *steps):
        return self.call("oxidive_do", steps=list(steps))["results"]

    def close(self):
        self.p.stdin.close()
        self.p.wait()


def rename(web):
    n = int(os.environ.get("N", "60"))
    for on in ("0", "1", "1", "0"):
        pid = web.open("rename.html?period=230")
        s = Steps(pid, OXIDIVE_RECHECK=on)
        t, refused, changed = [], 0, 0
        for i in range(n):
            t0 = time.time()
            r = s.do({"do": "click", "label": "Alpha"})[0]
            t.append(time.time() - t0)
            if not r["ok"]:
                refused += 1
                changed += "when you chose it" in r.get("error", "")
            time.sleep(0.037 * (i % 5))
        s.close()
        time.sleep(0.5)
        print(json.dumps({"test": "renaming", "recheck": on, "asked": n, "right": LOG.count("Alpha"), "wrong": LOG.count("Omega"), "refused": refused, "by_recheck": changed, "median_s": round(statistics.median(t), 3)}), flush=True)
        pid = web.open("rename.html")
        s = Steps(pid, OXIDIVE_RECHECK=on)
        t, bad = [], []
        for w in ["Maple", "Cedar", "Willow", "Birch", "Aspen", "Hazel", "Rowan", "Linden", "Poplar", "Spruce"] * 3:
            t0 = time.time()
            r = s.do({"do": "click", "label": w})[0]
            t.append(time.time() - t0)
            if not r["ok"]:
                bad.append(r.get("error", "")[:90])
        s.close()
        time.sleep(0.5)
        print(json.dumps({"test": "steady names", "recheck": on, "asked": 30, "hit": len(LOG), "refused": len(bad), "why": bad[:3], "median_s": round(statistics.median(t), 3)}), flush=True)


def taps(web):
    n = int(os.environ.get("N", "30"))
    for hz in ("60", "30"):
        for tap in ("0", "80", "40", "80", "0"):
            pid = web.open(f"taps.html?hz={hz}")
            s = Steps(pid, **({"OXIDIVE_TAP_MS": tap} if tap != "0" else {}))
            t = {"key": [], "mouse": []}
            for _ in range(n):
                for kind, step in (("mouse", {"do": "click", "label": "Pad"}), ("key", {"do": "key", "combo": "z"})):
                    t0 = time.time()
                    s.do(step)
                    t[kind].append(time.time() - t0)
            s.close()
            time.sleep(1)
            got = STATE.get("taps", {})
            print(json.dumps({"test": "taps", "hz": hz, "tap_ms": tap, "asked_each": n, **got, "median_key_s": round(statistics.median(t["key"]), 3), "median_click_s": round(statistics.median(t["mouse"]), 3)}), flush=True)


def agent(web):
    runs = int(os.environ.get("RUNS", "3"))
    env = {k: v for k, v in os.environ.items() if k not in ("CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT")}
    for i in range(runs):
        for page, task, _ in TASKS:
            for arm in (("oxidive", "steps") if i % 2 == 0 else ("steps", "oxidive")):
                pid = web.open(page)
                e = {**env, "OXIDIVE_ONLY": str(pid)}
                if arm == "oxidive":
                    cmd = [CORE, "run", "--task", task, "--mode", "act", "--speed", "fast", "--max-actions", "40", "--planner-url", f"cli:claude:{MODEL}"]
                else:
                    cfg = {"mcpServers": {"oxidive": {"command": CORE, "args": ["mcp"], "env": {"OXIDIVE_MCP_STEPS": "1", "OXIDIVE_MCP_BACKGROUND": "0", "OXIDIVE_ONLY": str(pid)}}}}
                    cmd = ["claude", "-p", task + " The page is already open in front.", "--model", MODEL, "--effort", "low", "--setting-sources", "", "--no-session-persistence", "--strict-mcp-config", "--mcp-config", json.dumps(cfg), "--tools", "", "--allowedTools", "mcp__oxidive__oxidive_look,mcp__oxidive__oxidive_do", "--output-format", "json"]
                t0 = time.time()
                try:
                    p = subprocess.run(cmd, env=e, capture_output=True, text=True, timeout=150, cwd=tempfile.gettempdir())
                    out, late = p.stdout, False
                except subprocess.TimeoutExpired:
                    out, late = "", True
                took = time.time() - t0
                time.sleep(0.8)
                row = {"test": "agent", "arm": arm, "page": page, "run": i, "passed": bool(STATE.get("ok")), "seconds": round(took, 1), "timeout": late}
                if arm == "steps" and out:
                    try:
                        o = json.loads(out)
                        row.update(turns=o.get("num_turns"), usd=o.get("total_cost_usd"), denied=len(o.get("permission_denials") or []))
                    except ValueError:
                        row["note"] = out[-200:]
                elif not row["passed"]:
                    row["note"] = out[-300:]
                print(json.dumps(row, ensure_ascii=False), flush=True)


# The page as it may be next time: the switch is on already; the button has
# another name. (page, what happened, script run when it opens)
CHANGED = [
    ("settings.html", "switch already on", "dark.checked=true"),
    ("todo.html", "button renamed", "add.textContent='Create item'"),
]


def again(web):
    """Each task once to learn from, then RUNS times in both arms. The arms
    keep their recordings apart, so only the "on" arm has something to repeat,
    and Tien's own recordings are neither read nor added to."""
    runs = int(os.environ.get("RUNS", "2"))
    only = [p for p in os.environ.get("PAGES", "").split(",") if p]
    env = {k: v for k, v in os.environ.items() if k not in ("CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT")}
    base = tempfile.mkdtemp(prefix="oxi-again-")

    def once(page, task, arm, i, changed=None, script=""):
        pid = web.open(page + (f"?js={urllib.parse.quote(script)}" if script else ""))
        d = f"{base}/{'off' if arm == 'off' else 'on'}"
        e = {**env, "OXIDIVE_ONLY": str(pid), "OXIDIVE_RUNS_DIR": d, "OXIDIVE_AGAIN": "1" if arm == "on" else "0"}
        cmd = [CORE, "run", "--task", task, "--mode", "act", "--speed", "fast", "--max-actions", "40", "--planner-url", f"cli:claude:{MODEL}"]
        t0 = time.time()
        try:
            p = subprocess.run(cmd, env=e, capture_output=True, text=True, timeout=150, cwd=tempfile.gettempdir())
            out, err, late = p.stdout, p.stderr, False
        except subprocess.TimeoutExpired:
            out, err, late = "", "", True
        took = time.time() - t0
        time.sleep(0.8)
        ev = []
        for line in out.splitlines():
            try:
                ev.append(json.loads(line))
            except ValueError:
                pass
        texts = [x.get("text") for x in ev if x.get("ev") == "state"]
        cut = next((k for k, x in enumerate(ev) if x.get("text") == "Checking the repeated steps"), None)
        ok = lambda x: x.get("ev") == "step" and x["entry"].get("result", {}).get("ok") and x["entry"].get("action") not in ("done", "wait", "read_text", "zoom")
        done = next((x for x in ev if x.get("ev") == "done"), {})
        row = {"test": "again", "arm": arm, "page": page, "run": i, "passed": bool(STATE.get("ok")), "said": done.get("outcome"), "seconds": round(took, 1), "looks": done.get("looks"), "actions": done.get("actions"), "timeout": late}
        if changed:
            row["changed"] = changed
        if arm == "on":
            row.update(repeated="Repeating the steps that worked last time" in texts, steps_repeated=sum(map(ok, ev[:cut])) if cut is not None else 0, steps_after=sum(map(ok, ev[cut:])) if cut is not None else None)
        if not row["passed"]:
            row["note"] = (done.get("summary") or err)[-300:]
        print(json.dumps(row, ensure_ascii=False), flush=True)
        return row["passed"]

    for page, task, _ in TASKS:
        # The shop asks before its search, and a terminal run says no.
        if page == "shop.html" or (only and page not in only):
            continue
        if not once(page, task, "learn", 0) and not once(page, task, "learn", 1):
            continue
        # Each repeat starts from the same recording: a run that had to mend
        # the repeat would otherwise switch it off for the next.
        kept = f"{base}/kept"
        shutil.rmtree(kept, ignore_errors=True)
        shutil.copytree(f"{base}/on", kept)
        todo = [(i, None, "") for i in range(runs)] + [(i, what, js) for i in range(runs) for p, what, js in CHANGED if p == page]
        for i, what, js in todo:
            for arm in (("off", "on") if i % 2 == 0 else ("on", "off")):
                shutil.rmtree(f"{base}/on")
                shutil.copytree(kept, f"{base}/on")
                once(page, task, arm, i, what, js)


if __name__ == "__main__":
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Web)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    web = Browser(srv.server_address[1])
    try:
        {"rename": rename, "taps": taps, "agent": agent, "again": again}[sys.argv[1]](web)
    finally:
        web.close()
