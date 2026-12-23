//! A reflex for fly-through-the-gap games: the player falls, a key lifts it,
//! and walls with a gap come at it. Like `runner.rs`, nothing is assumed
//! about the game's numbers: the loop finds the player as the thing that
//! moves up and down in place after the start key, takes every colour then
//! on the screen as the backdrop (so walls are whatever shows new colours,
//! even over a busy, scrolling background),
//! measures gravity, the lift of one press and the key lag from the player's
//! own motion, and then keeps the player bouncing in the middle of the next
//! gap: it presses when the player, a key lag from now, would be below the
//! lowest point it should reach.
use anyhow::{Result, bail};

use crate::runner::{Host, Rect};
use crate::vision::Frame;

#[derive(Clone, Debug)]
pub struct Config {
    /// Lifts the player.
    pub key: String,
    /// Starts (and restarts) the game; None = the same key.
    pub start_key: Option<String>,
    pub games: usize,
    pub max_secs: f64,
    /// First guess, replaced by what the first presses show.
    pub lag_secs: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { key: "space".into(), start_key: None, games: 1, max_secs: 300.0, lag_secs: 0.05 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GameStats {
    pub secs: f64,
    pub presses: usize,
    pub gates: usize,
    pub ticks: usize,
    pub tick_ms: f64,
    pub lag_ms: f64,
    /// Measured, in player heights: fall acceleration (per second squared)
    /// and the height one press lifts the player.
    pub gravity: f64,
    pub lift: f64,
    pub ended: String,
}

fn far(p: &[u8], c: [u8; 3]) -> bool {
    (p[0] as i32 - c[0] as i32).abs() + (p[1] as i32 - c[1] as i32).abs() + (p[2] as i32 - c[2] as i32).abs() > 60
}

/// The middle of the last `n` values.
fn median(v: &[f64], n: usize) -> f64 {
    let mut l: Vec<f64> = v.iter().rev().take(n).copied().collect();
    l.sort_by(|a, b| a.total_cmp(b));
    l[l.len() / 2]
}

/// The curve y = a + b t + c t^2 through the points, by least squares: (a, b, c).
fn parabola(p: &[(f64, f64)]) -> Option<(f64, f64, f64)> {
    let n = p.len() as f64;
    let (mut s1, mut s2, mut s3, mut s4, mut y0, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for &(t, y) in p {
        s1 += t;
        s2 += t * t;
        s3 += t * t * t;
        s4 += t * t * t * t;
        y0 += y;
        y1 += t * y;
        y2 += t * t * y;
    }
    // Normal equations, solved by Cramer's rule.
    let det = |m: [[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = det([[n, s1, s2], [s1, s2, s3], [s2, s3, s4]]);
    if d.abs() < 1e-12 {
        return None;
    }
    let a = det([[y0, s1, s2], [y1, s2, s3], [y2, s3, s4]]) / d;
    let b = det([[n, y0, s2], [s1, y1, s3], [s2, y2, s4]]) / d;
    let c = det([[n, s1, y0], [s1, s2, y1], [s2, s3, y2]]) / d;
    Some((a, b, c))
}

fn at(f: &Frame, x: usize, y: usize) -> &[u8] {
    &f.data[(y * f.w + x) * 4..]
}

/// The colours of everything that is not an obstacle: the sky, and on a
/// busy screen also its clouds, hills, houses and ground, however they
/// scroll. Learnt from a picture taken before the first wall comes; a wall
/// is then whatever shows colours that were not there.
#[derive(Clone)]
pub struct Backdrop {
    bits: Vec<u64>,
    /// Backdrop colours that cover very little of the picture (thin lines,
    /// small details): a wall may share those.
    rare: Vec<u64>,
}

impl Backdrop {
    fn bin(p: &[u8]) -> (usize, usize, usize) {
        ((p[0] >> 3) as usize, (p[1] >> 3) as usize, (p[2] >> 3) as usize)
    }
    /// Learn the picture's colours, leaving out the columns `skip` (where
    /// the player is). Each colour counts with its near shades.
    pub fn learn(f: &Frame, skip: (usize, usize)) -> Self {
        let mut seen = vec![0u64; 512];
        let mut count = vec![0u32; 32768];
        for y in 0..f.h {
            for x in (0..f.w).filter(|x| *x < skip.0 || *x > skip.1) {
                let (r, g, b) = Self::bin(at(f, x, y));
                let i = r << 10 | g << 5 | b;
                seen[i / 64] |= 1 << (i % 64);
                count[i] += 1;
            }
        }
        let few = (f.w * f.h / 100) as u32;
        let mut rare = vec![0u64; 512];
        for i in (0..32768).filter(|&i| count[i] < few) {
            rare[i / 64] |= 1 << (i % 64);
        }
        let mut bits = vec![0u64; 512];
        for i in (0..32768).filter(|i| seen[i / 64] >> (i % 64) & 1 == 1) {
            let (r, g, b) = (i >> 10, i >> 5 & 31, i & 31);
            for r in r.saturating_sub(1)..=(r + 1).min(31) {
                for g in g.saturating_sub(1)..=(g + 1).min(31) {
                    for b in b.saturating_sub(1)..=(b + 1).min(31) {
                        let j = r << 10 | g << 5 | b;
                        bits[j / 64] |= 1 << (j % 64);
                    }
                }
            }
        }
        Self { bits, rare }
    }
    /// Is this pixel something new in front of the backdrop?
    fn solid(&self, p: &[u8]) -> bool {
        let (r, g, b) = Self::bin(p);
        let i = r << 10 | g << 5 | b;
        self.bits[i / 64] >> (i % 64) & 1 == 0
    }
    /// Could this pixel be part of a wall whose colours the backdrop has a
    /// little of? New or rare, and the same a few rows further down.
    fn wallish(&self, p: &[u8], below: &[u8]) -> bool {
        let (r, g, b) = Self::bin(p);
        let i = r << 10 | g << 5 | b;
        self.rare[i / 64] >> (i % 64) & 1 == 1 && Self::bin(below) == (r, g, b)
    }
}

/// Things that moved between two pictures taken a moment apart: boxes
/// (x0, y0, x1, y1) of compact patches of change, biggest first. Rows that
/// change from edge to edge (a scrolling ground) and patches too large to
/// be a player are left out; the thin edges of a slowly scrolling backdrop
/// make no patch at all.
pub fn movers(a: &Frame, b: &Frame) -> Vec<(usize, usize, usize, usize)> {
    if a.w != b.w || a.h != b.h || a.w < 40 || a.h < 40 {
        return Vec::new();
    }
    const C: usize = 8;
    let (gw, gh) = (a.w / C, a.h / C);
    let mut count = vec![0u8; gw * gh];
    // Per cell, the rows that changed: (first, last).
    let mut span = vec![(usize::MAX, 0usize); gw * gh];
    for y in (0..gh * C).step_by(2) {
        let mut row = Vec::new();
        for x in (0..gw * C).step_by(2) {
            let q = at(b, x, y);
            if far(at(a, x, y), [q[0], q[1], q[2]]) {
                row.push(x);
            }
        }
        if row.len() * 2 * 10 < a.w * 3 {
            for x in row {
                count[y / C * gw + x / C] += 1;
                let sp = &mut span[y / C * gw + x / C];
                *sp = (sp.0.min(y), sp.1.max(y));
            }
        }
    }
    let mut seen = vec![false; gw * gh];
    let mut out: Vec<(usize, (usize, usize, usize, usize))> = Vec::new();
    for start in 0..gw * gh {
        if seen[start] || count[start] < 3 {
            continue;
        }
        let (mut x0, mut y0, mut x1, mut y1, mut n) = (usize::MAX, usize::MAX, 0, 0, 0usize);
        let (mut top, mut bottom) = (usize::MAX, 0);
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (cx, cy) = (i % gw, i / gw);
            (x0, y0, x1, y1) = (x0.min(cx), y0.min(cy), x1.max(cx), y1.max(cy));
            n += count[i] as usize;
            (top, bottom) = (top.min(span[i].0), bottom.max(span[i].1));
            for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                let (nx, ny) = (cx as i64 + dx, cy as i64 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < gw && (ny as usize) < gh {
                    let j = ny as usize * gw + nx as usize;
                    if !seen[j] && count[j] >= 3 {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        let (bw, bh) = ((x1 - x0 + 1) * C, (y1 - y0 + 1) * C);
        if bw <= a.w / 5 && bh <= a.h / 4 {
            out.push((n, (x0 * C, top, (x1 + 1) * C - 1, bottom)));
        }
    }
    // One plain-coloured thing moving up or down shows as two strips, its
    // leading and its trailing edge: join patches that sit above each other.
    let mut i = 0;
    while i < out.len() {
        let mut j = i + 1;
        while j < out.len() {
            let (p, q) = (out[i].1, out[j].1);
            let over = p.2.min(q.2) as i64 - p.0.max(q.0) as i64;
            let gap = p.1.max(q.1) as i64 - p.3.min(q.3) as i64;
            let wide = (p.2 - p.0).max(q.2 - q.0) as i64;
            if over * 2 >= wide && gap <= wide * 3 / 2 && p.3.max(q.3) - p.1.min(q.1) <= a.h / 4 {
                out[i] = (out[i].0 + out[j].0, (p.0.min(q.0), p.1.min(q.1), p.2.max(q.2), p.3.max(q.3)));
                out.remove(j);
                j = i + 1;
            } else {
                j += 1;
            }
        }
        i += 1;
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().take(6).map(|o| o.1).collect()
}

/// The player's box (x, y, w, h) in picture `f`: what stands out from the
/// backdrop inside the patch `m` where it moved.
pub fn player_box(f: &Frame, pal: &Backdrop, m: (usize, usize, usize, usize)) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in m.1.saturating_sub(2)..=(m.3 + 2).min(f.h - 1) {
        for x in m.0.saturating_sub(2)..=(m.2 + 2).min(f.w - 1) {
            if pal.solid(at(f, x, y)) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    (x0 != usize::MAX && x1 - x0 >= 4 && y1 - y0 >= 4).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// The game's own rectangle (x0, y0, x1, y1) inside a picture of a whole
/// window or screen, around the patch `m` where the player moved: out from
/// the player to the nearest long straight edges that stand still (the
/// frame of the game, a toolbar's line). `first` is an earlier picture: a
/// wall's edge has moved since, the game's frame has not. With no such
/// edge on a side, that side stays the picture's own.
pub fn field(first: &Frame, f: &Frame, m: (usize, usize, usize, usize)) -> (usize, usize, usize, usize) {
    let (w, h) = (f.w, f.h);
    if first.w != w || first.h != h || w < 40 || h < 40 {
        return (0, 0, w.saturating_sub(1), h.saturating_sub(1));
    }
    let step = |g: &Frame, xa: usize, ya: usize, xb: usize, yb: usize| {
        let (p, q) = (at(g, xa, ya), at(g, xb, yb));
        (p[0] as i32 - q[0] as i32).abs() + (p[1] as i32 - q[1] as i32).abs() + (p[2] as i32 - q[2] as i32).abs() > 24
    };
    let (pw, ph) = (m.2 - m.0 + 1, m.3 - m.1 + 1);
    let mid = (m.1 + m.3) / 2;
    // How far an edge at column x runs up and down through the player's row.
    let vrun = |x: usize| {
        let on = |y: usize| step(f, x - 2, y, x + 2, y) && step(first, x - 2, y, x + 2, y);
        let (mut top, mut miss, mut y) = (mid, 0, mid);
        while y > 0 && miss <= 3 {
            y -= 1;
            if on(y) {
                (top, miss) = (y, 0);
            } else {
                miss += 1;
            }
        }
        let (mut bottom, mut miss, mut y) = (mid, 0, mid);
        while y + 1 < h && miss <= 3 {
            y += 1;
            if on(y) {
                (bottom, miss) = (y, 0);
            } else {
                miss += 1;
            }
        }
        bottom - top
    };
    let need = (4 * ph).max(h / 6);
    let (mut x0, mut x1) = (0, w - 1);
    for x in (2..m.0.saturating_sub(pw)).rev() {
        if vrun(x) >= need {
            x0 = x + 3;
            break;
        }
    }
    for x in (m.2 + pw).min(w)..w.saturating_sub(2) {
        if vrun(x) >= need {
            x1 = x - 3;
            break;
        }
    }
    // A row is an edge when most of it, between those sides, is one.
    let hrow = |y: usize| {
        let n = (x0..=x1).step_by(2).filter(|&x| step(f, x, y - 2, x, y + 2) && step(first, x, y - 2, x, y + 2)).count();
        n * 2 * 10 >= (x1 - x0 + 1) * 6
    };
    let (mut y0, mut y1) = (0, h - 1);
    for y in (2..m.1.saturating_sub(ph)).rev() {
        if hrow(y) {
            y0 = y + 3;
            break;
        }
    }
    for y in (m.3 + ph).min(h)..h.saturating_sub(2) {
        if hrow(y) {
            y1 = y - 3;
            break;
        }
    }
    (x0, y0, x1, y1)
}

fn crop(f: &Frame, r: (usize, usize, usize, usize)) -> Frame {
    let (w, h) = (r.2 - r.0 + 1, r.3 - r.1 + 1);
    let mut data = Vec::with_capacity(w * h * 4);
    for y in r.1..=r.3 {
        data.extend_from_slice(&f.data[(y * f.w + r.0) * 4..(y * f.w + r.2 + 1) * 4]);
    }
    Frame { w, h, data, bgra: f.bgra }
}

/// The pure part: pictures of the field (from just behind the player to its
/// right edge, full height) in, presses out.
pub struct Pilot {
    px0: usize,
    px1: usize,
    ph: f64,
    pal: Backdrop,
    /// Where the walls end, once one has shown it: the field's top and bottom.
    ceil: Option<f64>,
    floor: Option<f64>,
    /// The player's middle at the start: a safe height while no wall is in sight.
    home: f64,
    /// Since when the nearest wall has not moved: the game has stopped.
    stall: Option<(f64, f64)>,
    // Measured.
    lag: f64,
    g: f64,
    vj: f64,
    gs: Vec<f64>,
    vjs: Vec<f64>,
    lags: Vec<f64>,
    // State.
    y: f64,
    vy: f64,
    last_t: f64,
    last_press: f64,
    /// Waiting to see the last press turn the player upward.
    press_seen: bool,
    since_press: Vec<(f64, f64)>,
    /// Where the player was, look by look, since the last press showed;
    /// and what the curve through those says: (gravity, lift speed).
    arc: Vec<(f64, f64)>,
    arc_fit: Option<(f64, f64)>,
    /// The curve of the flight before the last press, and when its clock started.
    before: Option<((f64, f64, f64), f64)>,
    lag_fit: Option<f64>,
    curve: Option<(f64, f64, f64)>,
    arcs: usize,
    fit_lags: usize,
    /// The look in which the last press showed: its rise, the speed before it, its length and its time.
    turn: Option<(f64, f64, f64, f64)>,
    gap: Option<(f64, f64)>,
    gate_rear: f64,
    /// How fast walls come, pixels a second.
    wall_v: f64,
    /// How far apart the last looks were.
    dts: Vec<f64>,
    /// The gates of the last look, moved on to now.
    walls: Vec<(f64, f64, f64, f64)>,
    lost_since: f64,
    last_hash: u64,
    still_since: f64,
    pub stats: GameStats,
    trace: bool,
}

pub enum Do {
    /// Press after this many seconds (0 = now).
    Press(f64),
    Over,
}

impl Pilot {
    /// `player` is its box in pixels of the strip, `vy` its speed if known.
    pub fn new(player: (f64, f64, f64, f64), pal: Backdrop, cfg: &Config, t: f64) -> Self {
        Self {
            px0: player.0 as usize,
            px1: (player.0 + player.2) as usize,
            ph: player.3,
            pal,
            ceil: None,
            floor: None,
            home: player.1 + player.3 / 2.0,
            stall: None,
            lag: cfg.lag_secs,
            // Until measured: a fall of 40 player heights a second squared
            // and a press that lifts 1.5 heights, common for such games.
            g: 40.0 * player.3,
            vj: (2.0 * 40.0 * 1.5f64).sqrt() * player.3,
            gs: Vec::new(),
            vjs: Vec::new(),
            lags: Vec::new(),
            y: player.1,
            vy: 0.0,
            last_t: f64::NAN,
            last_press: t,
            press_seen: false,
            since_press: Vec::new(),
            arc: Vec::new(),
            arc_fit: None,
            before: None,
            lag_fit: None,
            curve: None,
            arcs: 0,
            fit_lags: 0,
            turn: None,
            gap: None,
            gate_rear: 0.0,
            wall_v: 0.0,
            dts: Vec::new(),
            walls: Vec::new(),
            lost_since: f64::NAN,
            last_hash: 0,
            still_since: f64::NAN,
            stats: GameStats::default(),
            trace: std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some(),
        }
    }

    /// Runs of rows (start, end) that stand out from the backdrop in the
    /// columns `xs`: in at least `need` of them. Specks are dropped and
    /// hairline breaks closed.
    fn runs(&self, f: &Frame, xs: &[usize], need: usize, close: usize) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut start = None;
        for y in 0..=f.h {
            let solid = y < f.h && xs.iter().filter(|&&x| self.pal.solid(at(f, x.min(f.w - 1), y))).count() >= need;
            match (solid, start) {
                (true, None) => start = Some(y),
                (false, Some(s0)) => {
                    match out.last_mut() {
                        Some(l) if s0 - l.1 <= close => l.1 = y,
                        _ => out.push((s0, y)),
                    }
                    start = None;
                }
                _ => {}
            }
        }
        out.retain(|r| r.1 - r.0 >= 3);
        out
    }

    pub fn step(&mut self, f: &Frame, t: f64) -> Vec<Do> {
        let mut out = Vec::new();
        self.stats.ticks += 1;
        let dt = if self.last_t.is_nan() { 0.0 } else { (t - self.last_t).max(1e-4) };
        let h = f.h as f64;

        let mut hash = 0xcbf29ce484222325u64;
        for y in (0..f.h).step_by(3) {
            for x in (0..f.w).step_by(3) {
                let p = at(f, x, y);
                hash = (hash ^ (p[0] as u64 + ((p[1] as u64) << 8))).wrapping_mul(0x100000001b3);
            }
        }
        let hash_changed = hash != self.last_hash;
        if hash_changed || self.still_since.is_nan() {
            self.last_hash = hash;
            self.still_since = t;
        } else if t - self.still_since >= 0.45 {
            out.push(Do::Over);
            return out;
        }

        // The player: what stands out in its own columns, about its size
        // and not part of a wall (a wall is also there just beside those
        // columns), nearest where it should be. Its middle is what counts:
        // a sprite that tilts keeps its middle.
        let pw = self.px1 - self.px0;
        let guess = self.y + self.vy * dt;
        for w in &mut self.walls {
            w.0 -= self.wall_v * dt;
            w.1 -= self.wall_v * dt;
        }
        let side = [self.px0.saturating_sub(3 + pw / 4), (self.px1 + 3 + pw / 4).min(f.w - 1)];
        let me = self
            .runs(f, &[self.px0 + pw / 4, self.px0 + pw / 2, self.px0 + 3 * pw / 4], 1, (0.2 * self.ph) as usize)
            .into_iter()
            .filter(|r| ((r.1 - r.0) as f64) < 1.7 * self.ph && ((r.1 - r.0) as f64) > 0.4 * self.ph)
            .filter(|r| {
                // Inside a wall's columns, only what is in its gap can be the player.
                let mid = (r.0 + r.1) as f64 / 2.0;
                !self.walls.iter().any(|w| w.0 - 0.3 * self.ph < self.px1 as f64 && w.1 + 0.3 * self.ph > self.px0 as f64 && (mid < w.2 || mid > w.3))
            })
            .filter(|r| {
                let rows = [r.0 + (r.1 - r.0) / 4, (r.0 + r.1) / 2, r.1 - (r.1 - r.0) / 4 - 1];
                !side.iter().any(|&x| rows.iter().filter(|&&y| self.pal.solid(at(f, x, y))).count() >= 2)
            })
            .map(|r| (r.0 + r.1) as f64 / 2.0 - self.ph / 2.0)
            .min_by(|a, b| (a - guess).abs().total_cmp(&(b - guess).abs()));
        if self.trace && me.is_none() {
            eprintln!("t={t:.3} lost: guess={guess:.0} runs={:?} sides={side:?}", self.runs(f, &[self.px0 + pw / 4, self.px0 + pw / 2, self.px0 + 3 * pw / 4], 1, (0.2 * self.ph) as usize));
        }
        match me {
            Some(mut y) => {
                if dt > 0.0 && hash_changed {
                    let v = (y - self.y) / dt;
                    if !self.press_seen && t > self.last_press && v < self.vy - 0.3 * self.vj.max(self.ph) && v < 0.0 {
                        // The press shows: the player turned upward during
                        // this look. The next look tells when exactly.
                        self.press_seen = true;
                        self.turn = Some((y - self.y, self.vy, dt, t));
                        self.since_press.clear();
                        self.arc.clear();
                        self.curve = None;
                        self.arc_fit = None;
                    } else if self.press_seen {
                        // Looks that lie wholly after the press.
                        let tm = t - dt / 2.0;
                        self.arc.push((t - self.last_press, y));
                        if self.arc.len() >= 5 {
                            // The flight between two presses is one curve:
                            // fitted through every look, it gives gravity
                            // and the lift's speed far better than any two.
                            if let Some((a, b, c)) = parabola(&self.arc) {
                                self.curve = Some((a, b, c));
                                // Where this curve leaves the one before the
                                // press is when the press took hold: the key
                                // lag, free of any one look's error.
                                let mut lag = self.lag;
                                if let Some(((pa, pb, pc), t0)) = self.before {
                                    let d = self.last_press - t0;
                                    let den = pb + 2.0 * pc * d - b;
                                    if den.abs() > self.ph {
                                        let tau = -(pa + pb * d + pc * d * d - a) / den;
                                        if (0.0..0.25).contains(&tau) {
                                            lag = tau.max(0.005);
                                            self.lag_fit = Some(lag);
                                        }
                                    }
                                }
                                let (g, vj) = (2.0 * c, -(b + 2.0 * c * lag));
                                if g > 2.0 * self.ph && vj > self.ph {
                                    self.arc_fit = Some((g, vj));
                                }
                            }
                        }
                        self.since_press.push((tm, v));
                        if let Some((dy, v_before, dt0, t_seen)) = self.turn.take() {
                            // The look that held the turn was part fall, part
                            // rise. With the clean speeds on both sides, the
                            // moment of the turn inside it (tau) follows, and
                            // from it the key lag and the lift's speed, both
                            // finer than one look.
                            let den = v_before - v + 1.5 * self.g * dt0;
                            let tau = if den.abs() > 1.0 { ((dy - v * dt0 + self.g * dt0 * dt0) / den).clamp(0.0, dt0) } else { dt0 / 2.0 };
                            if self.fit_lags == 0 {
                                self.lags.push((t_seen - dt0 + tau - self.last_press).clamp(0.005, 0.25));
                                self.lag = median(&self.lags, 9);
                            }
                            let vj = -v + self.g * (dt0 - tau + dt / 2.0);
                            if vj > self.ph && self.arcs == 0 {
                                self.vjs.push(vj);
                                self.vj = median(&self.vjs, 9);
                            }
                        } else {
                            // Fall speed grows evenly between presses: gravity.
                            let (t0, v0) = self.since_press[0];
                            if tm - t0 >= 0.06 {
                                let g = (v - v0) / (tm - t0);
                                if g > 2.0 * self.ph && self.arcs == 0 {
                                    self.gs.push(g);
                                    self.g = median(&self.gs, 15);
                                }
                            }
                        }
                    }
                    self.vy = v;
                    if let (true, Some((a, b, c))) = (self.press_seen, self.curve) {
                        // One look's place is rough (a sprite that tilts);
                        // the curve through all of them since the press is not.
                        let tau = t - self.last_press;
                        let fit = a + b * tau + c * tau * tau;
                        if (fit - y).abs() < 0.6 * self.ph {
                            y = fit;
                            self.vy = b + 2.0 * c * tau;
                        } else {
                            self.curve = None;
                            self.arc.clear();
                        }
                    }
                }
                self.y = y;
                self.lost_since = f64::NAN;
            }
            None => {
                // Not seen (crossing a wall's edge, or gone): go by physics for a moment.
                self.y = guess;
                self.vy += self.g * dt;
                if self.lost_since.is_nan() {
                    self.lost_since = t;
                } else if t - self.lost_since > 0.6 {
                    out.push(Do::Over);
                    return out;
                }
            }
        }
        self.last_t = t;

        // Walls: columns where much more stands out from the backdrop than
        // the player alone could. The gates that matter are the first two
        // whose rear is not yet behind the player.
        let step = ((self.ph / 8.0) as usize).max(1);
        let solid = |x: usize| (0..f.h).step_by(step).filter(|&y| self.pal.solid(at(f, x, y))).count() as f64 * step as f64 > 2.5 * self.ph;
        let bridge = (0.4 * self.ph) as usize;
        let mut gates: Vec<(f64, f64, f64, f64)> = Vec::new();
        let mut x = 0;
        while x < f.w && gates.len() < 2 {
            if solid(x) {
                let s = x;
                let mut e = x + step;
                // A wall may have stripes in a backdrop colour: bridge them.
                while x < f.w && x < e + bridge {
                    if solid(x) {
                        e = x + step;
                    }
                    x += step;
                }
                let (mut s, mut e) = (s, e.min(f.w));
                if e > self.px0 && e - s >= 2 * step {
                    // Its gap: the widest opening between the wall's parts,
                    // read in columns the player is not in.
                    let free = |c: &usize| *c + 2 + pw / 4 < self.px0 || *c > self.px1 + 2 + pw / 4;
                    let mut cols: Vec<usize> = [s + (e - s) / 5, (s + e) / 2, e - 1 - (e - s) / 5].into_iter().filter(free).collect();
                    if cols.is_empty() {
                        cols = [s + 1, e.saturating_sub(1 + step).max(s)].into_iter().filter(free).collect();
                    }
                    let hidden = cols.is_empty();
                    if hidden {
                        cols.push((s + e) / 2);
                    }
                    let long: Vec<(usize, usize)> = self.runs(f, &cols, cols.len().div_ceil(2), 2).into_iter().filter(|r| (r.1 - r.0) as f64 >= 0.5 * self.ph).collect();
                    // The wall's edges may be in colours the backdrop has a
                    // little of: widen it over columns that, in the rows of
                    // its parts, look like more of the same wall.
                    let rows: Vec<usize> = long.iter().flat_map(|r| (r.0..r.1.min(f.h - step)).step_by(step)).collect();
                    let more = |x: usize| !rows.is_empty() && rows.iter().filter(|&&y| self.pal.wallish(at(f, x, y), at(f, x, y + step))).count() * 5 >= rows.len() * 4;
                    let reach = self.ph as usize;
                    let (s0, e0) = (s, e);
                    while e < f.w && e < e0 + reach && more(e) {
                        e += 1;
                    }
                    while s > 0 && s + reach > s0 && more(s - 1) {
                        s -= 1;
                    }
                    if self.trace && e < f.w {
                        let n = rows.iter().filter(|&&y| self.pal.wallish(at(f, e, y), at(f, e, y + step))).count();
                        let px: Vec<&[u8]> = rows.iter().take(1).map(|&y| &at(f, e, y)[..3]).collect();
                        eprintln!("  widen core=({s0},{e0}) now=({s},{e}) stop: {n}/{} {:?} cols={cols:?} long={long:?}", rows.len(), px);
                    }
                    let (ceil, floor) = (self.ceil.unwrap_or(0.0), self.floor.unwrap_or(h));
                    let mut gap: Option<(f64, f64)> = None;
                    let mut offer = |a: f64, b: f64| {
                        if gap.is_none_or(|g| b - a > g.1 - g.0) {
                            gap = Some((a, b));
                        }
                    };
                    for w in long.windows(2) {
                        offer(w[0].1 as f64, w[1].0 as f64);
                    }
                    if let (1, Some(r)) = (long.len(), long.first()) {
                        offer(ceil, r.0 as f64);
                        offer(r.1 as f64, floor);
                    }
                    if long.len() >= 2 && e < f.w {
                        // Both parts in full view: they show where the field ends.
                        let (c, fl) = (long[0].0 as f64, long[long.len() - 1].1 as f64);
                        self.ceil = Some(self.ceil.map_or(c, |v| v.min(c)));
                        self.floor = Some(self.floor.map_or(fl, |v| v.max(fl)));
                    }
                    if (hidden || s <= self.px1 + pw) && gates.is_empty() && self.gap.is_some() && (s as f64) < self.gate_rear {
                        // The wall has reached the player: its columns are
                        // now partly the player's or cut by the picture's
                        // edge. A gap does not change: keep what was read
                        // while it was in clear view.
                        gap = self.gap;
                    }
                    if let Some((top, bottom)) = gap.filter(|g| g.1 - g.0 > 1.3 * self.ph) {
                        gates.push((s as f64, e as f64, top, bottom));
                    }
                }
            }
            x += step;
        }
        // The walls have stopped coming: the game is over, whatever still
        // moves on the screen.
        match (gates.first(), self.stall) {
            (Some(g), Some((x0, since))) if (g.1 - x0).abs() < 1.0 && g.1 < f.w as f64 - 2.0 => {
                if t - since > 0.4 {
                    out.push(Do::Over);
                    return out;
                }
            }
            (Some(g), _) => self.stall = Some((g.1, t)),
            (None, _) => self.stall = None,
        }
        // A wall's last columns may be in backdrop colours only, so it drops
        // out of sight before it has passed. Walls do not vanish: carry the
        // one we were at along at the walls' speed until it is behind.
        if let (Some((top, bottom)), true) = (self.gap, self.wall_v > 0.0 && dt > 0.0) {
            let rear = self.gate_rear - self.wall_v * dt;
            if gates.first().is_none_or(|g| g.0 > rear + 0.5 * self.ph) && rear > self.px0 as f64 - 0.25 * self.ph {
                gates.insert(0, ((rear - 2.0 * self.ph).max(0.0), rear, top, bottom));
                gates.truncate(2);
            }
        }
        self.walls = gates.clone();
        // Count a gate when it has gone behind, and learn how fast walls come.
        if let Some(g) = gates.first() {
            if self.gap.is_some() && g.0 > self.gate_rear + self.ph {
                self.stats.gates += 1;
            } else if self.gap.is_some() && dt > 0.0 && g.1 < f.w as f64 - 2.0 && self.gate_rear > g.1 {
                let v = (self.gate_rear - g.1) / dt;
                self.wall_v = if self.wall_v == 0.0 { v } else { 0.9 * self.wall_v + 0.1 * v };
            }
            self.gap = Some((g.2, g.3));
            self.gate_rear = g.1;
        } else {
            if self.gap.is_some() {
                self.stats.gates += 1;
            }
            self.gap = None;
        }

        // The lowest point the player's middle should reach in a gap: so
        // that one press's rise and fall sits in the middle of it.
        let lift = self.vj * self.vj / (2.0 * self.g);
        let half = self.ph / 2.0;
        let range = |top: f64, bottom: f64| {
            let margin = (0.16 * (bottom - top)).max(0.3 * self.ph);
            let (hi, lo) = (top + margin + lift + half, bottom - half - margin);
            if hi > lo { ((hi + lo) / 2.0, (hi + lo) / 2.0) } else { (hi, lo) }
        };
        let aim = |top: f64, bottom: f64| {
            let (hi, lo) = range(top, bottom);
            ((top + bottom) / 2.0 + lift / 2.0).clamp(hi, lo)
        };
        let mut low = match gates.first() {
            None => aim(self.home - 2.5 * self.ph, self.home + 2.5 * self.ph),
            Some(&(_, rear, top, bottom)) => {
                let mut low = aim(top, bottom);
                if let Some(&(_, _, t2, b2)) = gates.get(1) {
                    // Inside this gap, lean toward the next one: ride low
                    // when the next gap is lower, high when it is higher.
                    let (hi, lo) = range(top, bottom);
                    low += 0.7 * (aim(t2, b2).clamp(hi, lo) - low);
                    // And stop holding up as soon as a free fall would clear
                    // this gate's lower wall: a fall to a much lower gap
                    // needs every moment.
                    if self.wall_v > 0.0 && aim(t2, b2) > lo {
                        let clear = ((rear + 0.3 * self.ph - self.px0 as f64) / self.wall_v).max(0.0);
                        let fall = self.y + self.ph + self.vy * clear + 0.5 * self.g * clear * clear;
                        if fall < bottom - 0.5 * self.ph {
                            low = aim(t2, b2);
                        }
                    }
                }
                low
            }
        };
        low = low.min(self.floor.unwrap_or(h) - half - 0.25 * self.ph);
        let mut pressed = false;
        let waiting = !self.press_seen && t - self.last_press < self.lag + 2.0 * dt.max(0.016) + 0.03;
        // When will the player's middle be at its lowest allowed point?
        // If that is before the next look can answer (a key lag after it),
        // the press is set for the exact moment: looks are too far apart
        // to wait for the one that sees it there.
        if dt > 0.0 {
            self.dts.push(dt);
            if self.dts.len() > 12 {
                self.dts.remove(0);
            }
        }
        let slow = self.dts.iter().copied().fold(dt, f64::max);
        let yc = self.y + self.ph / 2.0;
        let disc = self.vy * self.vy + 2.0 * self.g * (low - yc);
        let due = if yc >= low { 0.0 } else { (-self.vy + disc.max(0.0).sqrt()) / self.g - self.lag };
        if !waiting && due <= slow {
            let due = due.max(0.0);
            out.push(Do::Press(due));
            pressed = true;
            if let Some(l) = self.lag_fit.take() {
                if self.fit_lags == 0 {
                    self.lags.clear();
                }
                self.fit_lags += 1;
                self.lags.push(l);
                self.lag = median(&self.lags, 9);
            }
            self.before = self.curve.take().filter(|_| self.arc.len() >= 6).map(|c| (c, self.last_press));
            if let Some((g, vj)) = self.arc_fit.take() {
                if self.arcs == 0 {
                    self.gs.clear();
                    self.vjs.clear();
                }
                self.arcs += 1;
                self.gs.push(g);
                self.vjs.push(vj);
                self.g = median(&self.gs, 9);
                self.vj = median(&self.vjs, 9);
            }
            self.stats.presses += 1;
            self.last_press = t + due;
            self.press_seen = false;
        }
        if self.trace && (self.stats.ticks % 4 == 0 || std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some_and(|v| v == "all")) {
            eprintln!("t={t:.3}{} gates={gates:?} y={:.0} vy={:.0} gap={:?} low={low:.0} lag={:.3} g={:.0} vj={:.0}", if pressed { " P" } else { "" }, self.y, self.vy, self.gap.map(|g| (g.0 as i32, g.1 as i32)), self.lag, self.g, self.vj);
        }
        self.stats.lag_ms = self.lag * 1e3;
        self.stats.gravity = self.g / self.ph;
        self.stats.lift = lift / self.ph;
        out
    }
}

/// Play: press the start key, find the player by its first movement, then
/// keep it in the gaps until the game is over. `area` is in points.
pub fn run(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool) -> Result<Vec<GameStats>> {
    let begin = host.now();
    let mut area = area;
    let mut games = Vec::new();
    let mut false_starts = 0;
    let mut n = 0;
    while games.len() < cfg.games.max(1) {
        n += 1;
        if n > 1 {
            host.sleep(2.0); // a game-over screen takes a moment to accept a key
        }
        // Start, and find the player: the one compact thing that moves up
        // and down in the same place, look after look. The backdrop is
        // learnt from the same picture, before any wall is in sight.
        // It must go both up and down while watched: that is what tells it
        // from a panel sliding off a game-over screen.
        let mut found = None;
        // Every moving thing is followed: (its boxes, looks since last seen).
        let mut chains: Vec<(Vec<(usize, usize, usize, usize)>, usize)> = Vec::new();
        let mut tapped = 0.0;
        let mut first: Option<Frame> = None;
        for i in 0..36 {
            // Stopped while still looking for the player: no key after that.
            if cancel() {
                games.push(GameStats { ended: "stopped".into(), ..Default::default() });
                return Ok(games);
            }
            // A press now and then keeps it in the air, with time between
            // them to see it fall.
            if i == 0 || host.now() - tapped >= 0.5 {
                host.tap(if i == 0 { cfg.start_key.as_deref().unwrap_or(&cfg.key) } else { &cfg.key })?;
                tapped = host.now();
            }
            host.sleep(0.05);
            let a = host.grab(area)?;
            host.sleep(0.04);
            let b = host.grab(area)?;
            for c in &mut chains {
                c.1 += 1;
            }
            for m in movers(&a, &b) {
                let same = |o: &(usize, usize, usize, usize)| m.0.abs_diff(o.0) <= 8 && m.2.abs_diff(o.2) <= 8 && (m.3 - m.1).abs_diff(o.3 - o.1) <= 16 && m.1.abs_diff(o.1) < b.h / 3;
                match chains.iter_mut().find(|c| c.1 > 0 && same(&c.0[c.0.len() - 1])) {
                    Some(c) => {
                        c.0.push(m);
                        c.1 = 0;
                    }
                    None => chains.push((vec![m], 0)),
                }
            }
            // At the top of its rise it hardly moves: a look or two without
            // it does not end the watch.
            if std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some() {
                eprintln!("look {i} t={:.2} chains={chains:?}", host.now());
            }
            chains.retain(|c| c.1 <= 2);
            let player = chains.iter().filter(|c| c.1 == 0).find(|c| {
                let steps: Vec<i64> = c.0.windows(2).map(|w| (w[1].1 + w[1].3) as i64 - (w[0].1 + w[0].3) as i64).collect();
                steps.iter().any(|d| *d <= -6) && steps.iter().any(|d| *d >= 6)
            });
            if let Some(mut m) = player.map(|c| c.0[c.0.len() - 1]) {
                let mut b = b;
                let mut cut = false;
                // The backdrop is learnt from the first picture: by now a
                // wall may already be in sight.
                let mut early = first.take();
                // On a whole window or screen, keep only the game's own
                // rectangle: the rest (toolbars, the page, other windows)
                // has every colour, and would hide the player and the walls.
                if let Some(first) = &mut early {
                    let r = field(first, &b, m);
                    if r != (0, 0, b.w - 1, b.h - 1) {
                        let k = b.w as f64 / area.2.max(1.0);
                        area = (area.0 + r.0 as f64 / k, area.1 + r.1 as f64 / k, (r.2 - r.0 + 1) as f64 / k, (r.3 - r.1 + 1) as f64 / k);
                        b = crop(&b, r);
                        *first = crop(first, r);
                        m = (m.0 - r.0, m.1 - r.1, m.2 - r.0, m.3 - r.1);
                        cut = true;
                        if std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some() {
                            eprintln!("field={r:?} area={area:?}");
                        }
                    }
                }
                let pal = Backdrop::learn(early.as_ref().unwrap_or(&b), (m.0.saturating_sub(6), m.2 + 6));
                if let Some(p) = player_box(&b, &pal, m) {
                    found = Some((p, pal, b.w));
                    break;
                }
                if cut {
                    // The pictures are another size from here on.
                    chains.clear();
                } else {
                    first = early;
                }
            } else if first.is_none() {
                first = Some(b);
            }
            host.sleep(0.06);
        }
        let Some(((px, py, pw, ph), pal, fw)) = found else {
            bail!("no player found: after the start key, one small thing must move up and down in place, in colours the background does not have (if the game is in plain view: the page needs keyboard focus, and the app running this needs Screen Recording permission, System Settings > Privacy & Security)");
        };
        let k = fw as f64 / area.2.max(1.0);
        // Watch from just behind the player to the area's right edge.
        let sx = px.saturating_sub(pw / 2);
        let strip = (area.0 + sx as f64 / k, area.1, area.2 - sx as f64 / k, area.3);
        let f = host.grab(strip)?;
        let k2 = f.w as f64 / (strip.2 * k).max(1.0);
        let t0 = host.now();
        let mut pilot = Pilot::new(((px - sx) as f64 * k2, py as f64 * k2, pw as f64 * k2, ph as f64 * k2), pal, cfg, t0);
        if pilot.trace {
            eprintln!("player={:?} strip={strip:?} frame={}x{}", (px, py, pw, ph), f.w, f.h);
        }
        let mut ended = "time up";
        'game: loop {
            if host.now() - begin > cfg.max_secs {
                break;
            }
            if cancel() {
                ended = "stopped";
                break;
            }
            let f = host.grab(strip)?;
            let t = host.now();
            for a in pilot.step(&f, t) {
                match a {
                    Do::Press(wait) => {
                        if wait > 0.002 {
                            host.sleep(wait);
                        }
                        host.tap(&cfg.key)?
                    }
                    Do::Over => {
                        ended = "game over";
                        break 'game;
                    }
                }
            }
        }
        let mut s = pilot.stats.clone();
        s.secs = host.now() - t0;
        s.tick_ms = s.secs * 1e3 / s.ticks.max(1) as f64;
        s.ended = ended.into();
        if ended == "game over" && s.secs < 2.0 && s.gates == 0 && false_starts < 3 {
            // Something else moved on the game-over screen: look again.
            false_starts += 1;
            continue;
        }
        games.push(s);
        if ended != "game over" {
            break;
        }
    }
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small fly-through-the-gaps game drawn in memory: keys land two
    /// frames late, pictures are one frame old.
    struct Game {
        t: f64,
        y: f64,
        vy: f64,
        on: bool,
        dead: bool,
        walls: Vec<(f64, f64)>,
        next: f64,
        passed: usize,
        keys: Vec<f64>,
        old: Option<Frame>,
        seed: u64,
    }

    const W: usize = 420;
    const H: usize = 300;
    const DT: f64 = 1.0 / 60.0;
    const SKY: [u8; 3] = [190, 227, 242];
    const GAP: f64 = 110.0;

    impl Game {
        fn tick(&mut self) {
            self.t += DT;
            let due = self.keys.iter().filter(|k| **k <= self.t).count();
            self.keys.retain(|k| *k > self.t);
            if due > 0 && !self.dead {
                self.on = true;
                self.vy = -280.0;
            }
            if !self.on || self.dead {
                return;
            }
            self.vy += 900.0 * DT;
            self.y += self.vy * DT;
            self.next -= DT;
            if self.next <= 0.0 {
                self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let top = 30.0 + ((self.seed >> 33) % 1000) as f64 / 1000.0 * (H as f64 - 60.0 - GAP);
                self.walls.push((W as f64, top));
                self.next = 1.15;
            }
            for w in &mut self.walls {
                w.0 -= 190.0 * DT;
                if w.0 < 100.0 && w.0 + 40.0 > 80.0 && (self.y < w.1 || self.y + 20.0 > w.1 + GAP) {
                    self.dead = true;
                }
            }
            let n = self.walls.len();
            self.walls.retain(|w| w.0 + 40.0 > 0.0);
            self.passed += n - self.walls.len();
            if self.y < 0.0 || self.y + 20.0 > H as f64 {
                self.dead = true;
            }
        }
        fn draw(&self) -> Frame {
            let mut data: Vec<u8> = SKY.iter().copied().chain([255]).cycle().take(W * H * 4).collect();
            let mut rect = |x0: f64, y0: f64, x1: f64, y1: f64, c: [u8; 3]| {
                for y in (y0.max(0.0) as usize)..(y1.min(H as f64) as usize) {
                    for x in (x0.max(0.0) as usize)..(x1.min(W as f64) as usize) {
                        data[(y * W + x) * 4..(y * W + x) * 4 + 3].copy_from_slice(&c);
                    }
                }
            };
            for w in &self.walls {
                rect(w.0, 0.0, w.0 + 40.0, w.1, [47, 107, 79]);
                rect(w.0, w.1 + GAP, w.0 + 40.0, H as f64, [47, 107, 79]);
            }
            rect(80.0, self.y, 100.0, self.y + 20.0, [232, 98, 44]);
            Frame { w: W, h: H, data, bgra: false }
        }
    }

    impl Host for Game {
        fn grab(&mut self, r: Rect) -> Result<Frame> {
            self.tick();
            let new = self.draw();
            let f = self.old.replace(new).unwrap_or_else(|| self.draw());
            Ok(crate::reflex::crop(&f, (r.0 as usize, r.1 as usize, r.2 as usize, r.3 as usize)))
        }
        fn tap(&mut self, _key: &str) -> Result<()> {
            self.keys.push(self.t + 2.0 * DT);
            Ok(())
        }
        fn key_down(&mut self, key: &str) -> Result<()> {
            self.tap(key)
        }
        fn key_up(&mut self, _key: &str) -> Result<()> {
            Ok(())
        }
        fn now(&mut self) -> f64 {
            self.t
        }
        fn sleep(&mut self, secs: f64) {
            for _ in 0..(secs / DT).round() as usize {
                self.tick();
            }
        }
    }

    #[test]
    fn finds_the_game_inside_a_window() {
        // A 300x200 game at (100, 60) on a page of another colour, with a
        // wall that has moved between the two pictures.
        let page = |wall: usize| {
            let (w, h) = (640, 400);
            let mut data = vec![240u8; w * h * 4];
            for y in 60..260 {
                for x in 100..400 {
                    let c: [u8; 3] = if (wall..wall + 30).contains(&x) && !(120..190).contains(&y) { [40, 120, 60] } else { [190, 227, 242] };
                    data[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&c);
                }
            }
            Frame { w, h, data, bgra: false }
        };
        let (x0, y0, x1, y1) = field(&page(340), &page(300), (150, 140, 175, 165));
        assert!((100..=106).contains(&x0) && (393..=399).contains(&x1), "{x0}..{x1}");
        assert!((60..=66).contains(&y0) && (253..=259).contains(&y1), "{y0}..{y1}");
        // A picture of the game alone stays whole.
        let f = crop(&page(300), (100, 60, 399, 259));
        assert_eq!(field(&crop(&page(340), (100, 60, 399, 259)), &f, (50, 80, 75, 105)), (0, 0, 299, 199));
    }

    #[test]
    fn flies_through_every_gap() {
        let mut g = Game { t: 0.0, y: 140.0, vy: 0.0, on: false, dead: false, walls: Vec::new(), next: 1.0, passed: 0, keys: Vec::new(), old: None, seed: 3 };
        let cfg = Config { max_secs: 45.0, ..Default::default() };
        let s = run(&mut g, &cfg, (0.0, 0.0, W as f64, H as f64), &|| false).unwrap().remove(0);
        assert!(!g.dead && g.passed >= 30, "dead {} after {} gates: {s:?}", g.dead, g.passed);
        // It measured the game: 900 / 20 heights of gravity, a lift of
        // 280^2 / (2 * 900) / 20 heights, keys 3 frames from press to picture.
        assert!((36.0..54.0).contains(&s.gravity), "{s:?}");
        assert!((1.8..2.6).contains(&s.lift), "{s:?}");
        assert!((25.0..75.0).contains(&s.lag_ms), "{s:?}");
    }
}
