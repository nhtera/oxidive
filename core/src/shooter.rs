//! A local player for games where a launcher at the bottom is turned by holding
//! a key, shoots balls at others that hang above, and three of one colour that
//! touch go away. How far a held key turns the launcher cannot be guessed from
//! a picture; here each shot is watched and tells it:
//!   1. A shot is the round patch that moves on a line. It shows how big a ball
//!      is, which way the launcher pointed, and where the ball came to rest,
//!      which fixes the places of all the others.
//!   2. The turn between two shots over the time the key was held is the speed
//!      of turning; every later shot corrects it.
//!   3. Each angle is tried out in the head, with its bounces off the walls,
//!      and the one that takes most balls away is shot.
use anyhow::{Result, bail};
use std::collections::{HashMap, HashSet};

use crate::runner::{Host, Rect};
use crate::vision::Frame;

type Rgb = [u8; 3];
type P = (f64, f64);
type Cell = (i32, i32);

#[derive(Clone, Debug)]
pub struct Config {
    /// Turn left, turn right, shoot.
    pub keys: [String; 3],
    pub start_key: Option<String>,
    pub max_secs: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { keys: ["left", "right", "up"].map(String::from), start_key: None, max_secs: 300.0 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub secs: f64,
    pub shots: usize,
    /// Shots after which fewer balls hung there.
    pub hits: usize,
    pub left: usize,
    /// Degrees a second.
    pub turning: f64,
    pub ended: String,
}

fn px(f: &Frame, x: f64, y: f64) -> Rgb {
    let (x, y) = ((x.max(0.0) as usize).min(f.w - 1), (y.max(0.0) as usize).min(f.h - 1));
    let p = &f.data[(y * f.w + x) * 4..];
    if f.bgra { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] }
}
fn far(a: Rgb, b: Rgb) -> i32 {
    (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).sum()
}

/// The look of a ball: nine soft samples of its inside.
type Look = [[f64; 3]; 9];
fn look(f: &Frame, at: P, d: f64) -> Look {
    let mut out = [[0.0; 3]; 9];
    for (i, o) in out.iter_mut().enumerate() {
        let (cx, cy) = (at.0 + (i % 3) as f64 * 0.24 * d - 0.24 * d, at.1 + (i / 3) as f64 * 0.24 * d - 0.24 * d);
        for (a, b) in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))) {
            let p = px(f, cx + a as f64 * 0.08 * d, cy + b as f64 * 0.08 * d);
            (0..3).for_each(|k| o[k] += p[k] as f64 / 9.0);
        }
    }
    out
}
fn unlike(a: &Look, b: &Look) -> f64 {
    a.iter().zip(b).map(|(p, q)| (0..3).map(|k| (p[k] - q[k]).abs()).sum::<f64>()).sum::<f64>() / 9.0
}

fn middle(of: impl Iterator<Item = f64>) -> f64 {
    let mut v: Vec<f64> = of.collect();
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// How much of the top part of a picture differs: of 14,400 points.
fn moved(a: &Frame, b: &Frame, (x0, x1, y1): (f64, f64, f64)) -> usize {
    (0..120 * 120).filter(|i| { let (x, y) = (x0 + (x1 - x0) * (i % 120) as f64 / 119.0, y1 * (i / 120) as f64 / 119.0); far(px(a, x, y), px(b, x, y)) > 60 }).count()
}

/// Round patches that differ between two pictures: middle and width.
fn discs(a: &Frame, b: &Frame) -> Vec<(P, f64)> {
    let step = (a.w.max(a.h) / 700).max(1);
    let (w, h) = (a.w / step, a.h / step);
    let mut on: Vec<bool> = (0..w * h).map(|i| { let (x, y) = ((i % w * step) as f64, (i / w * step) as f64); far(px(a, x, y), px(b, x, y)) > 60 }).collect();
    let mut out = Vec::new();
    for s in 0..w * h {
        if !on[s] {
            continue;
        }
        on[s] = false;
        let (mut todo, mut n, mut r) = (vec![s], 0usize, [w, h, 0, 0]);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            (n, r) = (n + 1, [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]);
            for (nx, ny) in [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))] {
                if nx < w && ny < h && on[ny * w + nx] {
                    on[ny * w + nx] = false;
                    todo.push(ny * w + nx);
                }
            }
        }
        let (bw, bh) = ((r[2] - r[0] + 1) as f64, (r[3] - r[1] + 1) as f64);
        if bw >= 7.0 && bw < w as f64 / 5.0 && (0.72..1.4).contains(&(bw / bh)) && n as f64 > 0.55 * bw * bh {
            let k = step as f64;
            out.push((((r[0] + r[2] + 1) as f64 / 2.0 * k, (r[1] + r[3] + 1) as f64 / 2.0 * k), (bw + bh) / 2.0 * k));
        }
    }
    out
}

/// The path of the one disc that goes up: its points, and its width.
fn flight(seen: &[Vec<(P, f64)>], size: Option<f64>) -> Option<(Vec<P>, f64)> {
    let mut best: Option<(Vec<P>, f64)> = None;
    for i in 0..seen.len() {
        for (a, d) in &seen[i] {
            if size.is_some_and(|s| (d / s - 1.0).abs() > 0.25) {
                continue;
            }
            let (mut path, mut sizes) = (vec![*a], vec![*d]);
            for next in seen.iter().skip(i + 1).take(60) {
                let l = path[path.len() - 1];
                let on = next.iter().filter(|(p, e)| (e / d - 1.0).abs() < 0.2 && p.1 < l.1 - 0.12 * d && (l.1 - p.1).hypot(l.0 - p.0) < 7.0 * d);
                // Straight on, or mirrored at a wall.
                let on = on.filter(|(p, _)| {
                    let Some(k) = path.len().checked_sub(2).map(|k| path[k]) else { return true };
                    let was = ((l.0 - k.0) / (k.1 - l.1)).atan();
                    let is = ((p.0 - l.0) / (l.1 - p.1)).atan();
                    is.abs() < was.abs() + 0.12
                });
                if let Some((p, e)) = on.min_by(|p, q| (l.1 - p.0.1).hypot(l.0 - p.0.0).total_cmp(&(l.1 - q.0.1).hypot(l.0 - q.0.0))) {
                    path.push(*p);
                    sizes.push(*e);
                }
            }
            let up = |p: &[P]| p[0].1 - p[p.len() - 1].1;
            if path.len() >= 3 && up(&path) > 2.0 * d && best.as_ref().is_none_or(|b| up(&path) > up(&b.0)) {
                sizes.sort_by(f64::total_cmp);
                best = Some((path, sizes[sizes.len() / 2]));
            }
        }
    }
    best
}

/// The angle a path starts with (0 = straight up, right is more), over the
/// points before the first bounce, and one point on it.
fn heading(path: &[P], d: f64) -> (f64, P) {
    let mut n = path.len();
    while n > 2 {
        let (a, b) = (path[0], path[n - 1]);
        let l = (b.0 - a.0).hypot(b.1 - a.1);
        if path[..n].iter().all(|p| ((b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)).abs() / l < 0.12 * d) {
            break;
        }
        n -= 1;
    }
    let (a, b) = (path[0], path[n - 1]);
    ((b.0 - a.0).atan2(a.1 - b.1), a)
}

/// What is known of the board.
#[derive(Clone, Debug, Default)]
struct Board {
    /// How wide a ball is drawn, and how far apart two that touch lie.
    d: f64,
    apart: f64,
    sure: bool,
    /// Walls and ceiling were seen as lines.
    shut: (bool, bool),
    /// Without lines: how far from the middle a ball was seen to turn back.
    bounce: f64,
    from: P,
    /// Where the middle of a ball turns back: left and right; and the top row.
    walls: P,
    top: f64,
    /// A place of a ball that lies.
    rest: P,
    balls: HashMap<Cell, Look>,
}

const ROW: f64 = 0.87;

impl Board {
    fn at(&self, c: Cell) -> P {
        (self.rest.0 + (c.0 as f64 + 0.5 * (c.1.rem_euclid(2)) as f64) * self.apart, self.rest.1 + c.1 as f64 * ROW * self.apart)
    }
    fn cell(&self, p: P) -> Cell {
        let r = ((p.1 - self.rest.1) / (ROW * self.apart)).round() as i32;
        (((p.0 - self.rest.0) / self.apart - 0.5 * r.rem_euclid(2) as f64).round() as i32, r)
    }
    fn beside(c: Cell) -> [Cell; 6] {
        let o = c.1.rem_euclid(2);
        [(c.0 - 1, c.1), (c.0 + 1, c.1), (c.0 - 1 + o, c.1 - 1), (c.0 + o, c.1 - 1), (c.0 - 1 + o, c.1 + 1), (c.0 + o, c.1 + 1)]
    }

    /// The lines that shut the board in: between them the ground goes on.
    fn edges(&mut self, f: &Frame) {
        let (d, (lx, ly)) = (self.d, self.from);
        let n = 40;
        let side = |s: f64| {
            let mut x = lx + s * 1.2 * d;
            while (x - lx).abs() < 14.0 * d && x > 4.0 && x < f.w as f64 - 4.0 {
                let cut = (0..n).filter(|i| { let y = ly - (1.6 + 2.4 * *i as f64 / n as f64) * d; far(px(f, x, y), px(f, x + s * 3.0, y)) > 36 }).count();
                if cut * 10 >= n * 8 {
                    return Some(x + s * 1.5);
                }
                x += s;
            }
            None
        };
        let (l, r) = (side(-1.0), side(1.0));
        self.shut = (l.is_some() || r.is_some(), false);
        // The launcher stands in the middle: one side tells the other.
        let half = match (l, r) {
            (Some(l), Some(r)) => ((lx - l).min(r - lx), (lx - l).min(r - lx)),
            (Some(l), None) => (lx - l, lx - l),
            (None, Some(r)) => (r - lx, r - lx),
            _ if self.bounce > 0.0 => (self.bounce + d / 2.0, self.bounce + d / 2.0),
            _ => (8.0 * d, 8.0 * d),
        };
        self.walls = (lx - half.0 + d / 2.0, lx + half.1 - d / 2.0);
        let mut y = ly - 5.0 * d;
        self.top = d / 2.0;
        while y > 4.0 {
            let cut = (0..60).filter(|i| { let x = self.walls.0 - d * 0.4 + (self.walls.1 - self.walls.0 + 0.8 * d) * *i as f64 / 59.0; far(px(f, x, y), px(f, x, y - 3.0)) > 36 }).count();
            if cut >= 57 {
                self.top = y - 1.5 + d / 2.0;
                self.shut.1 = true;
                break;
            }
            y -= 1.0;
        }
    }

    /// The balls that hang, with the rows as they are now: the board may have
    /// come down by a row, which changes which rows are set in by half a ball.
    fn read(&mut self, f: &Frame, known: &[Look], bare: &[Look]) {
        let mut best: Option<(f64, P, f64)> = None;
        let (was, apart) = (self.rest, self.apart);
        // Balls may be drawn a little smaller than their places are.
        let wide: Vec<f64> = if apart > 0.0 && self.sure { [0.0, -0.004, 0.004].map(|k| apart * (1.0 + k)).to_vec() } else { (0..30).map(|k| self.d * (0.97 + k as f64 * 0.006)).collect() };
        for (half, apart) in [0.0, 0.5].into_iter().flat_map(|h| wide.iter().map(move |w| (h, *w))) {
            for (jx, jy) in [(0.0, 0.0), (0.05, 0.0), (-0.05, 0.0), (0.0, 0.05), (0.0, -0.05)] {
                self.apart = apart;
                self.rest = (was.0 + (half + jx) * apart, was.1 + jy * apart);
                let mut v = -(jx.abs() + jy.abs()) - 0.1 * (half > 0.0) as u8 as f64;
                // Rows begin at the ceiling, and at a wall or half a ball from it.
                let off = |v: f64| (v - v.round()).abs();
                let slack = (apart - self.d) / 2.0;
                if self.shut.1 {
                    v -= 12.0 * (off((self.rest.1 - self.top - slack) / (ROW * apart)) - 0.06).max(0.0);
                }
                if self.shut.0 {
                    v -= 12.0 * (off((self.rest.0 - self.walls.0 - slack) / (0.5 * apart)) - 0.1).max(0.0);
                    v -= 6.0 * (off((self.walls.1 - self.walls.0 + self.d) / (0.5 * apart)) - 0.2).max(0.0);
                }
                for c in self.places() {
                    let l = look(f, self.at(c), self.d);
                    let near = |of: &[Look]| of.iter().map(|k| unlike(k, &l)).fold(f64::MAX, f64::min);
                    let ball = near(known);
                    if ball < 45.0 && ball < near(bare) {
                        // A place a little off fits worse: that counts against it.
                        v += (1.0 - ball / 16.0).max(-1.0);
                    }
                }
                if best.as_ref().is_none_or(|b| v > b.0 + 1e-9) {
                    best = Some((v, self.rest, apart));
                }
            }
        }
        if let Some((v, rest, apart)) = best {
            (self.rest, self.apart, self.sure) = (rest, apart, self.sure || v > 6.0);
        }
        // The ground goes on from place to place, also where its shade changes;
        // what is neither ground nor a known ball is a ball of a new colour.
        let mut left: HashMap<Cell, Look> = self.places().into_iter().map(|c| (c, look(f, self.at(c), self.d))).collect();
        let near = |of: &[Look], l: &Look| of.iter().map(|k| unlike(k, l)).fold(f64::MAX, f64::min);
        self.balls = left.iter().filter(|(_, l)| near(known, l) < 45.0f64.min(near(bare, l))).map(|(c, l)| (*c, *l)).collect();
        left.retain(|c, _| !self.balls.contains_key(c));
        let mut empty: Vec<(Cell, Look)> = left.iter().filter(|(_, l)| near(bare, l) < 24.0).map(|(c, l)| (*c, *l)).collect();
        let mut i = 0;
        while i < empty.len() {
            let (c, own) = empty[i];
            left.remove(&c);
            for n in Self::beside(c) {
                if left.get(&n).is_some_and(|l| unlike(l, &own) < 24.0)
                    && let Some(l) = left.remove(&n)
                {
                    empty.push((n, l));
                }
            }
            i += 1;
        }
        self.balls.extend(left);
        // No ceiling to be seen: the highest ball hangs from it.
        if !self.shut.1
            && let Some(y) = self.balls.keys().map(|c| self.at(*c).1).min_by(f64::total_cmp)
        {
            self.top = y;
        }
    }

    /// All places between the walls, from the top row to above the launcher.
    fn places(&self) -> Vec<Cell> {
        let a = self.apart;
        (-24..24).flat_map(|r| (-20..=20).map(move |c| (c, r))).filter(|c| {
            let p = self.at(*c);
            p.1 > self.top - 0.3 * a && p.1 < self.from.1 - 1.7 * a && p.0 > self.walls.0 - 0.3 * a && p.0 < self.walls.1 + 0.3 * a
        }).collect()
    }

    /// Where a shot comes to rest.
    fn shot(&self, angle: f64) -> Option<Cell> {
        let (mut x, mut y, mut vx, vy) = (self.from.0, self.from.1, angle.sin(), -angle.cos());
        let s = self.apart / 10.0;
        for _ in 0..2000 {
            (x, y) = (x + vx * s, y + vy * s);
            if x < self.walls.0 {
                (x, vx) = (2.0 * self.walls.0 - x, -vx);
            }
            if x > self.walls.1 {
                (x, vx) = (2.0 * self.walls.1 - x, -vx);
            }
            let touch = self.balls.keys().any(|c| { let p = self.at(*c); (p.0 - x).hypot(p.1 - y) < 0.86 * self.apart });
            if touch || y <= self.top {
                let here = self.cell((x, y));
                return Board::beside(here).into_iter().chain([here]).filter(|c| { let p = self.at(*c); !self.balls.contains_key(c) && p.0 > self.walls.0 - 0.3 * self.apart && p.0 < self.walls.1 + 0.3 * self.apart }).min_by(|a, b| { let g = |c: &Cell| { let p = self.at(*c); (p.0 - x).hypot(p.1 - y) }; g(a).total_cmp(&g(b)) });
            }
        }
        None
    }

    /// How good a ball of this look is there.
    fn worth(&self, c: Cell, now: &Look) -> f64 {
        let same = |a: &Cell| self.balls.get(a).is_some_and(|l| unlike(l, now) < 45.0);
        let (mut group, mut i) = (vec![c], 0);
        while i < group.len() {
            for n in Board::beside(group[i]) {
                if same(&n) && !group.contains(&n) {
                    group.push(n);
                }
            }
            i += 1;
        }
        let low = (self.at(c).1 - self.top) / self.apart;
        if group.len() < 3 {
            let others = Board::beside(c).iter().filter(|n| self.balls.contains_key(n) && !same(n)).count() as f64;
            return group.len() as f64 * 1.5 - 0.35 * others - 0.25 * low;
        }
        let left: HashSet<Cell> = self.balls.keys().filter(|b| !group.contains(b)).copied().collect();
        let mut held: Vec<Cell> = left.iter().filter(|b| self.at(**b).1 < self.top + 0.5 * self.apart).copied().collect();
        let mut i = 0;
        while i < held.len() {
            for n in Board::beside(held[i]) {
                if left.contains(&n) && !held.contains(&n) {
                    held.push(n);
                }
            }
            i += 1;
        }
        10.0 + 2.0 * (group.len() + left.len() - held.len()) as f64
    }

    /// The best angle; near ones count too, as none is hit exactly.
    fn best(&self, now: &Look) -> f64 {
        let v: Vec<f64> = (-75..=75).map(|a| self.shot((a as f64).to_radians()).map_or(-9.0, |c| self.worth(c, now))).collect();
        let at = |i: i32| v[i.clamp(0, 150) as usize];
        (0..=150).map(|i| (0.4 * at(i) + 0.2 * (at(i - 1) + at(i + 1)) + 0.1 * (at(i - 2) + at(i + 2)) - 0.004 * (i - 75).abs() as f64, i)).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |b| ((b.1 - 75) as f64).to_radians())
    }
}

/// Whether balls of one size and several colours hang in rows that lie half a
/// ball apart, with one more by itself under them.
pub(crate) fn hangs(f: &Frame) -> bool {
    let step = (f.w.max(f.h) / 900).max(1);
    let (w, h) = (f.w / step, f.h / step);
    let at = |i: usize| px(f, (i % w * step) as f64, (i / w * step) as f64);
    // From dot to dot, for balls are shaded.
    let mut free = vec![true; w * h];
    let mut round: Vec<(P, f64, Rgb)> = Vec::new();
    for s in 0..w * h {
        if !free[s] {
            continue;
        }
        free[s] = false;
        let (c, mut todo, mut n, mut r) = (at(s), vec![s], 0usize, [w, h, 0, 0]);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            (n, r) = (n + 1, [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]);
            for (nx, ny) in [(x + 1, y), (x.wrapping_sub(1), y), (x, y + 1), (x, y.wrapping_sub(1))] {
                if nx < w && ny < h && free[ny * w + nx] && far(at(ny * w + nx), at(i)) <= 40 {
                    free[ny * w + nx] = false;
                    todo.push(ny * w + nx);
                }
            }
        }
        let (bw, bh) = ((r[2] - r[0] + 1) as f64, (r[3] - r[1] + 1) as f64);
        if bw >= 9.0 && bw < w as f64 / 6.0 && (0.86..1.17).contains(&(bw / bh)) && (0.6..0.88).contains(&(n as f64 / bw / bh)) {
            round.push((((r[0] + r[2]) as f64 / 2.0, (r[1] + r[3]) as f64 / 2.0), (bw + bh) / 2.0, c));
        }
    }
    let Some(d) = round.iter().map(|b| b.1).max_by_key(|d| round.iter().filter(|b| (b.1 / d - 1.0).abs() < 0.12).count()) else { return false };
    round.retain(|b| (b.1 / d - 1.0).abs() < 0.12);
    // A neighbour in the next row: half a ball aside, and less than a ball down.
    let nests = |a: P, b: P| ((a.0 - b.0).abs() / d - 0.53).abs() < 0.1 && ((b.1 - a.1) / d - 0.92).abs() < 0.12;
    let up: Vec<_> = round.iter().filter(|a| round.iter().any(|b| nests(a.0, b.0) || nests(b.0, a.0))).collect();
    let low = up.iter().map(|b| b.0.1).fold(0.0, f64::max);
    up.len() >= 3 && up.iter().any(|b| far(b.2, up[0].2) > 90) && round.iter().any(|b| b.0.1 > low + 1.5 * d)
}

pub fn run(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool) -> Result<Stats> {
    let start = host.now();
    let mut s = Stats::default();
    if let Some(k) = &cfg.start_key {
        host.tap(k)?;
    }
    let mut b = Board::default();
    let (mut angle, mut speed) = (0.0f64, 0.0f64);
    // Lines of the shots so far, to find where they start.
    let mut lines: Vec<(f64, P)> = Vec::new();
    // One that is seen wrong must not move what the others say.
    let (mut starts, mut speeds): (Vec<P>, Vec<f64>) = (Vec::new(), Vec::new());
    let (mut known, mut bare): (Vec<Look>, Vec<Look>) = (Vec::new(), Vec::new());
    let (mut dull, mut before) = (0, usize::MAX);
    let first = host.grab(area)?;
    if first.w < 80 || first.h < 80 {
        bail!("the game's picture is too small");
    }
    let size = (first.w, first.h);
    loop {
        // Wait until all balls lie still.
        let t = host.now();
        let mut f = host.grab(area)?;
        loop {
            host.sleep(0.04);
            let g = host.grab(area)?;
            if (g.w, g.h) != size {
                bail!("the game's window changed its size");
            }
            let (x0, x1, y1) = if b.d > 0.0 { (b.walls.0, b.walls.1, b.from.1) } else { (0.0, g.w as f64, g.h as f64) };
            let n = moved(&f, &g, (x0, x1, y1));
            f = g;
            if n < 12 || host.now() - t > 1.2 {
                break;
            }
        }
        // Read the board, and turn.
        let ready = b.d > 0.0 && speed > 0.0;
        if ready {
            b.edges(&f);
            b.read(&f, &known, &bare);
            s.left = b.balls.len();
            s.hits += (s.left < before) as usize;
            before = s.left;
        }
        s.secs = host.now() - start;
        s.ended = if cancel() {
            "stopped"
        } else if ready && b.balls.is_empty() && dull > 0 {
            "the board is empty"
        } else if dull > 1 {
            "no shot leaves the launcher any more: the game is over, won or waiting"
        } else if s.secs > cfg.max_secs {
            "time is up"
        } else {
            ""
        }
        .into();
        if !s.ended.is_empty() {
            return Ok(s);
        }
        let turn = if ready {
            let now = look(&f, b.from, b.d);
            b.best(&now) - angle
        } else if s.shots == 0 {
            0.0
        } else {
            // The second shot goes elsewhere: that shows the speed.
            f64::NAN
        };
        let (key, secs) = if turn.is_nan() { (&cfg.keys[1], 0.22) } else { (&cfg.keys[(turn > 0.0) as usize], if speed > 0.0 { turn.abs() / speed } else { 0.0 }) };
        let held = if secs > 0.008 {
            let t = host.now();
            host.key_down(key)?;
            host.sleep(secs);
            host.key_up(key)?;
            let was = host.now() - t;
            if key == &cfg.keys[1] { was } else { -was }
        } else {
            0.0
        };
        host.sleep(0.05);
        // Shoot, and watch.
        let pre = host.grab(area)?;
        host.tap(&cfg.keys[2])?;
        s.shots += 1;
        let (t, mut seen, mut looks, mut last, mut still) = (host.now(), Vec::new(), Vec::new(), pre.clone(), 0);
        while host.now() - t < 3.0 && still < 3 && !cancel() {
            let g = host.grab(area)?;
            if (g.w, g.h) != size {
                bail!("the game's window changed its size");
            }
            let there = discs(&pre, &g);
            looks.extend(there.iter().map(|(p, d)| (*p, look(&g, *p, *d))));
            seen.push(there);
            still = if moved(&last, &g, (0.0, g.w as f64, g.h as f64)) < 12 && host.now() - t > 0.3 { still + 1 } else { 0 };
            last = g;
            host.sleep(0.005);
        }
        let Some((path, d)) = flight(&seen, (b.d > 0.0).then_some(b.d)) else {
            dull += 1;
            continue;
        };
        dull = 0;
        // Nothing hangs there, it seemed, and yet the game goes on: some balls
        // were taken for ground.
        if ready && b.balls.is_empty() {
            bare.clear();
        }
        let (is, on) = heading(&path, d);
        if b.d == 0.0 {
            b.d = d;
        }
        // A line that does not begin at the launcher is something else, such as
        // balls that fall: the angle is then what the key should have made it.
        let begins = starts.len() < 3 || { let (u, v) = (b.from.0 - on.0, b.from.1 - on.1); (u * is.cos() + v * is.sin()).abs() < 0.5 * d };
        if begins {
            lines.push((is, on));
            if held.abs() > 0.08 && is.abs() < 1.25 {
                let v = (is - angle) / held;
                // The launcher may stand at its last angle: then it tells nothing.
                if v > 0.1 {
                    speeds.push(v);
                    speed = middle(speeds.iter().rev().take(9).copied());
                }
            }
            angle = is;
        } else {
            angle += held * speed;
        }
        s.turning = speed.to_degrees();
        // Where two shots cross, they start.
        if let Some((a, p)) = lines.iter().rev().skip(1).find(|l| begins && (l.0 - is).abs() > 0.15) {
            let (u, v) = ((a.sin(), -a.cos()), (is.sin(), -is.cos()));
            let k = ((on.0 - p.0) * v.1 - (on.1 - p.1) * v.0) / (u.0 * v.1 - u.1 * v.0);
            let at = (p.0 + k * u.0, p.1 + k * u.1);
            if at.1 > on.1 - d && at.1 < size.1 as f64 {
                starts.push(at);
                b.from = (middle(starts.iter().map(|p| p.0)), middle(starts.iter().map(|p| p.1)));
            }
        }
        for w in path.windows(3).filter(|w| (w[1].0 - w[0].0) * (w[2].0 - w[1].0) < 0.0 && b.from.1 > 0.0) {
            b.bounce = b.bounce.max((w[1].0 - b.from.0).abs());
        }
        // The ball that came to rest, its look, and the ground it flew over.
        let end = path[path.len() - 1];
        for p in path.iter().filter(|p| (p.1 - end.1).abs() > 2.0 * d && p.1 < path[0].1 - 2.0 * d && b.balls.keys().all(|c| { let q = b.at(*c); (q.0 - p.0).hypot(q.1 - p.1) > 1.05 * d })) {
            let l = look(&pre, *p, b.d);
            if bare.len() < 60 && bare.iter().all(|k| unlike(k, &l) > 12.0) {
                bare.push(l);
            }
        }
        let flying = looks.iter().find(|l| l.0 == path[path.len() / 2]).map(|l| l.1);
        if let Some(l) = flying.filter(|l| known.iter().all(|k| unlike(k, l) > 25.0)) {
            known.push(l);
        }
        if let Some((p, _)) = seen.last().and_then(|l| l.iter().find(|(p, e)| (p.0 - end.0).hypot(p.1 - end.1) < 0.7 * d && (e / d - 1.0).abs() < 0.12)) {
            // Not where it took others away with it: there is ground now.
            if flying.is_some_and(|l| unlike(&l, &look(&last, *p, b.d)) < 30.0) {
                b.rest = *p;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Style {
        d: f64,
        wide: i32,
        ground: fn(usize, usize) -> Rgb,
        line: Option<Rgb>,
        turn: f64,
        fly: f64,
        rows: i32,
        colours: usize,
        /// Shots until the ceiling comes down.
        press: usize,
        look: f64,
    }

    struct Game {
        s: Style,
        t: f64,
        angle: f64,
        hold: f64,
        b: HashMap<Cell, usize>,
        down: i32,
        now: usize,
        next: usize,
        ball: Option<(f64, f64, f64, f64, usize)>,
        shots: usize,
        seed: u64,
        over: bool,
    }

    const COLOURS: [Rgb; 6] = [[210, 50, 50], [60, 90, 220], [60, 180, 70], [235, 200, 50], [170, 70, 200], [230, 230, 235]];
    const X: f64 = 90.0;
    const Y: f64 = 20.0;

    impl Game {
        fn new(s: Style, seed: u64) -> Self {
            let mut g = Self { t: 0.0, angle: 0.0, hold: 0.0, b: HashMap::new(), down: 0, now: 0, next: 0, ball: None, shots: 0, seed, over: false, s };
            for r in 0..g.s.rows {
                for c in r / 2..g.s.wide - (r + 1) / 2 {
                    let k = if c % 2 == 1 && r % 2 == 0 { g.b.get(&(c - 1, r)).copied().unwrap_or(0) } else { g.random(g.s.colours) };
                    g.b.insert((c, r), k);
                }
            }
            (g.now, g.next) = (g.pick(), g.pick());
            g
        }
        fn random(&mut self, n: usize) -> usize {
            self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.seed >> 33) as usize % n
        }
        fn pick(&mut self) -> usize {
            let mut there: Vec<usize> = self.b.values().copied().collect();
            there.sort_unstable();
            if there.is_empty() { 0 } else { there[self.random(there.len())] }
        }
        fn at(&self, c: Cell) -> P {
            (X + (c.0 as f64 + 0.5 + 0.5 * (c.1 % 2) as f64) * self.s.d, Y + (0.5 + (c.1 + self.down) as f64 * ROW) * self.s.d)
        }
        fn gun(&self) -> P {
            (X + self.s.wide as f64 * self.s.d / 2.0, Y + 12.5 * self.s.d)
        }
        fn step(&mut self, dt: f64) {
            self.t += dt;
            self.angle = (self.angle + self.hold * self.s.turn * dt).clamp(-1.4, 1.4);
            let Some((mut x, mut y, vx, vy, k)) = self.ball.take() else { return };
            let d = self.s.d;
            (x, y) = (x + vx * dt, y + vy * dt);
            let (l, r) = (X + d / 2.0, X + (self.s.wide as f64 - 0.5) * d);
            let vx = if x < l || x > r { -vx } else { vx };
            x = x.clamp(l, r);
            if y > Y + (0.5 + self.down as f64 * ROW) * d && !self.b.keys().any(|c| { let p = self.at(*c); (p.0 - x).hypot(p.1 - y) < 0.84 * d }) {
                self.ball = Some((x, y, vx, vy, k));
                return;
            }
            let c = (0..14).flat_map(|r| (0..self.s.wide - r % 2).map(move |c| (c, r))).filter(|c| !self.b.contains_key(c)).min_by(|a, b| { let g = |c: &Cell| { let p = self.at(*c); (p.0 - x).hypot(p.1 - y) }; g(a).total_cmp(&g(b)) }).unwrap();
            self.b.insert(c, k);
            let mut group = vec![c];
            let mut i = 0;
            while i < group.len() {
                for n in Board::beside(group[i]) {
                    if self.b.get(&n) == Some(&k) && !group.contains(&n) {
                        group.push(n);
                    }
                }
                i += 1;
            }
            if group.len() > 2 {
                self.b.retain(|c, _| !group.contains(c));
                let mut held: Vec<Cell> = self.b.keys().filter(|c| c.1 == 0).copied().collect();
                let mut i = 0;
                while i < held.len() {
                    for n in Board::beside(held[i]) {
                        if self.b.contains_key(&n) && !held.contains(&n) {
                            held.push(n);
                        }
                    }
                    i += 1;
                }
                self.b.retain(|c, _| held.contains(c));
            }
            if self.shots % self.s.press == 0 {
                self.down += 1;
            }
            self.over = self.b.keys().any(|c| self.at(*c).1 > self.gun().1 - 1.4 * d);
        }
        fn pass(&mut self, secs: f64) {
            for _ in 0..(secs / 0.002).round() as usize {
                self.step(0.002);
            }
        }
    }

    impl Host for Game {
        fn grab(&mut self, r: Rect) -> Result<Frame> {
            let (w, h, d) = (r.2 as usize, r.3 as usize, self.s.d);
            let mut f = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
            let (x1, y1, top) = (X + self.s.wide as f64 * d, Y + 13.2 * d, Y + self.down as f64 * ROW * d);
            for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))) {
                let (a, b) = (x as f64, y as f64);
                let inside = a >= X && a < x1 && b >= top && b < y1;
                let p = if inside { (self.s.ground)(x, y) } else if let Some(l) = self.s.line.filter(|_| a >= X - 3.0 && a < x1 + 3.0 && b >= Y - 3.0 && b < y1 + 3.0) { l } else { [90, 110, 120] };
                f.data[(y * w + x) * 4..][..3].copy_from_slice(&p);
            }
            let mut disc = |c: P, k: usize, d: f64| {
                let r = d / 2.0 - 0.5;
                for (y, x) in ((c.1 - r) as usize..=(c.1 + r) as usize).flat_map(|y| ((c.0 - r) as usize..=(c.0 + r) as usize).map(move |x| (y, x))) {
                    let (a, b) = ((x as f64 + 0.5 - c.0) / r, (y as f64 + 0.5 - c.1) / r);
                    if a * a + b * b < 1.0 && x < w && y < h {
                        let shine = 1.15 - 0.35 * ((a + 0.35).powi(2) + (b + 0.35).powi(2)).min(1.6);
                        let p = [0, 1, 2].map(|i| (COLOURS[k][i] as f64 * shine).min(255.0) as u8);
                        f.data[(y * w + x) * 4..][..3].copy_from_slice(&p);
                    }
                }
            };
            for (c, k) in &self.b {
                disc(self.at(*c), *k, d);
            }
            let g = self.gun();
            if self.ball.is_none() {
                disc(g, self.now, d);
            }
            disc((X - 40.0, g.1), self.next, d * 0.7);
            if let Some((x, y, _, _, k)) = self.ball {
                disc((x, y), k, d);
            }
            // The arrow.
            for i in 0..60 {
                let k = d * (0.55 + 0.6 * i as f64 / 60.0);
                let (x, y) = (g.0 + k * self.angle.sin(), g.1 - k * self.angle.cos());
                f.data[(y as usize * w + x as usize) * 4..][..3].copy_from_slice(&[250, 250, 250]);
            }
            self.pass(self.s.look);
            Ok(f)
        }
        fn tap(&mut self, key: &str) -> Result<()> {
            if key == "up" && self.ball.is_none() && !self.over && !self.b.is_empty() {
                let g = self.gun();
                self.ball = Some((g.0, g.1, self.s.fly * self.angle.sin(), -self.s.fly * self.angle.cos(), self.now));
                self.shots += 1;
                self.now = self.next;
                self.next = self.pick();
            }
            self.pass(0.01);
            Ok(())
        }
        fn key_down(&mut self, key: &str) -> Result<()> {
            self.hold = if key == "left" { -1.0 } else { 1.0 };
            Ok(())
        }
        fn key_up(&mut self, _: &str) -> Result<()> {
            self.hold = 0.0;
            Ok(())
        }
        fn now(&mut self) -> f64 {
            self.t
        }
        fn sleep(&mut self, secs: f64) {
            self.pass(secs);
        }
    }

    fn looks() -> [(&'static str, Style); 5] {
        let one = Style { d: 26.0, wide: 8, ground: |_, _| [20, 24, 40], line: None, turn: 1.6, fly: 420.0, rows: 4, colours: 4, press: 9, look: 0.05 };
        [
            ("dark", one.clone()),
            ("light, with a line", Style { ground: |_, _| [246, 243, 236], line: Some([80, 70, 60]), d: 32.0, turn: 0.9, colours: 5, ..one.clone() }),
            ("a shaded ground", Style { ground: |x, y| [(30 + y / 8) as u8, (50 + (x + y) / 9 % 30) as u8, (70 + x / 10) as u8], d: 22.0, wide: 10, turn: 2.2, fly: 520.0, rows: 5, ..one.clone() }),
            ("many colours, a stiff launcher", Style { ground: |_, y| [225, (200 + y / 16 % 20) as u8, 170], line: Some([255, 255, 255]), d: 38.0, turn: 2.6, fly: 700.0, colours: 6, press: 9, rows: 5, look: 0.07, ..one.clone() }),
            ("no walls to be seen", Style { ground: |_, _| [90, 110, 120], d: 30.0, colours: 5, ..one }),
        ]
    }

    #[test]
    fn is_known_by_what_is_seen_alone() {
        for (name, s) in looks() {
            for seed in [2, 7, 11, 19, 23, 31] {
                let area = (0.0, 0.0, s.wide as f64 * s.d + 180.0, 13.5 * s.d + 40.0);
                let mut g = Game::new(s.clone(), seed);
                assert_eq!(crate::boards::recognise(&mut g, area, &|| false), Some(crate::boards::Board::Bubbles), "{name} {seed}");
            }
        }
    }

    #[test]
    fn clears_boards_of_many_looks() {
        let mut lost = vec![];
        for (name, s) in looks() {
            for seed in [2, 7, 11, 19, 23, 31, 47, 58, 3, 5] {
                let area = (0.0, 0.0, s.wide as f64 * s.d + 180.0, 13.5 * s.d + 40.0);
                let mut g = Game::new(s.clone(), seed);
                let r = run(&mut g, &Config { max_secs: 170.0, ..Default::default() }, area, &|| false);
                eprintln!("{name} {seed}: {} left, turns {:.0} {r:?}", g.b.len(), s.turn.to_degrees());
                if !g.b.is_empty() {
                    lost.push((name, seed));
                }
            }
        }
        // What comes next is chance: a board may still be lost.
        assert!(lost.len() <= 3, "{lost:?}");
    }
}
