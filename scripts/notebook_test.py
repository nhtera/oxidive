#!/usr/bin/env python3
"""Real-planner test of PR 9 on Oxidive's PRETEND desktop: no screen, mouse or
keyboard is used and nothing can be sent. Needs a debug build of the core.
  run.py <oxidive-core debug binary> [--planner cli:claude] [--only follow|other|fresh|long] [--limit N]
Results: one line per case, then totals; full events in ./out-<time>.jsonl"""
import argparse, json, os, subprocess, threading, time, unicodedata

# (first request, second request, what the clipboard must hold at the end)
PUT = 'Put exactly this text on the clipboard with the clipboard tool, then finish: '
FOLLOW = [
 (PUT + 'blue kite', 'now the same text in capital letters', 'BLUE KITE'),
 (PUT + 'Meeting at 3 pm', 'change it to 5 pm', 'Meeting at 5 pm'),
 (PUT + 'apples, pears', 'add plums at the end of that list', 'apples, pears, plums'),
 (PUT + '120', 'double that number and put the result on the clipboard', '240'),
 (PUT + 'Hello Minh', 'now one for Lan too, same wording', 'Hello Lan'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: Họp lúc 9 giờ', 'đổi thành 10 giờ', 'Họp lúc 10 giờ'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: Chào Hoa', 'làm y vậy cho Nam', 'Chào Nam'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: cam, táo', 'thêm xoài vào cuối danh sách đó', 'cam, táo, xoài'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: mèo đen', 'viết hoa hết chữ đó', 'MÈO ĐEN'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: 50', 'cộng thêm 25 rồi chép kết quả', '75'),
]
# Written after the first wording was measured, to check a new one on cases it
# was not made from.
OTHER = [
 (PUT + 'red, green', 'put blue in front of those', 'blue, red, green'),
 (PUT + 'Dinner on Friday', 'actually Saturday', 'Dinner on Saturday'),
 (PUT + '90', 'take 15 off and copy what is left', '75'),
 (PUT + 'Dear Anna', 'same thing but for Peter', 'Dear Peter'),
 (PUT + 'one two three', 'without the last word', 'one two'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: bút, vở, thước', 'bỏ cái cuối đi', 'bút, vở'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: Hẹn thứ hai', 'à nhầm, thứ ba', 'Hẹn thứ ba'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: 200', 'chia đôi số đó rồi chép lại', '100'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: Cảm ơn chị Mai', 'gửi cho anh Tú thì viết sao, chép giúp mình', 'Cảm ơn anh Tú'),
 ('Chép đúng chữ này vào clipboard rồi kết thúc: nhà xanh', 'đổi màu thành đỏ', 'nhà đỏ'),
]
# The second request has nothing to do with the first.
FRESH = [(a, PUT + b, b) for (a, _, _), b in zip(FOLLOW, ['green lamp', 'Lunch at noon', 'bread', '7', 'Good night', 'ghế gỗ', 'trời mưa', 'sữa', 'chó trắng', '900'])]
ITEMS = ['ant', 'bee', 'cat', 'dog', 'eel', 'fox', 'gnu', 'hen', 'ibis', 'jay', 'kiwi', 'lynx']
LONG = 'Put each of these words on the clipboard, one word per reply, in order, one clipboard call at a time: ' + ', '.join(ITEMS) + '. After the last one, put the word END on the clipboard, then finish.'
FIX = 'the closing word must be MANGO, not END'

norm = lambda s: ' '.join(unicodedata.normalize('NFC', s or '').split()).strip(' ."')

class Core:
    def __init__(self, a, log):
        env = dict(os.environ, OXIDIVE_FAKE_PLANNER='real')
        for k in ('GEMINI_API_KEY', 'ANTHROPIC_API_KEY', 'OPENAI_API_KEY'): env.pop(k, None)
        self.p = subprocess.Popen([a.core, 'serve', '--fake'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=env, text=True)
        self.a, self.log = a, log
    def send(self, o): self.p.stdin.write(json.dumps(o) + '\n'); self.p.stdin.flush()
    def drop_planner(self):
        """End only this core's own planner process, as a lost connection."""
        for pid in subprocess.run(['pgrep', '-P', str(self.p.pid)], capture_output=True, text=True).stdout.split(): os.kill(int(pid), 15)
    def task(self, text, recent, say_at=0, say='', drop_at=()):
        t0, clip, n = time.time(), [], 0
        stop = threading.Timer(300, lambda: self.send({'cmd': 'stop'})); stop.start()
        self.send(dict(cmd='start', task=text, mode='act', speed='fast', planner_url=self.a.planner, recent_tasks=recent))
        for line in self.p.stdout:
            e = json.loads(line); self.log.write(line)
            if e['ev'] == 'step' and e['entry'].get('action') == 'clipboard' and e['entry'].get('args', {}).get('text'):
                clip.append(e['entry']['args']['text']); n += 1
                if n == say_at: self.send({'cmd': 'say', 'text': say})
                if n in drop_at: self.drop_planner()
            # Asking the user back is an answer: nobody is here to reply.
            if e['ev'] == 'hold': self.send({'cmd': 'stop'})
            if e['ev'] == 'done':
                stop.cancel(); time.sleep(.3)
                return clip, e, time.time() - t0
        raise SystemExit('the core ended')
    def quit(self): self.send({'cmd': 'quit'}); self.p.wait(20)

ap = argparse.ArgumentParser(); ap.add_argument('core'); ap.add_argument('--planner', default='cli:claude'); ap.add_argument('--only', default=''); ap.add_argument('--limit', type=int, default=99)
a = ap.parse_args(); log = open(time.strftime('out-%H%M%S.jsonl'), 'w'); totals = {}
def score(arm, ok, note):
    g, n = totals.get(arm, (0, 0)); totals[arm] = (g + ok, n + 1); print('PASS' if ok else 'FAIL', arm, note, flush=True)
def pairs(name, cases, recent):
    for first, second, want in cases[:a.limit]:
        c = Core(a, log); c.task(first, recent); clip, e, s = c.task(second, recent); c.quit()
        got = clip[-1] if clip else ''
        score(name, norm(got) == norm(want), f'{second!r}: want {want!r}, got {clip!r} ({s:.0f} s, {e.get("outcome")}: {e.get("summary")!r})')
if a.only in ('', 'follow'):
    pairs('follow-up, memory on', FOLLOW, True); pairs('follow-up, memory off', FOLLOW, False)
if a.only in ('', 'other'): pairs('other follow-ups, memory on', OTHER, True)
if a.only in ('', 'fresh'): pairs('new request, memory on', FRESH, True)
if a.only in ('', 'long'):
    for i in range(min(3, a.limit)):
        c = Core(a, log); clip, e, s = c.task(LONG, True, 3, FIX, (6, 10)); c.quit(); words = [norm(w).lower() for w in clip]
        ok = bool(words) and words[-1] == 'mango' and 'end' not in words and all(w in words for w in ITEMS)
        score('long task, 2 drops', ok, f'{words} repeated {len(words) - len(set(words))}, reconnects {e.get("reconnects")} ({s:.0f} s)')
print('\n'.join(f'{k}: {g}/{n}' for k, (g, n) in totals.items()))
