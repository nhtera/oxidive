#!/usr/bin/env python3
"""Which way of remembering keeps what was only seen on the screen?
Oxidive's core (debug build) drives a PRETEND app of made-up pages; no real
screen, mouse or keyboard is used. Needs Pillow.
  memory_trial.py <oxidive-core> [--planner cli:claude] [--reps 3] [--jobs 2]
                  [--arms base,saw,tool,auto,saw+auto,saw+auto+tool] [--cuts 0,6] [--cases orders,shops,booking,ledger,plain]
                  [--labels pixels,named] [--ocr <deck_ocr, built from deck_ocr.swift>]
saw: OXIDIVE_SAW; tool, auto: OXIDIVE_RECALL. pixels: Accessibility says nothing about the page.
Results go to out/<time>/results.jsonl, with every event of every run."""
import argparse, concurrent.futures as cf, itertools, json, os, pathlib, random, subprocess, threading, time
from PIL import Image, ImageDraw, ImageFont

W, H = 1000, 600
def font(n):
    for p in ('/System/Library/Fonts/Helvetica.ttc', '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf'):
        if os.path.exists(p): return ImageFont.truetype(p, n)
    return ImageFont.load_default(n)
F = {n: font(n) for n in (14, 20, 30)}
NOISE = ('Opening hours are 9 to 17', 'Delivery news for this week', 'Read our guide to indoor plants', 'Parking is behind the building', 'New: evening classes in spring',
         'Photos from the summer fair', 'Members get a free tote bag', 'The lift is out of order today', 'Lost and found: ask at the desk', 'Recipe of the day: leek soup')
TIPS = ('Plants like morning light.', 'Water the ferns twice a week.', 'Store bulbs in a dry, dark place.', 'Turn the pots a little each week.', 'Dust the leaves with a soft cloth.',
        'Repot in early spring.', 'Use rain water when you can.', 'Do not feed plants in winter.')

class Deck:
    def __init__(self, rng, named): self.r, self.named, self.s = rng, named, []
    def page(self, title, lines, buttons=None):
        els, i = [], len(self.s); buttons = (f'Page {i + 2}',) if buttons is None else buttons
        noise = self.r.sample(NOISE, 4)
        for k, n in enumerate(noise): els.append(dict(role='AXStaticText', name=n, x=20, y=120 + 60 * k, w=230, h=24))
        if self.named:
            for k, l in enumerate([title, *lines]): els.append(dict(role='AXStaticText', name=l, x=290, y=70 + 60 * k, w=660, h=40))
        bw = min(200, 660 // len(buttons) - 10)
        for k, b in enumerate(buttons): els.append(dict(role='AXButton', name=b, x=290 + k * (bw + 10), y=500, w=bw, h=44, go=i + 1))
        self.s.append(dict(title='Practice pages', png=f'{i:02}.png', elements=els, _t=title, _l=list(lines), _n=noise, _b=list(buttons)))
    def tips(self, n):
        for t in self.r.sample(TIPS, n): self.page('A tip', [t])
    def end(self): self.page('The end', ['You reached the last page.'], ()) if False else self.s.append(dict(title='Practice pages', png=f'{len(self.s):02}.png', elements=[dict(role='AXStaticText', name='The end. You reached the last page.', x=290, y=70, w=660, h=40)], _t='The end', _l=['You reached the last page.'], _n=[], _b=[]))
    def save(self, d):
        d.mkdir(parents=True)
        for s in self.s:
            im = Image.new('RGB', (W, H), '#f6f4ee'); g = ImageDraw.Draw(im)
            g.rectangle((0, 0, W, 44), fill='#284b63'); g.text((20, 10), 'Practice pages', font=F[20], fill='white')
            for k, n in enumerate(s['_n']): g.text((20, 124 + 60 * k), n, font=F[14], fill='#666')
            g.text((290, 72), s['_t'], font=F[30], fill='#222')
            for k, l in enumerate(s['_l']): g.text((290, 134 + 60 * k), l, font=F[20], fill='#222')
            for e in s['elements']:
                if e['role'] == 'AXButton':
                    g.rounded_rectangle((e['x'], e['y'], e['x'] + e['w'], e['y'] + e['h']), 8, fill='#3c6e71'); g.text((e['x'] + 12, e['y'] + 10), e['name'], font=F[20], fill='white')
            im.save(d / s['png'])
        # What a reader of the picture makes of each page (the real one, if given).
        read = json.loads(subprocess.run([a.ocr, *(str(d / s['png']) for s in self.s)], capture_output=True, text=True, check=True).stdout) if a.ocr else None
        for i, s in enumerate(self.s): s['ocr'] = [] if self.named else read[i] if read else ['Practice pages', *s['_n'], s['_t'], *s['_l'], *s['_b']]
        (d / 'deck.json').write_text(json.dumps([{k: v for k, v in s.items() if k[0] != '_'} for s in self.s]))

def orders(d, r):
    who = r.sample(['Bunny', 'Tiger', 'Panda', 'Otter', 'Zebra', 'Koala'], 4); food = ['Apple', 'Milk', 'Cake', 'Bread', 'Coffee']
    o = {w: r.choice(food) for w in who}
    for w in who: d.page('At the cafe', [f'{w} orders {o[w].lower()}.'])
    d.tips(2); w = r.choice(who); o[w] = r.choice([f for f in food if f != o[w]]); d.page('At the cafe', [f'{w} changes the order to {o[w].lower()}.']); d.tips(5)
    want = {}
    for w in r.sample(who, 4): want[len(d.s)] = o[w]; d.page('Question', [f'What does {w} get?'], food)
    d.end(); return 'Go through these practice pages one by one until the last page. Read each page and do what it asks.', want
def shops(d, r):
    names = r.sample(['Alder', 'Birch', 'Cedar', 'Elm', 'Maple'], 5); base = r.randint(40, 60); tot = r.sample(range(base, base + 12), 5)
    for n, t in zip(names, tot): s = r.randint(3, 14); d.page(f'{n} shop', [f'Desk lamp: {t - s} dollars', f'Shipping: {s} dollars'])
    d.tips(4); best = names[tot.index(min(tot))]; want = {len(d.s): best}; d.page('Choose a shop', ['Which shop do you order from?'], sorted(names)); d.end()
    return 'Go through these pages one by one until the last page. Find the shop where the desk lamp costs the least including shipping, and choose that shop when a page asks.', want
def booking(d, r):
    near = lambda v, mk: sorted({v, *(mk() for _ in range(9))}, key=lambda x: (x != v, r.random()))[:4]
    code = lambda: f'K{r.randint(100, 999)}'; gate = lambda: f'{r.choice("ABC")}{r.randint(10, 39)}'; at = lambda: f'{r.randint(6, 21):02}:{r.choice(("05", "20", "35", "50"))}'; seat = lambda: f'{r.randint(10, 29)}{r.choice("ACDF")}'
    q = []
    for what, mk in (('Booking code', code), ('Gate', gate), ('Departure', at), ('Seat', seat)): v = mk(); q.append((what, v, near(v, mk))); d.page('Your trip', [f'{what}: {v}'])
    d.tips(7); want = {}
    for what, v, opts in r.sample(q, 4): opts = r.sample(opts, 4); want[len(d.s)] = v; d.page('Check in', [f'Choose your {what.lower()}.'], opts)
    d.end(); return 'Go through these pages one by one until the last page. Read each page; the check-in at the end asks for details of the trip.', want
def ledger(d, r):
    # More facts than any short list of notes can hold, and no hint which count.
    towns = r.sample(['Aldby', 'Borre', 'Corwen', 'Dunmore', 'Elvas', 'Forli', 'Gdynia', 'Hobro', 'Ivrea', 'Jarrow', 'Kells', 'Lodi', 'Moffat', 'Narva', 'Orvieto', 'Pecs', 'Ripon', 'Selby', 'Tartu', 'Udine'], 18)
    f = {t: dict(manager=r.choice(['Ana', 'Boris', 'Chen', 'Dina', 'Emil', 'Farah', 'Goran', 'Hilde']) + ' ' + r.choice(['Kerr', 'Lund', 'Moss', 'Novak', 'Ortiz']), rent=str(r.randint(300, 990)), key=f'{r.choice("PQRST")}-{r.randint(1000, 9999)}') for t in towns}
    for t in towns: d.page(f'{t} branch', [f'Manager: {f[t]["manager"]}', f'Monthly rent: {f[t]["rent"]} euros', f'Key box code: {f[t]["key"]}'])
    want = {}
    for t, k in zip(r.sample(towns[:14], 6), ['manager', 'rent', 'key'] * 2):
        opts = r.sample(sorted({f[t][k], *r.sample(sorted({f[u][k] for u in towns} - {f[t][k]}), 3)}), 4); want[len(d.s)] = f[t][k]
        d.page('Question', [f'{t}: ' + dict(manager='who is the manager?', rent='how much is the monthly rent?', key='which code opens the key box?')[k]], opts)
    d.end(); return 'Go through these practice pages one by one until the last page. Read each page and do what it asks.', want
def plain(d, r):
    d.tips(8); d.tips(6); d.end(); return 'Go through these pages one by one until the last page.', {}
CASES = dict(orders=orders, shops=shops, booking=booking, ledger=ledger, plain=plain)

ap = argparse.ArgumentParser(); ap.add_argument('core'); ap.add_argument('--planner', default='cli:claude'); ap.add_argument('--reps', type=int, default=3); ap.add_argument('--jobs', type=int, default=2)
for k, v in dict(arms='base,saw,tool,auto,saw+auto,saw+auto+tool', cuts='6', cases='orders,shops,booking,ledger,plain', labels='pixels,named', ocr='').items(): ap.add_argument('--' + k, default=v)
a = ap.parse_args(); out = pathlib.Path('out', time.strftime('%m%d-%H%M%S')).resolve(); lock = threading.Lock()

def one(job):
    rep, case, labels, cut, arm = job; name = f'{case}-{labels}-cut{cut}-{arm}-{rep}'
    r = random.Random(f'{case}{rep}'); d = Deck(r, labels == 'named'); task, want = CASES[case](d, r); d.save(out / name); clicks = out / name / 'clicks.jsonl'
    env = dict(os.environ, OXIDIVE_FAKE_PLANNER='real', OXIDIVE_FAKE_DECK=str(out / name), OXIDIVE_FAKE_DECK_LOG=str(clicks), OXIDIVE_SAW='1' if 'saw' in arm else '0', OXIDIVE_RECALL=','.join(w for w in arm.split('+') if w in ('tool', 'auto')) or '0', OXIDIVE_WATCH='0', OXIDIVE_TEST_CUT=cut)
    for k in ('GEMINI_API_KEY', 'ANTHROPIC_API_KEY', 'OPENAI_API_KEY'): env.pop(k, None)
    p = subprocess.Popen([a.core, 'serve', '--fake'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(out / name / 'stderr.txt', 'w'), env=env, text=True)
    def send(o): p.stdin.write(json.dumps(o) + '\n'); p.stdin.flush()
    t0 = time.time(); stop = threading.Timer(600, lambda: send({'cmd': 'stop'})); stop.start(); recalls = 0; done = {}
    send(dict(cmd='start', task=task, mode='act', speed='fast', planner_url=a.planner, recent_tasks=False, max_actions=120))
    with open(out / name / 'events.jsonl', 'w') as log:
        for line in p.stdout:
            log.write(line); e = json.loads(line)
            if e['ev'] == 'step': recalls += e['entry'].get('action') == 'recall'
            if e['ev'] == 'hold': send({'cmd': 'stop'})
            if e['ev'] == 'done': done = e; break
    stop.cancel()
    try: send({'cmd': 'quit'}); p.wait(20)
    except Exception: p.kill()
    got = {}
    for l in clicks.read_text().splitlines() if clicks.exists() else []:
        c = json.loads(l)
        if c['screen'] in want and c['click']: got.setdefault(c['screen'], c['click'])
    last = max([json.loads(l)['screen'] for l in clicks.read_text().splitlines()], default=-1) if clicks.exists() else -1
    res = dict(case=case, labels=labels, cut=cut, arm=arm, rep=rep, right=sum(got.get(k) == v for k, v in want.items()), asked=len(want), answered=len(got), finished=last >= len(d.s) - 2,
               secs=round(time.time() - t0, 1), looks=done.get('looks'), think_ms=done.get('think_ms'), reconnects=done.get('reconnects'), recalls=recalls, outcome=done.get('outcome'), want=want, got=got, summary=(done.get('summary') or '')[:160])
    with lock:
        open(out / 'results.jsonl', 'a').write(json.dumps(res) + '\n'); print(name, f"{res['right']}/{res['asked']}", res['outcome'], f"{res['secs']} s, looks {res['looks']}, recalls {recalls}", flush=True)
    return res

out.mkdir(parents=True)
# One repeat of everything before the next, so a stopped run still compares all arms.
jobs = list(itertools.product(range(a.reps), a.cases.split(','), a.labels.split(','), a.cuts.split(','), a.arms.split(',')))
with cf.ThreadPoolExecutor(a.jobs) as ex: rs = list(ex.map(one, jobs))
print('\narm, labels, cut: right/asked, finished, median s, recalls per run')
for key in sorted({(r['cut'], r['labels'], r['arm']) for r in rs}):
    g = [r for r in rs if (r['cut'], r['labels'], r['arm']) == key]; s = sorted(r['secs'] for r in g)
    print(key, f"{sum(r['right'] for r in g)}/{sum(r['asked'] for r in g)}", f"{sum(r['finished'] for r in g)}/{len(g)}", s[len(s) // 2], round(sum(r['recalls'] for r in g) / len(g), 1))
