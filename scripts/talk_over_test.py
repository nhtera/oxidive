#!/usr/bin/env python3
"""Talking over a task while a REAL planner thinks, on Oxidive's PRETEND
desktop: no screen, mouse, keyboard or real clipboard is used and nothing can
be sent. Compares two debug builds of the core, turn about.
  talk_over_test.py <old oxidive-core> <new oxidive-core> [--rounds 8] [--planner cli:claude]
The task puts words on the clipboard one reply at a time. After the second,
and WAIT seconds into the next answer, the user takes the rest back.
For each run: taken = from the words to when the core took them; answered =
to the first action after them; after = words put there that were taken back."""
import argparse, json, os, statistics, subprocess, threading, time

ITEMS = ['ant', 'bee', 'cat', 'dog', 'eel', 'fox']
TASK = 'Put each of these words on the clipboard, one word per reply, in order, one clipboard call at a time: ' + ', '.join(ITEMS) + '. Then finish.'
WORDS = 'no, stop with those words: put MANGO on the clipboard instead, then finish'
WAIT = 0.8

def run(core, planner, log):
    env = dict(os.environ, OXIDIVE_FAKE_PLANNER='real')
    for k in ('GEMINI_API_KEY', 'ANTHROPIC_API_KEY', 'OPENAI_API_KEY', 'OXIDIVE_PLANNER_KEY', 'OXIDIVE_REASONING'):
        env.pop(k, None)
    p = subprocess.Popen([core, 'serve', '--fake'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, text=True)
    lock, said, r = threading.Lock(), [None], dict(taken=None, answered=None, after=0, last='', end='no end', reconnects=None)
    def send(o):
        with lock:
            p.stdin.write(json.dumps(o) + '\n'); p.stdin.flush()
    def speak():
        said[0] = time.time(); send(dict(cmd='say', text=WORDS, hands_free=False))
    def give_up():
        try: send({'cmd': 'stop'})
        except OSError: pass
    stop = threading.Timer(120, give_up); stop.daemon = True; stop.start()
    n = 0
    send(dict(cmd='start', task=TASK, mode='act', speed='fast', planner_url=planner))
    for line in p.stdout:
        e = json.loads(line); log.write(line)
        x = e.get('entry', {}) if e['ev'] == 'step' else {}
        since = round(time.time() - said[0], 2) if said[0] else None
        if x.get('action') == 'user_adds' and r['taken'] is None:
            r['taken'] = since
        elif x.get('action') == 'clipboard' and x.get('args', {}).get('text') and x.get('result', {}).get('ok'):
            r['last'] = x['args']['text']; n += 1
            if n == 2: threading.Timer(WAIT, speak).start()
            if since is not None:
                r['answered'] = r['answered'] or since
                r['after'] += r['last'].strip().lower() in ITEMS
        elif e['ev'] == 'hold':
            give_up()  # it asks the user back: nobody is here to answer
        elif e['ev'] in ('done', 'error'):
            r['end'] = e.get('outcome') or e.get('text') or e['ev']
            r['reconnects'] = e.get('reconnects')
            break
    stop.cancel(); p.kill(); p.wait()
    r['right'] = r['last'].strip(' ."').upper() == 'MANGO' and r['after'] == 0
    return r

def main():
    a = argparse.ArgumentParser(); a.add_argument('old'); a.add_argument('new')
    a.add_argument('--rounds', type=int, default=8); a.add_argument('--planner', default='cli:claude')
    a = a.parse_args()
    got = {'old': [], 'new': []}
    with open(f'talk-over-{int(time.time())}.jsonl', 'w') as log:
        for i in range(a.rounds):
            for who in (('old', 'new') if i % 2 == 0 else ('new', 'old')):
                log.write(json.dumps(dict(ev='run', build=who, round=i)) + '\n')
                r = run(getattr(a, who), a.planner, log); got[who].append(r); print(who, r, flush=True)
    for who, rs in got.items():
        m = lambda k: (lambda v: f'{statistics.median(v):.2f} s ({min(v):.2f} to {max(v):.2f}, {len(v)} runs)' if v else 'never')([r[k] for r in rs if r[k] is not None])
        print(f"{who}: right {sum(r['right'] for r in rs)}/{len(rs)}, taken {m('taken')}, answered {m('answered')}, taken back but put there {sum(r['after'] for r in rs)}, reconnects {[r['reconnects'] for r in rs]}")
main()
