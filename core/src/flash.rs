//! Places on the screen that light up for a moment one after another: a look
//! is a still picture, the planner thinks for seconds between two of them, and
//! an order that was shown meanwhile is gone. After a press, a thread of its
//! own looks several times a second and keeps which places changed and went
//! back to what they were, and when. Nothing of the pictures is kept.
//! Only for requests that speak of playing or of lights (`asked`).
use crate::slides::{Slide, Slides};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::vision::Frame;

/// Takes a picture of the screen now; None when it must not be looked at.
pub type Eyes = Box<dyn FnMut() -> Option<Frame> + Send>;

/// Points between two of the spots that are compared.
const STEP: f64 = 4.0;
/// Between two looks, at least.
const EVERY: Duration = Duration::from_millis(60);
/// A place that stays changed longer is the page going on, not a light.
const LONG: f64 = 2.5;
/// A light is at least this large, in points.
const SMALL: f64 = 24.0;
/// What changes under the press this soon after it answers the press.
const ANSWER: f64 = 0.7;
/// This soon after a press a change seen in a single look is a flicker.
const FLICKER: f64 = 0.3;
/// Spots that change within this of each other are one light coming up or
/// going out.
const TOGETHER: f64 = 0.2;
/// A showing starts within this after the page has answered the press.
const STARTS: f64 = 3.0;
/// A thing that moves is at the next place within this.
const STEPS: f64 = 0.35;
/// What is so many times smaller is no part of the same moving thing.
const ALIKE: f64 = 12.0;
/// So many small changes are kept, at most.
const MOST: usize = 400;
/// Nothing lit for this long after a press: the thread rests until the next.
const REST: f64 = 8.0;

/// One place that lit up: its box in points, and seconds after the press.
#[derive(Clone, Debug, PartialEq)]
pub struct Lit {
    pub at: [f64; 4],
    pub from: f64,
    pub to: f64,
}

/// A picture, one spot in STEP points each way.
#[derive(Clone, Default)]
pub(crate) struct Coarse {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 3]>,
}

impl Coarse {
    pub fn of(f: &Frame, scale: f64) -> Self {
        let s = ((STEP * scale) as usize).max(1);
        let (w, h) = (f.w / s, f.h / s);
        // The mean of the spot: letters and edges are drawn differently at
        // another resolution, but are as dark.
        let n = s.min(8);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let mut sum = [0u32; 3];
                for v in 0..n {
                    let row = (y * s + v * s / n) * f.w + x * s;
                    for u in 0..n {
                        let i = (row + u * s / n) * 4;
                        sum.iter_mut().zip(&f.data[i..i + 3]).for_each(|(a, c)| *a += *c as u32);
                    }
                }
                px.push(sum.map(|c| (c / (n * n) as u32) as u8));
            }
        }
        Self { w, h, px }
    }
}

pub(crate) fn differs(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).map(|(a, b)| (*a as i32 - b as i32).abs()).sum::<i32>() > 45
}

fn large(l: &Lit) -> bool {
    l.at[2] >= SMALL && l.at[3] >= SMALL
}

/// Whether the smaller of two lies for the most part on the other.
fn same(a: &Lit, b: &Lit) -> bool {
    let both = |k: usize| ((a.at[k] + a.at[k + 2]).min(b.at[k] + b.at[k + 2]) - a.at[k].max(b.at[k])).max(0.0);
    let area = |l: &Lit| l.at[2] * l.at[3];
    both(0) * both(1) * 2.0 >= area(a).min(area(b))
}

/// Whether two are parts of the same light: at one place and time.
fn one(a: &Lit, b: &Lit) -> bool {
    let time = a.to.min(b.to) - a.from.max(b.from);
    same(a, b) && time >= 0.0 && time * 2.0 >= (a.to - a.from).min(b.to - b.from)
}

/// Spots that changed together and went back together: one place that lit up.
struct Group {
    /// In spots: x0, y0, x1, y1 (the last ones included).
    at: [usize; 4],
    from: f64,
    to: f64,
}

/// One spot: its colour, and those it had not long ago with the time each
/// was left. One that comes back to such a colour was lit in between.
#[derive(Clone, Default)]
struct Spot {
    now: [u8; 3],
    left: Vec<([u8; 3], f64)>,
}

impl Spot {
    /// Since when it is another colour than before; negative: long since.
    fn since(&self) -> f64 {
        self.left.last().map_or(-1.0, |l| l.1)
    }

    /// The colour at a look; the time it had left this colour, if it is back.
    fn look(&mut self, c: [u8; 3], t: f64) -> Option<f64> {
        self.left.retain(|l| t - l.1 <= LONG);
        if !differs(c, self.now) {
            return None;
        }
        let back = self.left.iter().position(|l| !differs(c, l.0));
        let from = back.map(|k| self.left[k].1);
        match back {
            Some(k) => self.left.truncate(k),
            None => self.left.push((self.now, t)),
        }
        self.now = c;
        from
    }
}

/// What is kept of the looks since a press. Every spot is followed for
/// itself: what stands, moves or is drawn anew elsewhere, even on the very
/// place, hides no light.
#[derive(Default)]
pub struct Sheet {
    spots: Vec<Spot>,
    w: usize,
    h: usize,
    /// The width of the screen in points: pictures come in more than one size.
    wide: f64,
    lit: Vec<Lit>,
    fresh: Vec<Group>,
    press: Option<(f64, f64)>,
    last: f64,
}

impl Sheet {
    /// `before`: the picture from before the press at `press` (points).
    pub fn new(before: &Frame, scale: f64, press: Option<(f64, f64)>) -> Self {
        let c = Coarse::of(before, scale);
        let spots = c.px.iter().map(|p| Spot { now: *p, left: Vec::new() }).collect();
        Self { spots, w: c.w, h: c.h, wide: before.w as f64 / scale, press, ..Default::default() }
    }

    /// The sheet for the next press. What the press before it lit (a button
    /// that answers) may still glow in `before`: that is not how it looks.
    pub fn next(&self, before: &Frame, scale: f64, press: Option<(f64, f64)>) -> Self {
        let mut new = Self::new(before, scale, press);
        if (new.w, new.h) != (self.w, self.h) {
            return new;
        }
        for (n, o) in new.spots.iter_mut().zip(&self.spots) {
            let c = n.now;
            // From before this press, each: no light of what it starts.
            *n = Spot { now: o.now, left: o.left.iter().map(|l| (l.0, (l.1 - self.last).min(0.0))).collect() };
            n.look(c, 0.0);
        }
        new
    }

    /// The order so far, without what only looks like a light: a thing that
    /// moves, a page drawn anew, the whole board that says well done.
    fn kept(&self) -> Vec<Lit> {
        let every = &self.lit;
        let mut all: Vec<Lit> = Vec::new();
        // A last glow on part of a place that has just gone out.
        let after = |l: &Lit| every.iter().any(|o| same(o, l) && (l.from - o.to).abs() <= TOGETHER && l.at[2] * l.at[3] * 2.0 <= o.at[2] * o.at[3]);
        for l in every.iter().filter(|l| large(l) && !after(l)) {
            // Parts of one light: it came up or went out by degrees.
            match all.iter_mut().find(|o| one(o, l)) {
                // Almost out for a moment within a long one: that was two.
                Some(o) if l.from - o.from > TOGETHER && o.to - l.to > TOGETHER => {
                    let second = Lit { from: l.to, ..o.clone() };
                    o.to = l.from;
                    all.push(second);
                }
                Some(o) if o.at[2] * o.at[3] < l.at[2] * l.at[3] => *o = l.clone(),
                Some(_) => {}
                None => all.push(l.clone()),
            }
        }
        all.sort_by(|a, b| a.from.total_cmp(&b.from));
        // A ring that grows out of a place is one light, not a row of them.
        let mid = |l: &Lit| (l.at[0] + l.at[2] / 2.0, l.at[1] + l.at[3] / 2.0);
        let mut rings: Vec<(Lit, f64)> = Vec::new();
        for l in all {
            match rings.iter_mut().find(|(o, t)| l.from - *t <= TOGETHER && l.from > *t && l.at[2] > o.at[2] && l.at[3] > o.at[3] && (mid(o).0 - mid(&l).0).hypot(mid(o).1 - mid(&l).1) <= 2.0 * STEP) {
                Some((o, t)) => (o.at, o.to, *t) = (l.at, l.to.max(o.to), l.from),
                None => {
                    let t = l.from;
                    rings.push((l, t));
                }
            }
        }
        let all: Vec<Lit> = rings.into_iter().map(|r| r.0).collect();
        let all = &all;
        let around = |l: &Lit| {
            let mut held: Vec<(f64, f64)> = Vec::new();
            for m in all.iter().filter(|o| *o != l && o.at[2] * o.at[3] * 2.0 < l.at[2] * l.at[3]).map(mid) {
                if m.0 > l.at[0] && m.1 > l.at[1] && m.0 < l.at[0] + l.at[2] && m.1 < l.at[1] + l.at[3] && held.iter().all(|h| (h.0 - m.0).hypot(h.1 - m.1) > SMALL) {
                    held.push(m);
                }
            }
            held.len() > 1
        };
        let flicker = |l: &Lit| l.from < FLICKER && l.to <= l.from;
        let only = all.iter().all(|l| l.to <= l.from);
        // Places that change all at one moment are the page drawn anew. A few
        // that are far smaller, such as words that flicker, are not.
        let drawn = |l: &Lit| {
            let at_once = |small: f64| all.iter().filter(|o| o.from == l.from && o.at[2] * o.at[3] * small >= l.at[2] * l.at[3]).count();
            at_once(4.0) > 2 || at_once(f64::INFINITY) > 6
        };
        // A thing that moves leaves one place after another beside the last.
        let size = |l: &Lit| l.at[2] * l.at[3];
        let goes = |a: &Lit, b: &Lit| {
            let apart = |k: usize| (a.at[k].max(b.at[k]) - (a.at[k] + a.at[k + 2]).min(b.at[k] + b.at[k + 2])).max(0.0);
            let moved = (mid(a).0 - mid(b).0).hypot(mid(a).1 - mid(b).1);
            // A speck that drifts by is not the thing beside it.
            let (big, small) = (size(a).max(size(b)), size(a).min(size(b)));
            big <= small * ALIKE && b.from > a.from && b.from - a.from <= STEPS && apart(0).max(apart(1)) <= 2.0 * STEP && moved > a.at[2].min(a.at[3]) * 0.3
        };
        let moves = |l: &Lit| {
            let (came, went) = (every.iter().find(|o| goes(o, l)), every.iter().find(|o| goes(l, o)));
            came.is_some() && went.is_some() || came.is_some_and(|c| every.iter().any(|o| goes(o, c))) || went.is_some_and(|w| every.iter().any(|o| goes(w, o)))
        };
        let mut out: Vec<Lit> = all.iter().filter(|l| !around(l) && !drawn(l) && !moves(l) && (only || !flicker(l))).cloned().collect();
        // Beside an order of large places, a clock or a word is no part of it.
        let mut sizes: Vec<f64> = out.iter().map(size).collect();
        sizes.sort_by(|a, b| b.total_cmp(a));
        if let Some(second) = sizes.get(1) {
            out.retain(|l| size(l) * 6.0 >= *second);
        }
        out
    }

    fn order(&mut self) -> Vec<Lit> {
        self.settle(f64::MAX);
        let out = self.kept();
        self.lit.clear();
        out
    }

    /// Groups that no more spots can join become lights.
    fn settle(&mut self, t: f64) {
        let press = self.press;
        for g in self.fresh.extract_if(.., |g| t - g.to > TOGETHER) {
            let at = [g.at[0], g.at[1], g.at[2] + 1 - g.at[0], g.at[3] + 1 - g.at[1]].map(|v| v as f64 * STEP);
            let answers = g.from < ANSWER && press.is_some_and(|(x, y)| x >= at[0] - 8.0 && y >= at[1] - 8.0 && x <= at[0] + at[2] + 8.0 && y <= at[1] + at[3] + 8.0);
            if g.from > 0.0 && !answers {
                self.lit.push(Lit { at, from: g.from, to: g.to });
            }
        }
        self.lit.sort_by(|a, b| a.from.total_cmp(&b.from));
        // Small ones only tell of a thing that moves on from there.
        let mut over = self.lit.iter().filter(|l| !large(l)).count().saturating_sub(MOST);
        self.lit.retain(|l| {
            let keep = large(l) || over == 0;
            over -= usize::from(!keep);
            keep
        });
    }

    pub fn look(&mut self, f: &Frame, t: f64) {
        let now = Coarse::of(f, f.w as f64 / self.wide);
        let seen = std::mem::replace(&mut self.last, t);
        if (now.w, now.h) != (self.w, self.h) {
            // Of another shape: not one to compare with.
            return;
        }
        let was: Vec<f64> = self.spots.iter_mut().zip(&now.px).map(|(s, c)| s.look(*c, t).unwrap_or(-1.0)).collect();
        // What was left before the press is no light of it.
        let back: Vec<bool> = was.iter().map(|w| *w > 0.0).collect();
        for (b, from, _, _) in together(&back, &was, now.w, now.h) {
            let near = [b[0].saturating_sub(2), b[1].saturating_sub(2), b[2] + 2, b[3] + 2];
            match self.fresh.iter_mut().find(|g| meets(&near, &g.at) && (g.from - from).abs() <= TOGETHER && seen - g.to <= TOGETHER && g.to > from) {
                Some(g) => {
                    g.at = [g.at[0].min(b[0]), g.at[1].min(b[1]), g.at[2].max(b[2]), g.at[3].max(b[3])];
                    g.from = g.from.min(from);
                }
                None => self.fresh.push(Group { at: b, from, to: seen.max(from) }),
            }
        }
        self.settle(t);
    }

    /// Whether one may be lit now.
    fn glows(&self) -> bool {
        let since: Vec<f64> = self.spots.iter().map(|s| s.since()).collect();
        let on: Vec<bool> = since.iter().map(|s| *s > 0.0).collect();
        let all = together(&on, &since, self.w, self.h);
        let wide = |b: &[usize; 4]| ((b[2] - b[0] + 1).min(b[3] - b[1] + 1)) as f64 * STEP >= SMALL;
        // Spots that change one after another, side by side: a thing that moves.
        // Counted, not by the box: specks far apart make a large one.
        all.iter().any(|(b, t, patch, n)| wide(b) && !all.iter().any(|(_, u, p, m)| p == patch && u != t && (u - t).abs() <= STEPS && *m as f64 * ALIKE >= *n as f64))
    }

    /// Whether an order is being shown, and no end of it is in sight yet.
    pub fn goes_on(&self) -> bool {
        let lit = self.kept();
        let wide = |b: &[usize; 4]| ((b[2] - b[0] + 1).min(b[3] - b[1] + 1)) as f64 * STEP >= SMALL;
        // One that has just gone out is not among them yet, the first neither.
        let just = self.fresh.iter().filter(|g| g.from > 0.0 && wide(&g.at)).map(|g| g.to);
        let Some(end) = lit.iter().map(|l| l.to).chain(just).reduce(f64::max) else { return self.glows() };
        // What changes right after the press may be the page that answers it:
        // the showing is still to come.
        if lit.iter().all(|l| l.from < ANSWER) && self.last - end < STARTS {
            return true;
        }
        let gap = lit.windows(2).map(|w| w[1].from - w[0].from).fold(0.0, f64::max);
        // What goes on glowing long after is a thing of the page that moves.
        self.glows() && self.last - end < (gap * 3.0).max(3.0) || self.last - end < (gap * 1.5).max(1.2)
    }
}

/// Boxes of the spots that lie together and changed at about one time, each
/// with that time, the number of the patch it is part of and how many spots.
fn together(on: &[bool], since: &[f64], w: usize, h: usize) -> Vec<([usize; 4], f64, usize, usize)> {
    let mut out = Vec::new();
    for (n, b) in patches(on, w, h).into_iter().enumerate() {
        let all = || (b[1]..=b[3]).flat_map(|y| (b[0]..=b[2]).map(move |x| y * w + x)).filter(|i| on[*i]);
        let mut times: Vec<f64> = all().map(|i| since[i]).collect();
        times.sort_by(f64::total_cmp);
        let mut from = times[0];
        while from < f64::MAX {
            let (mut c, mut next, mut many) = ([usize::MAX, usize::MAX, 0, 0], f64::MAX, 0);
            for i in all() {
                let (x, y) = (i % w, i / w);
                if since[i] >= from && since[i] - from <= TOGETHER {
                    c = [c[0].min(x), c[1].min(y), c[2].max(x), c[3].max(y)];
                    many += 1;
                } else if since[i] > from {
                    next = next.min(since[i]);
                }
            }
            out.push((c, from, n, many));
            from = next;
        }
    }
    out
}

fn meets(a: &[usize; 4], b: &[usize; 4]) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

/// Boxes of changed spots that lie together (at most one spot between them).
pub(crate) fn patches(on: &[bool], w: usize, h: usize) -> Vec<[usize; 4]> {
    let mut seen = vec![false; on.len()];
    let mut out = Vec::new();
    for i in 0..on.len() {
        if !on[i] || seen[i] {
            continue;
        }
        let (mut b, mut todo) = ([i % w, i / w, i % w, i / w], vec![i]);
        seen[i] = true;
        while let Some(j) = todo.pop() {
            let (x, y) = (j % w, j / w);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
            for v in y.saturating_sub(2)..(y + 3).min(h) {
                for u in x.saturating_sub(2)..(x + 3).min(w) {
                    let k = v * w + u;
                    if on[k] && !seen[k] {
                        seen[k] = true;
                        todo.push(k);
                    }
                }
            }
        }
        out.push(b);
    }
    out
}

/// Whether the request is one in which an order may be shown by lights.
pub fn asked(task: &str) -> bool {
    task.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| {
        matches!(w, "play" | "game" | "light" | "lights" | "lit" | "flash" | "flashes" | "flashing" | "blink" | "blinks" | "glow" | "glows" | "sequence" | "chơi" | "sáng" | "nháy" | "chớp" | "nhấp")
    })
}

/// Whether the request is to play a game or to repeat an order that is shown,
/// and nothing else: only then may a press go out that would else be held.
pub fn plays(task: &str) -> bool {
    let task = task.to_lowercase();
    let w: Vec<&str> = task.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |all: &[&str]| all.iter().any(|p| { let p: Vec<&str> = p.split(' ').collect(); w.windows(p.len()).any(|x| x == p) });
    // Something else is to be done as well, or what is played is no game.
    const DEEDS: [&str; 43] = [
        "send", "sends", "submit", "buy", "pay", "purchase", "checkout", "delete", "remove", "book", "reserve", "subscribe", "sign", "log", "login", "post", "publish", "transfer", "order a", "order the", "order my", "place", "email",
        "gửi", "nộp", "mua", "trả tiền", "thanh toán", "xóa", "xoá", "đặt hàng", "đặt bàn", "đặt vé", "đặt phòng", "đặt mua", "đăng ký", "đăng nhập", "đăng bài", "chuyển tiền", "chuyển khoản", "hủy", "huỷ", "thư",
    ];
    const MEDIA: [&str; 24] = ["video", "videos", "song", "songs", "music", "album", "playlist", "movie", "film", "clip", "podcast", "radio", "track", "trailer", "episode", "nhạc", "bài hát", "phim", "bản nhạc", "tập", "ca khúc", "vở", "kịch", "đĩa"];
    let order = has(&["order", "sequence", "thứ tự"]) && has(&["light", "lights", "lit", "flash", "flashes", "flashing", "blink", "blinks", "glow", "glows", "sáng", "nháy", "chớp", "nhấp"]);
    !has(&DEEDS) && !has(&MEDIA) && (has(&["game", "play", "trò chơi", "chơi"]) || order)
}

struct Shared {
    sheet: Option<(Sheet, Instant, Slides)>,
}

/// The thread that looks; it ends when this is dropped.
pub struct Flashes {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

impl Flashes {
    pub fn start(mut eyes: Eyes) -> Self {
        let shared = Arc::new(Mutex::new(Shared { sheet: None }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, end) = (shared.clone(), stop.clone());
        std::thread::spawn(move || {
            while !end.load(Ordering::SeqCst) {
                let t = Instant::now();
                let pressed = s.lock().ok().and_then(|s| s.sheet.as_ref().filter(|(h, at, p)| h.last - h.kept().last().map_or(0.0, |l| l.to).max(p.end()) < REST && at.elapsed().as_secs_f64() < 60.0).map(|(_, at, _)| *at));
                if let Some(at) = pressed
                    && let Some(f) = eyes()
                    && let Ok(mut s) = s.lock()
                    && let Some((sheet, since, pictures)) = &mut s.sheet
                    && *since == at
                {
                    let t = t.saturating_duration_since(at).as_secs_f64();
                    sheet.look(&f, t);
                    pictures.look(&f, t);
                }
                std::thread::sleep(EVERY.saturating_sub(t.elapsed()).max(Duration::from_millis(5)));
            }
        });
        Self { shared, stop }
    }

    /// A press is about to go out: what lit before it has had its time.
    pub fn press(&self, before: &Frame, scale: f64, at: Option<(f64, f64)>) {
        if let Ok(mut s) = self.shared.lock() {
            let new = s.sheet.as_ref().map_or_else(|| Sheet::new(before, scale, at), |(h, ..)| h.next(before, scale, at));
            s.sheet = Some((new, Instant::now(), Slides::new(before, scale)));
        }
    }

    /// Whether an order is being shown right now.
    pub fn goes_on(&self) -> bool {
        self.shared.lock().is_ok_and(|s| s.sheet.as_ref().is_some_and(|(h, ..)| h.goes_on()))
    }

    /// Whether an order is under way, with at least one place seen.
    pub fn shows(&self) -> bool {
        self.shared.lock().is_ok_and(|s| s.sheet.as_ref().is_some_and(|(h, ..)| h.goes_on() && !h.kept().is_empty()))
    }

    /// Whether what lights up is no order: places that come by themselves,
    /// several at a time or without an end.
    pub fn crowd(&self) -> bool {
        self.shared.lock().is_ok_and(|s| s.sheet.as_ref().is_some_and(|(h, ..)| {
            let lit = h.kept();
            lit.len() > 24 || lit.iter().enumerate().filter(|(i, l)| lit[..*i].iter().any(|o| o.from < l.to - 0.1 && l.from < o.to - 0.1)).count() >= 6
        }))
    }

    pub fn any(&self) -> bool {
        self.shared.lock().is_ok_and(|s| s.sheet.as_ref().is_some_and(|(h, ..)| !h.kept().is_empty() || h.glows()))
    }

    /// How many pictures showed one after another in one place, and whether
    /// more of them are to come.
    pub fn pictures(&self) -> (usize, bool) {
        self.shared.lock().ok().and_then(|s| s.sheet.as_ref().map(|(_, _, p)| (p.count(), p.goes_on()))).unwrap_or_default()
    }

    /// Whether a picture shows, or showed just now, next to which all that lit
    /// up is small: a clock that counts ends no showing.
    pub fn larger(&self) -> bool {
        self.shared.lock().is_ok_and(|s| s.sheet.as_ref().is_some_and(|(h, _, p)| p.just_now(h.kept().iter().map(|l| l.at[2] * l.at[3]).fold(0.0, f64::max))))
    }

    pub fn take_pictures(&self) -> Vec<Slide> {
        self.shared.lock().ok().and_then(|mut s| s.sheet.as_mut().map(|(.., p)| p.take())).unwrap_or_default()
    }

    /// What lit up since the press, in its order. Each is told once.
    pub fn take(&self) -> Vec<Lit> {
        self.shared.lock().ok().and_then(|mut s| s.sheet.as_mut().map(|(h, ..)| h.order())).unwrap_or_default()
    }
}

impl Drop for Flashes {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four tiles of 100 by 80 points in a row, a thing that walks below
    /// them, and a clock.
    fn scene(t: f64, lit: &[(usize, f64, f64)], ring: bool, scale: usize) -> Frame {
        let (w, h) = (600 * scale, 300 * scale);
        let mut f = Frame { w, h, data: vec![240; w * h * 4], bgra: false };
        let mut fill = |x: f64, y: f64, bw: f64, bh: f64, c: u8| {
            let s = scale as f64;
            for row in (y * s) as usize..((y + bh) * s) as usize {
                f.data[(row * w + (x * s) as usize) * 4..(row * w + ((x + bw) * s) as usize) * 4].fill(c);
            }
        };
        for i in 0..4 {
            let x = 40.0 + 120.0 * i as f64;
            let on = lit.iter().any(|l| l.0 == i && l.1 <= t && t < l.2);
            fill(x, 60.0, 100.0, 80.0, if on { 250 } else { 90 });
            if on && ring {
                fill(x + 8.0, 68.0, 84.0, 64.0, 90);
            }
        }
        fill(20.0 + 60.0 * t, 200.0, 30.0, 30.0, 30);
        fill(500.0, 10.0, 8.0 + 6.0 * (t as usize % 3) as f64, 10.0, 30);
        f
    }

    fn run(lit: &[(usize, f64, f64)], ring: bool, scale: usize, press: Option<(f64, f64)>) -> (Vec<usize>, Sheet) {
        let mut s = Sheet::new(&scene(0.0, &[], ring, scale), scale as f64, press);
        for i in 1..90 {
            let t = i as f64 * 0.1;
            s.look(&scene(t, lit, ring, scale), t);
        }
        (s.kept().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect(), s)
    }

    #[test]
    fn the_order_in_which_places_light_up_is_kept() {
        let order = [(2, 0.35, 0.85), (0, 1.2, 1.7), (0, 1.95, 2.45), (3, 2.8, 3.3)];
        for (ring, scale) in [(false, 1), (true, 1), (true, 2)] {
            let (got, s) = run(&order, ring, scale, None);
            assert_eq!(got, [2, 0, 0, 3], "ring {ring} scale {scale}");
            assert!(!s.goes_on());
        }
    }

    #[test]
    fn words_that_flicker_take_no_light_with_them() {
        // Two words of a heading are drawn a little differently in the very
        // look in which a tile lights up, and are back when it goes out.
        let lit = [(2, 0.35, 0.85), (0, 1.25, 1.75), (3, 2.15, 2.65)];
        let with = |t: f64| {
            let mut f = scene(t, &lit, false, 1);
            if (1.25..1.75).contains(&t) {
                for (x, w) in [(40, 44), (120, 36)] {
                    for row in 8..36 {
                        f.data[(row * 600 + x) * 4..(row * 600 + x + w) * 4].fill(140);
                    }
                }
            }
            f
        };
        let mut s = Sheet::new(&with(0.0), 1.0, None);
        for i in 1..50 {
            s.look(&with(i as f64 * 0.1), i as f64 * 0.1);
        }
        let got: Vec<usize> = s.kept().iter().filter(|l| l.at[1] > 50.0).map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
        assert_eq!(got, [2, 0, 3]);
    }

    #[test]
    fn a_clock_does_not_draw_an_order_out() {
        let lit = [(2, 0.35, 0.85), (0, 1.25, 1.75), (3, 2.15, 2.65)];
        let with = |t: f64| {
            let mut f = scene(t, &lit, false, 1);
            if t % 1.4 > 0.7 {
                for row in 8..34 {
                    f.data[(row * 600 + 300) * 4..(row * 600 + 340) * 4].fill(120);
                }
            }
            f
        };
        let mut s = Sheet::new(&with(0.0), 1.0, None);
        let mut ended = None;
        for i in 1..90 {
            let t = i as f64 * 0.1;
            s.look(&with(t), t);
            if t > 1.0 && !s.goes_on() {
                ended.get_or_insert(t);
            }
        }
        let got: Vec<usize> = s.kept().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
        assert_eq!(got, [2, 0, 3]);
        assert!(ended.is_some_and(|t| t < 6.0), "{ended:?}");
    }

    #[test]
    fn pictures_at_twice_the_size_are_the_same_places() {
        // The thread's own way to the page gives the screen's full resolution.
        let lit = [(2, 0.4, 0.9), (1, 1.4, 1.9)];
        let mut s = Sheet::new(&scene(0.0, &[], false, 1), 1.0, None);
        for i in 1..40 {
            let t = i as f64 * 0.1;
            s.look(&scene(t, &lit, false, 2), t);
        }
        let got: Vec<usize> = s.order().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
        assert_eq!(got, [2, 1]);
    }

    #[test]
    fn fine_print_drawn_at_another_resolution_hides_no_light() {
        // Lines half a point wide over the tiles: grey in the picture at the
        // size of points, black and white in the one at twice the size.
        let fine = |t: f64, lit: &[(usize, f64, f64)]| {
            let mut f = scene(t, lit, false, 2);
            for y in (116..290).filter(|y| y % 16 < 8) {
                for x in (0..f.w).filter(|x| x % 2 == 0) {
                    f.data[(y * f.w + x) * 4..(y * f.w + x) * 4 + 3].fill(0);
                }
            }
            f
        };
        let big = fine(0.0, &[]);
        let (w, h) = (big.w / 2, big.h / 2);
        let mut small = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
        for y in 0..h {
            for x in 0..w {
                for c in 0..4 {
                    let at = |dx: usize, dy: usize| big.data[((y * 2 + dy) * big.w + x * 2 + dx) * 4 + c] as u32;
                    small.data[(y * w + x) * 4 + c] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) / 4) as u8;
                }
            }
        }
        let lit = [(2, 0.4, 0.9), (1, 1.4, 1.9), (3, 2.9, 3.4)];
        let mut s = Sheet::new(&small, 1.0, None);
        for i in 1..60 {
            let t = i as f64 * 0.1;
            s.look(&fine(t, &lit), t);
        }
        let got: Vec<usize> = s.order().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
        assert_eq!(got, [2, 1, 3]);
    }

    #[test]
    fn a_message_that_came_beside_a_place_hides_no_light() {
        // "Watch" stands right under the first tile as soon as the showing
        // starts, and gives way to another word at its end.
        let lit = [(2, 0.35, 1.25), (0, 1.6, 2.5), (3, 2.85, 3.75)];
        let word = |t: f64| {
            let mut f = scene(t, &lit, false, 1);
            for y in (146..158).filter(|_| t > 0.0) {
                let w = if t < 3.75 { 44 } else { 70 };
                f.data[(y * f.w + 42) * 4..(y * f.w + 42 + w) * 4].fill(30);
            }
            f
        };
        let mut s = Sheet::new(&word(0.0), 1.0, None);
        for i in 1..60 {
            let t = i as f64 * 0.1;
            s.look(&word(t), t);
        }
        let got: Vec<usize> = s.order().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
        assert_eq!(got, [2, 0, 3]);
    }

    #[test]
    fn a_light_that_grows_out_of_a_corner_is_a_light() {
        // The first look catches it just begun: a small patch off its middle.
        let whole = [(2, 0.4, 1.0), (0, 1.5, 2.1), (3, 2.6, 3.2)];
        let begun = |t: f64, at: (f64, f64)| {
            let mut f = scene(t, &whole, false, 1);
            for l in whole.iter().filter(|l| t >= l.1 && t < l.1 + 0.05) {
                let x = (40 + 120 * l.0) as f64;
                for y in 60..140usize {
                    f.data[(y * f.w + x as usize) * 4..(y * f.w + x as usize + 100) * 4].fill(90);
                }
                for y in (at.1 as usize)..(at.1 as usize + 16) {
                    f.data[(y * f.w + (x + at.0) as usize) * 4..(y * f.w + (x + at.0) as usize + 16) * 4].fill(250);
                }
            }
            f
        };
        for at in [(80.0, 64.0), (4.0, 120.0), (44.0, 92.0)] {
            let mut s = Sheet::new(&begun(0.0, at), 1.0, None);
            for i in 1..90 {
                let t = i as f64 * 0.05;
                s.look(&begun(t, at), t);
            }
            let got: Vec<usize> = s.order().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
            assert_eq!(got, [2, 0, 3], "begun at {at:?}");
        }
    }

    #[test]
    fn fine_dust_that_drifts_over_the_places_hides_no_light() {
        let order = [(2, 0.9, 1.7), (1, 2.1, 2.9), (1, 3.3, 4.1), (3, 4.5, 5.3)];
        let dusty = |t: f64| {
            let mut f = scene(t, &order, false, 2);
            for i in 0..60 {
                let x = (((i * 197 % 560) as f64 + 560.0 - (5.0 + (i * 7 % 20) as f64) * t) % 560.0 * 2.0) as usize;
                let y = (60 + i * 31 % 80) * 2;
                for row in y..y + 6 {
                    f.data[(row * f.w + x) * 4..(row * f.w + x + 6) * 4].fill(170);
                }
            }
            f
        };
        let mut s = Sheet::new(&dusty(0.0), 2.0, None);
        for i in 1..90 {
            let t = i as f64 * 0.08;
            s.look(&dusty(t), t);
            assert!(t < 1.0 || t > 5.2 || s.goes_on(), "ends at {t}");
        }
        let got: Vec<usize> = s.kept().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
        assert_eq!(got, [2, 1, 1, 3]);
    }

    #[test]
    fn a_flicker_at_the_press_is_no_part_of_the_order() {
        let l = |x: f64, from: f64, to: f64| Lit { at: [x, 60.0, 100.0, 80.0], from, to };
        let order = |lit: Vec<Lit>| Sheet { lit, ..Default::default() }.order().len();
        assert_eq!(order(vec![l(40.0, 0.1, 0.1), l(160.0, 1.0, 1.4)]), 1);
        // Short ones later, or nothing but short ones: kept.
        assert_eq!(order(vec![l(40.0, 0.9, 0.9), l(160.0, 1.5, 1.6)]), 2);
        assert_eq!(order(vec![l(40.0, 0.1, 0.1), l(160.0, 0.4, 0.4)]), 2);
    }

    #[test]
    fn a_small_change_that_stands_on_a_place_hides_no_light() {
        // A figure on each tile is drawn a little otherwise from early on.
        let lit = [(2, 1.5, 2.0), (0, 2.3, 2.8), (2, 3.1, 3.6), (3, 3.9, 4.4), (0, 4.7, 5.2)];
        let marked = |t: f64, from: f64| {
            let mut f = scene(t, &lit, false, 1);
            for i in (0..4).filter(|i| t >= from && !lit.iter().any(|l| l.0 == *i && t >= l.1 && t < l.2)) {
                for y in 88..112usize {
                    let a = (y * f.w + 82 + 120 * i) * 4;
                    f.data[a..a + 16 * 4].fill(160);
                }
            }
            f
        };
        for from in [0.1, 0.4, 1.2] {
            let mut s = Sheet::new(&scene(0.0, &[], false, 1), 1.0, None);
            for i in 1..120 {
                let t = i as f64 * 0.06;
                s.look(&marked(t, from), t);
            }
            let got: Vec<usize> = s.order().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
            assert_eq!(got, [2, 0, 2, 3, 0], "from {from}");
        }
    }

    #[test]
    fn a_light_that_comes_up_and_goes_out_by_degrees_is_one() {
        // The upper half is there a look before the lower one, both by way of
        // a colour in between, and it goes the same way.
        let lit = [(3, 1.0, 1.6), (3, 1.9, 2.5), (2, 2.8, 3.4)];
        let soft = |t: f64| {
            let mut f = scene(t, &[], false, 1);
            for l in &lit {
                for y in 60..140usize {
                    let late = if y < 100 { 0.0 } else { 0.07 };
                    let (a, b) = (t - l.1 - late, l.2 + late - t);
                    let c = if a < 0.0 || b <= 0.0 { continue } else if a < 0.06 || b < 0.07 { 170 } else { 250 };
                    let x = (y * f.w + 40 + 120 * l.0) * 4;
                    f.data[x..x + 400].fill(c);
                }
            }
            f
        };
        for step in [0.05, 0.06, 0.075] {
            let mut s = Sheet::new(&soft(0.0), 1.0, None);
            for i in 1..(5.0 / step) as usize {
                s.look(&soft(i as f64 * step), i as f64 * step);
            }
            let got: Vec<usize> = s.order().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
            assert_eq!(got, [3, 3, 2], "{step}");
        }
    }

    #[test]
    fn a_page_that_answers_first_is_not_the_end_of_the_showing() {
        let lit = [(0, 0.1, 0.3), (2, 2.4, 2.9)];
        let mut s = Sheet::new(&scene(0.0, &[], false, 1), 1.0, None);
        for i in 1..130 {
            let t = i as f64 * 0.06;
            s.look(&scene(t, &lit, false, 1), t);
            assert!(t < 0.6 || t > 3.0 || s.goes_on(), "{t}");
        }
        assert!(!s.goes_on());
    }

    #[test]
    fn two_lights_with_hardly_a_pause_are_two() {
        // It never looks quite as before in the pause between them.
        let c = |t: f64| match t {
            t if t < 1.0 => 90,
            t if t < 1.6 => 250,
            t if t < 1.8 => 130,
            t if t < 2.4 => 250,
            _ => 90,
        };
        let soft = |t: f64| {
            let mut f = scene(t, &[], false, 1);
            for y in 60..140usize {
                let x = (y * f.w + 280) * 4;
                f.data[x..x + 400].fill(c(t));
            }
            f
        };
        let mut s = Sheet::new(&soft(0.0), 1.0, None);
        for i in 1..80 {
            s.look(&soft(i as f64 * 0.06), i as f64 * 0.06);
        }
        let got = s.order();
        assert!(got.len() == 2 && got[1].from > 1.7, "{got:?}");
    }

    #[test]
    fn a_last_glow_is_no_light_of_its_own() {
        let l = |w: f64, from: f64, to: f64| Lit { at: [40.0, 60.0, w, 80.0], from, to };
        let mut s = Sheet { lit: vec![l(100.0, 1.0, 1.6), l(40.0, 1.6, 1.8), l(100.0, 2.1, 2.7)], ..Default::default() };
        assert_eq!(s.order().iter().map(|l| l.from).collect::<Vec<_>>(), [1.0, 2.1]);
    }

    #[test]
    fn a_page_drawn_anew_is_no_part_of_the_order() {
        let l = |x: f64, from: f64| Lit { at: [x, 60.0, 100.0, 80.0], from, to: from + 0.1 };
        let mut s = Sheet { lit: vec![l(40.0, 0.1), l(160.0, 0.1), l(280.0, 0.1), l(160.0, 1.0), l(40.0, 1.0), l(280.0, 2.0)], ..Default::default() };
        // Two at once may be two that the order lights together.
        assert_eq!(s.order().iter().map(|l| l.from).collect::<Vec<_>>(), [1.0, 1.0, 2.0]);
    }

    #[test]
    fn what_stays_and_what_answers_the_press_is_no_light() {
        // One that stays lit, and one that answers the press on it.
        assert!(run(&[(1, 0.5, 20.0)], false, 1, None).0.is_empty());
        assert!(run(&[(1, 0.1, 0.5)], false, 1, Some((210.0, 100.0))).0.is_empty());
        assert_eq!(run(&[(1, 0.1, 0.5), (1, 1.2, 1.7)], false, 1, Some((210.0, 100.0))).0, [1]);
    }

    #[test]
    fn a_button_that_still_glows_from_the_press_before_is_no_light() {
        // The second lit up under a press 0.2 s before this one, which comes
        // while it still glows; then the order starts with the second.
        let glow = [(1, 0.0, 0.4), (1, 1.4, 1.9), (3, 2.3, 2.8)];
        let mut old = Sheet::new(&scene(0.0, &[], false, 1), 1.0, Some((210.0, 100.0)));
        old.look(&scene(0.0, &glow, false, 1), 0.1);
        let mut s = old.next(&scene(0.0, &glow, false, 1), 1.0, Some((90.0, 100.0)));
        for i in 1..60 {
            let t = i as f64 * 0.1;
            s.look(&scene(t, &glow, false, 1), t);
        }
        let got: Vec<usize> = s.order().iter().map(|l| ((l.at[0] + l.at[2] / 2.0 - 40.0) / 120.0) as usize).collect();
        assert_eq!(got, [1, 3]);
    }

    #[test]
    fn the_whole_board_lighting_up_is_no_part_of_the_order() {
        let l = |x: f64, w: f64, from: f64| Lit { at: [x, 60.0, w, 80.0], from, to: from + 0.3 };
        let mut s = Sheet { lit: vec![l(40.0, 100.0, 1.0), l(160.0, 100.0, 2.0), l(30.0, 480.0, 3.0)], ..Default::default() };
        assert_eq!(s.order().iter().map(|l| l.from).collect::<Vec<_>>(), [1.0, 2.0]);
    }

    #[test]
    fn it_goes_on_until_no_more_comes() {
        let lit = [(2, 0.4, 0.9), (1, 2.4, 2.9)];
        let mut s = Sheet::new(&scene(0.0, &[], false, 1), 1.0, None);
        let mut went = Vec::new();
        for i in 1..90 {
            let t = i as f64 * 0.1;
            s.look(&scene(t, &lit, false, 1), t);
            went.push((i, s.goes_on()));
        }
        let at = |i: usize| went[i - 1].1;
        assert!(!at(2) && at(6) && at(15) && at(26) && at(50) && !at(65), "{went:?}");
    }

    #[test]
    fn only_requests_about_play_or_lights_are_watched() {
        assert!(asked("Play the echo game") && asked("press the lamps in the order they light, one by one: watch the lights") && asked("Chơi trò nhớ đèn"));
        assert!(!asked("Order a desk lamp") && !asked("Book the earliest slot"));
    }
}
