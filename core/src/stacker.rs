//! A local player for games where pieces of four squares fall into a well and
//! full rows go away. A planner's answer takes as long as a piece falls, so its
//! keys meet the next one; here the Mac reads the well, picks the place and
//! brings each piece there. Nothing about the game is assumed:
//!   1. The first piece that falls a row shows the size of a square and the
//!      ground; from there the well is as wide and deep as the ground goes.
//!   2. A piece is the four squares that are not lying there yet. Its shadow
//!      on the ground, where a game shows one, is told apart from it.
//!   3. Which way a turn goes and where it leaves the piece is seen after each
//!      key, not taken for granted.
use anyhow::{Result, bail};
use std::collections::{HashMap, HashSet};

use crate::runner::{Host, Rect};
use crate::vision::Frame;

type Rgb = [u8; 3];
type Cell = (i32, i32);

#[derive(Clone, Debug)]
pub struct Config {
    /// Left, right, turn, drop.
    pub keys: [String; 4],
    pub start_key: Option<String>,
    /// Stop after this many rows. 0 = play until the game is over.
    pub rows: usize,
    pub max_secs: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { keys: ["left", "right", "up", "space"].map(String::from), start_key: None, rows: 0, max_secs: 300.0 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub secs: f64,
    pub rows: usize,
    pub pieces: usize,
    pub tick_ms: f64,
    /// Columns and rows of the well.
    pub well: Cell,
    pub ended: String,
}

fn px(f: &Frame, x: usize, y: usize) -> Rgb {
    let p = &f.data[(y * f.w + x) * 4..];
    if f.bgra { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] }
}
fn far(a: Rgb, b: Rgb) -> i32 {
    (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).sum()
}

/// The commonest colour, near ones taken together, and its share.
fn common(colours: impl Iterator<Item = Rgb>) -> Option<(Rgb, f64)> {
    let (mut g, mut n): (Vec<(Rgb, usize)>, usize) = (Vec::new(), 0);
    for p in colours {
        n += 1;
        match g.iter().position(|g| far(g.0, p) <= 30) {
            Some(i) => g[i].1 += 1,
            None if g.len() < 64 => g.push((p, 1)),
            None => {}
        }
    }
    g.into_iter().max_by_key(|g| g.1).map(|g| (g.0, g.1 as f64 / n as f64))
}

/// The well: where its squares lie in the picture.
#[derive(Clone, Debug)]
struct Well {
    x: f64,
    y: f64,
    size: f64,
    w: i32,
    h: i32,
    ground: Rgb,
}

impl Well {
    /// From a piece that fell by one row between two pictures.
    fn find(a: &Frame, b: &Frame) -> Option<Self> {
        let (w, h) = (b.w, b.h);
        // The widest patch that changed: a clock or a score beside it is small.
        let mut on: Vec<bool> = (0..w * h).map(|i| far(px(a, i % w, i / w), px(b, i % w, i / w)) > 45).collect();
        let mut boxes: Vec<(usize, [usize; 4])> = Vec::new();
        for s in 0..w * h {
            if !on[s] {
                continue;
            }
            on[s] = false;
            let (mut todo, mut n, mut r) = (vec![s], 0, [w, h, 0, 0]);
            while let Some(i) = todo.pop() {
                let (x, y) = (i % w, i / w);
                (n, r) = (n + 1, [r[0].min(x), r[1].min(y), r[2].max(x), r[3].max(y)]);
                // Thin gaps between the squares are bridged, also at a corner.
                for (nx, ny) in (-3i32..=3).flat_map(|d| (-3i32..=3).map(move |e| (x as i32 + d, y as i32 + e))) {
                    if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h && on[ny as usize * w + nx as usize] {
                        on[ny as usize * w + nx as usize] = false;
                        todo.push(ny as usize * w + nx as usize);
                    }
                }
            }
            boxes.push((n, r));
        }
        boxes.sort_by_key(|b| std::cmp::Reverse(b.0));
        boxes.truncate(6);
        // A piece of one colour changes only at its top and its foot: two
        // patches, one above the other, are one piece.
        for (i, j) in (0..boxes.len()).flat_map(|i| (0..i).map(move |j| (i, j))).collect::<Vec<_>>() {
            let ((n, a), (m, b)) = (boxes[i], boxes[j]);
            if a[0] <= b[2] && b[0] <= a[2] {
                boxes.push((n + m, [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]));
            }
        }
        boxes.sort_by_key(|b| std::cmp::Reverse(b.0));
        // Where a piece fell a row, the new picture is the old one moved down.
        for (n, r) in boxes.into_iter().filter(|b| b.0 >= 40) {
            let (bw, bh) = (r[2] - r[0] + 1, r[3] - r[1] + 1);
            if !(6..=w / 2).contains(&bw) || bh < 10 {
                continue;
            }
            // Its top row is empty now: a band of it, as one line may be drawn.
            let Some((ground, _)) = common((r[1]..=r[1] + bh / 5).flat_map(|y| (r[0]..=r[2]).map(move |x| px(b, x, y)))).filter(|g| g.1 > 0.2) else { continue };
            let miss = |s: usize, slack: bool| {
                let (mut bad, mut all) = (0usize, 0usize);
                for y in r[1] + s..=r[3] {
                    for x in r[0]..=r[2] {
                        let (is, was) = (px(b, x, y), px(a, x, y - s));
                        if far(is, ground) > 45 || far(was, ground) > 45 {
                            all += 1;
                            // A square may be so many points and a half high.
                            let near = |d: usize| (slack || d == 1) && y - s + d >= 1 && y - s + d <= r[3] && far(is, px(a, x, y - s + d - 1)) <= 45;
                            bad += !(near(0) || near(1) || near(2)) as usize;
                        }
                    }
                }
                if all < n / 4 { 1.0 } else { bad as f64 / all as f64 }
            };
            // The patch is one to four squares wide, and a row higher than the piece.
            let least = |slack: bool| (6..=bh / 2 + 1).map(|s| (miss(s, slack), s)).min_by(|p, q| p.0.total_cmp(&q.0));
            let best = least(false).filter(|b| b.0 <= 0.08).or_else(|| least(true))?;
            let across = (bw as f64 / best.1 as f64).round();
            if best.0 > 0.08 || !(1.0..=4.0).contains(&across) {
                continue;
            }
            // Squares may be drawn with a gap: the patch is short of that.
            let size = best.1 as f64;
            let slack = (across * size - bw as f64) / 2.0;
            if slack.abs() > 0.2 * size {
                continue;
            }
            let rows = (bh as f64 / size).round();
            let (x, y) = (r[0] as f64 - slack, r[1] as f64 - (rows * size - bh as f64) / 2.0);
            if let Some(well) = Self::reach(b, x, y, size, across as i32, ground, false) {
                return Some(well);
            }
        }
        None
    }

    /// How far the well goes, from a square's corner at the piece's height.
    fn reach(f: &Frame, x: f64, y: f64, size: f64, across: i32, ground: Rgb, fine: bool) -> Option<Self> {
        let at = |cx: f64, cy: f64| (cx >= 0.0 && cy >= 0.0 && cx < f.w as f64 && cy < f.h as f64).then(|| px(f, cx as usize, cy as usize));
        let bare = |i: i32, j: i32| (1..6).flat_map(|a| (1..6).map(move |b| (a, b))).filter(|(a, b)| at(x + (i as f64 + *a as f64 / 6.0) * size, y + (j as f64 + *b as f64 / 6.0) * size).is_some_and(|p| far(p, ground) <= 45)).count() >= 23;
        // A frame: a line of one colour all the way between two squares.
        let line = |i: i32, j: i32, side: bool| {
            (-20..=20).any(|k| {
                let o = k as f64 * size / 100.0;
                (1..8).all(|t| {
                    let t = t as f64 / 8.0 * size;
                    let (cx, cy) = if side { (x + i as f64 * size + o, y + j as f64 * size + t) } else { (x + i as f64 * size + t, y + j as f64 * size + o) };
                    at(cx, cy).is_none_or(|p| far(p, ground) > 45)
                })
            })
        };
        // Lines that are between any two squares are the board's own grid.
        let grid = |side: bool| (0..3).filter(|k| line(across + 1 + k, 1, side) || line(-1 - k, 1, side)).count() >= 3;
        let (sides, floors) = (!grid(true), !grid(false));
        // The row above the piece is empty; so is the row it left.
        let open = |i: i32| bare(i, 0) || bare(i, 1);
        let (mut lo, mut hi) = (0, across - 1);
        while lo > -24 && !(sides && line(lo, 0, true)) && open(lo - 1) {
            lo -= 1;
        }
        while hi < 24 && !(sides && line(hi + 1, 0, true)) && open(hi + 1) {
            hi += 1;
        }
        let wide = hi - lo + 1;
        // Its whole width tells the size of a square better than one piece does.
        if !fine {
            let edge = |i: i32, s: f64| {
                let from = x + (i as f64 + 0.5) * size;
                let row = if bare(i, 0) { 0.5 } else { 1.5 };
                (0..(1.7 * size) as i32).map(|k| from + s * k as f64).find(|cx| [-0.2, 0.0, 0.2].iter().all(|o| at(*cx, y + (row + o) * size).is_none_or(|p| far(p, ground) > 24)))
            };
            if let (Some(l), Some(r)) = (edge(lo, -1.0), edge(hi, 1.0)) {
                // So many squares fit, and the piece must stand where one does.
                let exact = (r - l - 1.0) / ((r - l - 1.0) / size).round();
                let at = (x - l - 1.0) / exact;
                if (exact - size).abs() < (0.08 * size).max(1.6) {
                    if (at - at.round()).abs() > 0.25 {
                        return None;
                    }
                    return Self::reach(f, l + 1.0 + at.round() * exact, y, exact, across, ground, true);
                }
            }
        }
        let mut top = 0;
        while top > -24 && !(floors && line(lo, top, false) && line(hi, top, false)) && (lo..=hi).all(|i| bare(i, top - 1)) {
            top -= 1;
        }
        let colour = |i: i32, j: i32| at(x + (i as f64 + 0.5) * size, y + (j as f64 + 0.5) * size);
        let mut bottom = 1;
        while bottom < 48 {
            let row: Vec<Option<Rgb>> = (lo..=hi).map(|i| colour(i, bottom + 1)).collect();
            let framed = floors && (lo..=hi).all(|i| line(i, bottom + 1, false)) && {
                // The same colour under every column, or the end of the picture.
                let under: Vec<Rgb> = (lo..=hi).filter_map(|i| (-20..=20).filter_map(|k| at(x + (i as f64 + 0.5) * size, y + (bottom + 1) as f64 * size + k as f64 * size / 100.0)).max_by_key(|p| far(*p, ground))).collect();
                under.windows(2).all(|p| far(p[0], p[1]) <= 45)
            };
            let below = row.iter().all(|p| p.is_none_or(|p| far(p, ground) > 24 && row[0].is_none_or(|q| far(p, q) <= 24)));
            if framed || below {
                break;
            }
            bottom += 1;
        }
        let high = bottom - top + 1;
        ((5..=16).contains(&wide) && (8..=40).contains(&high)).then_some(Self { x: x + lo as f64 * size, y: y + top as f64 * size, size, w: wide, h: high, ground })
    }

    fn read(&self, f: &Frame) -> HashMap<Cell, Rgb> {
        let mut out = HashMap::new();
        for (i, j) in (0..self.h).flat_map(|j| (0..self.w).map(move |i| (i, j))) {
            let mut own = Vec::new();
            for (a, b) in (-2..=2).flat_map(|a| (-2..=2).map(move |b| (a, b))) {
                let (x, y) = (self.x + (i as f64 + 0.5 + a as f64 * 0.14) * self.size, self.y + (j as f64 + 0.5 + b as f64 * 0.14) * self.size);
                let p = px(f, (x.max(0.0) as usize).min(f.w - 1), (y.max(0.0) as usize).min(f.h - 1));
                if far(p, self.ground) > 45 {
                    own.push(p);
                }
            }
            if own.len() >= 15 {
                out.insert((i, j), [0, 1, 2].map(|k| (own.iter().map(|p| p[k] as usize).sum::<usize>() / own.len()) as u8));
            }
        }
        out
    }
}

/// A shape with its corner at (0, 0), sorted.
fn shape(cells: &[Cell]) -> Vec<Cell> {
    let (x, y) = (cells.iter().map(|c| c.0).min().unwrap_or(0), cells.iter().map(|c| c.1).min().unwrap_or(0));
    let mut s: Vec<Cell> = cells.iter().map(|c| (c.0 - x, c.1 - y)).collect();
    s.sort_unstable();
    s
}
fn corner(cells: &[Cell]) -> Cell {
    (cells.iter().map(|c| c.0).min().unwrap_or(0), cells.iter().map(|c| c.1).min().unwrap_or(0))
}
fn turned(s: &[Cell], right: bool) -> Vec<Cell> {
    shape(&s.iter().map(|c| if right { (-c.1, c.0) } else { (c.1, -c.0) }).collect::<Vec<_>>())
}

struct Pile {
    w: i32,
    h: i32,
    lies: HashSet<Cell>,
}

impl Pile {
    fn free(&self, s: &[Cell], at: Cell) -> bool {
        s.iter().all(|c| {
            let (x, y) = (c.0 + at.0, c.1 + at.1);
            x >= 0 && x < self.w && y < self.h && !self.lies.contains(&(x, y))
        })
    }
    fn lands(&self, s: &[Cell], from: Cell) -> Cell {
        let mut at = from;
        while self.free(s, (at.0, at.1 + 1)) {
            at.1 += 1;
        }
        at
    }
    /// What lies there after a piece, and how many rows went.
    fn with(&self, s: &[Cell], at: Cell) -> (HashSet<Cell>, usize) {
        let mut all = self.lies.clone();
        all.extend(s.iter().map(|c| (c.0 + at.0, c.1 + at.1)));
        let full: Vec<i32> = (0..self.h).filter(|y| (0..self.w).all(|x| all.contains(&(x, *y)))).collect();
        let left = all.into_iter().filter(|c| !full.contains(&c.1)).map(|c| (c.0, c.1 + full.iter().filter(|y| **y > c.1).count() as i32)).collect();
        (left, full.len())
    }
    /// The better the higher: rows gone, few holes, an even top (Dellacherie).
    fn worth(&self, s: &[Cell], at: Cell) -> f64 {
        let (left, rows) = self.with(s, at);
        let tall = s.iter().map(|c| c.1).max().unwrap_or(0) + 1;
        let height = (self.h - at.1) as f64 - tall as f64 / 2.0;
        let on = |x: i32, y: i32| x < 0 || x >= self.w || y >= self.h || left.contains(&(x, y));
        let (mut across, mut down, mut holes, mut wells) = (0, 0, 0, 0);
        for y in 0..self.h {
            if (0..self.w).any(|x| left.contains(&(x, y))) {
                across += (-1..self.w).filter(|x| on(*x, y) != on(x + 1, y)).count();
            }
        }
        for x in 0..self.w {
            let (mut roofed, mut deep) = (false, 0);
            for y in 0..self.h {
                down += (on(x, y) != on(x, y + 1)) as usize;
                holes += (roofed && !on(x, y)) as usize;
                roofed |= on(x, y);
                deep = if !roofed && on(x - 1, y) && on(x + 1, y) { deep + 1 } else { 0 };
                wells += deep;
            }
        }
        -4.5 * height + 3.42 * (rows * rows * 2) as f64 - 3.22 * across as f64 - 9.35 * down as f64 - 7.9 * holes as f64 - 3.39 * wells as f64
    }
    /// The turned shape and the column to drop it in.
    fn best(&self, s: &[Cell], at: Cell) -> Option<(Vec<Cell>, i32)> {
        let mut shapes = vec![s.to_vec()];
        for _ in 0..3 {
            let next = turned(&shapes[shapes.len() - 1], true);
            if !shapes.contains(&next) {
                shapes.push(next);
            }
        }
        let mut best: Option<(f64, Vec<Cell>, i32)> = None;
        for s in shapes {
            // It is moved at the height where it is, or a little lower.
            for x in 0..self.w {
                let y = at.1 + 1;
                let way = (x.min(at.0)..=x.max(at.0)).all(|x| self.free(&s, (x.min(self.w - 1 - s.iter().map(|c| c.0).max().unwrap_or(0)), y)));
                if !way || !self.free(&s, (x, y)) {
                    continue;
                }
                let v = self.worth(&s, self.lands(&s, (x, y)));
                if best.as_ref().is_none_or(|b| v > b.0) {
                    best = Some((v, s.clone(), x));
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }
}

/// Squares that touch, as groups, the highest first.
fn groups(cells: &HashSet<Cell>) -> Vec<Vec<Cell>> {
    let (mut left, mut out) = (cells.clone(), Vec::new());
    while let Some(&s) = left.iter().next() {
        left.remove(&s);
        let (mut g, mut i) = (vec![s], 0);
        while i < g.len() {
            let c = g[i];
            i += 1;
            for n in [(c.0 + 1, c.1), (c.0 - 1, c.1), (c.0, c.1 + 1), (c.0, c.1 - 1)] {
                if left.remove(&n) {
                    g.push(n);
                }
            }
        }
        g.sort_unstable();
        out.push(g);
    }
    out.sort_by_key(|g| g.iter().map(|c| (c.1, c.0)).min());
    out
}

/// The piece that falls, and what lies. `lies`: what is known to lie already.
fn sort_out(well: &Well, all: &HashMap<Cell, Rgb>, lies: Option<&HashSet<Cell>>) -> Option<(Vec<Cell>, HashSet<Cell>)> {
    let new: HashSet<Cell> = all.keys().filter(|c| lies.is_none_or(|l| !l.contains(c))).copied().collect();
    let first = groups(&new).into_iter().next()?;
    // It may stand on its own shadow: then its own colour tells it.
    let piece = if first.len() == 4 {
        first
    } else {
        let top = first.iter().min_by_key(|c| c.1)?;
        let own: HashSet<Cell> = first.iter().filter(|c| far(all[*c], all[top]) <= 40).copied().collect();
        groups(&own).into_iter().next().filter(|g| g.len() == 4)?
    };
    let mut rest: HashSet<Cell> = all.keys().filter(|c| !piece.contains(c)).copied().collect();
    // The shadow: the same shape further down, in one other colour, just where
    // the piece would come to lie.
    for d in 1..well.h {
        let there: Vec<Cell> = piece.iter().map(|c| (c.0, c.1 + d)).collect();
        let own: Vec<&Cell> = there.iter().filter(|c| !piece.contains(c)).collect();
        if own.is_empty() || !own.iter().all(|c| all.get(*c).is_some_and(|p| far(*p, all[&piece[0]]) > 40 && far(*p, all[own[0]]) <= 30)) {
            continue;
        }
        let lies: HashSet<Cell> = rest.iter().filter(|c| !there.contains(c)).copied().collect();
        let pile = Pile { w: well.w, h: well.h, lies };
        if pile.lands(&shape(&piece), corner(&piece)).1 == corner(&there).1 {
            rest = pile.lies;
            break;
        }
    }
    Some((piece, rest))
}

/// Whether pieces fall row by row into a well, from what is seen alone.
#[derive(Default)]
pub(crate) struct Falls(Vec<Well>);

impl Falls {
    pub(crate) fn see(&mut self, a: &Frame, b: &Frame) -> bool {
        let Some(w) = Well::find(a, b).filter(|w| w.h > w.w) else { return false };
        let same = |v: &Well| v.w == w.w && v.h == w.h && (v.size - w.size).abs() < 0.3 && (v.x - w.x).abs().max((v.y - w.y).abs()) < 0.2 * w.size;
        let sure = self.0.iter().any(same);
        self.0.push(w);
        sure
    }
}

pub fn run(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool) -> Result<Stats> {
    let start = host.now();
    let mut s = Stats::default();
    if let Some(k) = &cfg.start_key {
        host.tap(k)?;
    }
    // 1. A piece that falls a row.
    let mut prev = host.grab(area)?;
    if prev.w < 40 || prev.h < 80 {
        bail!("the game's picture is too small");
    }
    let mut wells: Vec<Well> = Vec::new();
    let mut well = loop {
        if cancel() {
            s.ended = "stopped".into();
            return Ok(s);
        }
        host.sleep(0.01);
        let f = host.grab(area)?;
        if (f.w, f.h) != (prev.w, prev.h) {
            bail!("the game's window changed its size");
        }
        if let Some(w) = Well::find(&prev, &f) {
            // One look may be wrong: two that say the same are believed.
            let same = |v: &Well| v.w == w.w && v.h == w.h && (v.size - w.size).abs() < 0.3 && (v.x - w.x).abs().max((v.y - w.y).abs()) < 0.2 * w.size;
            if wells.iter().any(same) || wells.len() > 5 {
                break w;
            }
            wells.push(w);
        }
        prev = f;
        if host.now() - start > 8.0 {
            if let Some(w) = wells.pop() {
                break w;
            }
            bail!("no piece of squares that falls row by row is seen here: start the game first, or play it with key presses");
        }
    };
    s.well = (well.w, well.h);
    let (mut looks, began) = (0usize, host.now());
    let (left, right, turn, drop) = (&cfg.keys[0], &cfg.keys[1], &cfg.keys[2], &cfg.keys[3]);
    let mut clockwise = true;
    let mut last: Option<(HashSet<Cell>, Vec<Cell>)> = None;
    let mut idle = host.now();
    let size = (prev.w, prev.h);
    // 2. One piece after the other.
    'pieces: loop {
        let mut seen: Option<(Vec<Cell>, HashSet<Cell>)> = None;
        let (mut piece, lies) = loop {
            let t = host.now();
            s.secs = t - start;
            s.tick_ms = (t - began) * 1000.0 / looks.max(1) as f64;
            s.ended = if cancel() {
                "stopped"
            } else if cfg.rows > 0 && s.rows >= cfg.rows {
                "the count is reached"
            } else if t - idle > 3.0 {
                "no piece falls any more: the game is over, won or waiting"
            } else if t - start > cfg.max_secs {
                "time is up"
            } else {
                ""
            }
            .into();
            if !s.ended.is_empty() {
                return Ok(s);
            }
            let f = host.grab(area)?;
            looks += 1;
            if (f.w, f.h) != size {
                bail!("the game's window changed its size");
            }
            // No piece where one should be: was the well seen wrong?
            if s.pieces == 0
                && t - idle > 0.6
                && let Some(w) = Well::find(&prev, &f)
            {
                if (w.w, w.h) != s.well || (w.size - well.size).abs() > 0.3 {
                    (s.well, idle, seen) = ((w.w, w.h), t, None);
                }
                well = w;
            }
            let now = sort_out(&well, &well.read(&f), None);
            prev = f;
            // The same twice, and in the upper half: rows that go flash.
            if let (Some(a), Some(b)) = (&now, &seen)
                && a.1 == b.1
                && shape(&a.0) == shape(&b.0)
                && corner(&a.0).1 < well.h / 2
                && last.as_ref().is_none_or(|l| l.0 != a.1 || corner(&a.0).1 < corner(&l.1).1)
            {
                break now.unwrap_or_default();
            }
            seen = now;
            host.sleep(0.004);
        };
        idle = host.now();
        // Rows gone are told by the squares that are missing.
        if let Some((before, _)) = &last {
            let gone = before.len() as i64 + 4 - lies.len() as i64;
            s.rows += (gone.max(0) as f64 / well.w as f64).round() as usize;
            if cfg.rows > 0 && s.rows >= cfg.rows {
                continue;
            }
        }
        s.pieces += 1;
        let pile = Pile { w: well.w, h: well.h, lies };
        let mut goal = pile.best(&shape(&piece), corner(&piece));
        for _ in 0..8 {
            let Some((want, x)) = &goal else { break };
            let own = shape(&piece);
            let mut turns = 0;
            let mut s2 = own.clone();
            while s2 != *want && turns < 4 {
                s2 = turned(&s2, clockwise);
                turns += 1;
            }
            let dx = x - corner(&piece).0;
            if turns == 0 && dx == 0 {
                break;
            }
            let mut expect = own.clone();
            if turns > 0 {
                // One turn where the way it goes is not known yet.
                for _ in 0..if s.pieces == 1 { 1 } else { turns } {
                    host.tap(turn)?;
                    expect = turned(&expect, clockwise);
                }
            } else {
                for _ in 0..dx.abs() {
                    host.tap(if dx < 0 { left } else { right })?;
                }
            }
            // What the keys did.
            let t = host.now();
            let was = (own.clone(), corner(&piece).0);
            loop {
                let f = host.grab(area)?;
                looks += 1;
                if (f.w, f.h) != size {
                    bail!("the game's window changed its size");
                }
                let all = well.read(&f);
                let there = sort_out(&well, &all, Some(&pile.lies)).map(|p| p.0);
                if let Some(p) = there {
                    // Another piece came: this one lies.
                    if corner(&p).1 + 1 < corner(&piece).1 && !pile.lies.iter().all(|c| all.contains_key(c)) {
                        last = Some((pile.lies, piece));
                        continue 'pieces;
                    }
                    let now = (shape(&p), corner(&p).0);
                    let done = if turns > 0 { now.0 == expect } else { now.1 == *x };
                    let moved = now != was;
                    piece = p;
                    if done || moved && host.now() - t > 0.12 {
                        if turns > 0 && !done && now.0 == turned(&own, !clockwise) {
                            clockwise = !clockwise;
                        }
                        break;
                    }
                }
                if host.now() - t > 0.3 || cancel() {
                    break;
                }
                host.sleep(0.004);
            }
            // It fell on meanwhile, or a turn put it elsewhere: is the place
            // still the best that it can reach?
            if !pile.free(want, (*x, corner(&piece).1)) {
                goal = pile.best(&shape(&piece), corner(&piece));
            }
        }
        host.tap(drop)?;
        let t = host.now();
        // A key that only speeds it up is held until the piece lies.
        let mut held = false;
        loop {
            let f = host.grab(area)?;
            looks += 1;
            let all = well.read(&f);
            let now = sort_out(&well, &all, Some(&pile.lies)).map(|p| p.0);
            let falls = now.as_ref().is_some_and(|p| shape(p) == shape(&piece) && corner(p).1 >= corner(&piece).1 && corner(p).0 == corner(&piece).0 && pile.free(&shape(p), (corner(p).0, corner(p).1 + 1)));
            if !falls || cancel() || host.now() - t > 6.0 {
                break;
            }
            if !held && host.now() - t > 0.25 {
                host.key_down(drop)?;
                held = true;
            }
            host.sleep(0.004);
        }
        if held {
            host.key_up(drop)?;
        }
        last = Some((pile.lies, piece));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Look {
        cell: usize,
        size: Cell,
        page: Rgb,
        ground: Rgb,
        frame: Option<Rgb>,
        gap: usize,
        shadow: bool,
        hard: bool,
        right: bool,
        junk: i32,
        step: f64,
        look: f64,
    }

    struct Game {
        l: Look,
        t: f64,
        next: f64,
        pile: Pile,
        piece: Vec<Cell>,
        at: Cell,
        kind: usize,
        kinds: HashMap<Cell, usize>,
        seed: u64,
        rows: usize,
        over: bool,
        held: bool,
    }

    const PIECES: [[Cell; 4]; 7] = [[(0, 0), (1, 0), (2, 0), (3, 0)], [(0, 0), (1, 0), (0, 1), (1, 1)], [(0, 1), (1, 1), (2, 1), (1, 0)], [(0, 1), (1, 1), (2, 1), (0, 0)], [(0, 1), (1, 1), (2, 1), (2, 0)], [(1, 0), (2, 0), (0, 1), (1, 1)], [(0, 0), (1, 0), (1, 1), (2, 1)]];
    const COLOURS: [Rgb; 7] = [[130, 70, 190], [240, 130, 40], [50, 100, 200], [80, 180, 120], [200, 40, 60], [250, 250, 250], [245, 200, 60]];

    impl Game {
        fn new(l: Look, seed: u64) -> Self {
            let mut g = Self { t: 0.0, next: l.step, pile: Pile { w: l.size.0, h: l.size.1, lies: HashSet::new() }, piece: vec![], at: (0, 0), kind: 0, kinds: HashMap::new(), seed, rows: 0, over: false, held: false, l };
            for y in 0..g.l.junk {
                let gap = g.random(g.l.size.0 as u64) as i32;
                for x in 0..g.l.size.0 {
                    let c = (x, g.l.size.1 - 1 - y);
                    if x != gap && g.random(10) < 6 {
                        g.pile.lies.insert(c);
                        let k = g.random(7) as usize;
                        g.kinds.insert(c, k);
                    }
                }
            }
            g.spawn();
            g
        }
        fn random(&mut self, n: u64) -> u64 {
            self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.seed >> 33) % n
        }
        fn spawn(&mut self) {
            self.kind = self.random(7) as usize;
            self.piece = PIECES[self.kind].to_vec();
            self.at = (self.l.size.0 / 2 - 2, 0);
            self.over = !self.pile.free(&self.piece, self.at);
        }
        fn lock(&mut self) {
            for c in &self.piece {
                self.kinds.insert((c.0 + self.at.0, c.1 + self.at.1), self.kind);
            }
            let (left, rows) = self.pile.with(&self.piece, self.at);
            self.pile.lies = left;
            self.rows += rows;
            self.spawn();
        }
        fn pass(&mut self, secs: f64) {
            self.t += secs;
            while !self.over && self.t >= self.next {
                self.next += if self.held { 0.03 } else { self.l.step };
                if self.pile.free(&self.piece, (self.at.0, self.at.1 + 1)) {
                    self.at.1 += 1;
                } else {
                    self.lock();
                }
            }
        }
    }

    impl Host for Game {
        fn grab(&mut self, r: Rect) -> Result<Frame> {
            let (w, h, c) = (r.2 as usize, r.3 as usize, self.l.cell);
            let mut f = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
            let low = self.pile.lands(&self.piece, self.at);
            let on = |at: Cell, x: i32, y: i32| self.piece.contains(&(x - at.0, y - at.1));
            for (y, x) in (0..h).flat_map(|y| (0..w).map(move |x| (y, x))) {
                let mut p = self.l.page;
                let (ix, iy) = (x as i32 - 70, y as i32 - 24);
                let (bw, bh) = (self.l.size.0 * c as i32, self.l.size.1 * c as i32);
                if ix >= 0 && iy >= 0 && ix < bw && iy < bh {
                    p = self.l.ground;
                    let at = (ix / c as i32, iy / c as i32);
                    let (a, b) = (ix as usize % c, iy as usize % c);
                    if a >= self.l.gap && b >= self.l.gap && a < c - self.l.gap && b < c - self.l.gap {
                        let own = |k: usize| if self.l.ground[0] > 200 && k == 5 { [90, 60, 40] } else { COLOURS[k] };
                        let kind = own(self.kind);
                        if on(self.at, at.0, at.1) {
                            p = kind;
                        } else if self.pile.lies.contains(&at) {
                            p = own(self.kinds.get(&at).copied().unwrap_or(0));
                        } else if self.l.shadow && on(low, at.0, at.1) {
                            p = [0, 1, 2].map(|k| ((kind[k] as i32 + 2 * self.l.ground[k] as i32) / 3) as u8);
                        }
                    }
                } else if let Some(line) = self.l.frame.filter(|_| ix >= -2 && iy >= -2 && ix < bw + 2 && iy < bh + 2) {
                    p = line;
                }
                f.data[(y * w + x) * 4..][..3].copy_from_slice(&p);
            }
            self.pass(self.l.look);
            Ok(f)
        }
        fn tap(&mut self, key: &str) -> Result<()> {
            if self.over {
                return Ok(());
            }
            match key {
                "left" if self.pile.free(&self.piece, (self.at.0 - 1, self.at.1)) => self.at.0 -= 1,
                "right" if self.pile.free(&self.piece, (self.at.0 + 1, self.at.1)) => self.at.0 += 1,
                "up" => {
                    let s = turned(&self.piece, self.l.right);
                    // Turned about its middle, not about its corner.
                    let wide = |s: &[Cell]| s.iter().map(|c| c.0).max().unwrap_or(0);
                    let x = self.at.0 + (wide(&self.piece) - wide(&s)).div_euclid(2);
                    if let Some(x) = [x, x - 1, x + 1, x - 2].into_iter().find(|x| self.pile.free(&s, (*x, self.at.1))) {
                        (self.piece, self.at.0) = (s, x);
                    }
                }
                "space" if self.l.hard => {
                    self.at = self.pile.lands(&self.piece, self.at);
                    self.lock();
                }
                _ => {}
            }
            self.pass(0.01);
            Ok(())
        }
        fn key_down(&mut self, _: &str) -> Result<()> {
            (self.held, self.next) = (true, self.t);
            Ok(())
        }
        fn key_up(&mut self, _: &str) -> Result<()> {
            self.held = false;
            Ok(())
        }
        fn now(&mut self) -> f64 {
            self.t
        }
        fn sleep(&mut self, secs: f64) {
            self.pass(secs);
        }
    }

    fn look() -> Look {
        Look { cell: 14, size: (10, 20), page: [36, 34, 40], ground: [0, 0, 0], frame: None, gap: 1, shadow: true, hard: true, right: true, junk: 5, step: 0.22, look: 0.04 }
    }

    fn looks() -> [(&'static str, Look); 5] {
        [
            ("dark, with a shadow", look()),
            ("small squares, turns left", Look { cell: 11, right: false, step: 0.18, ..look() }),
            ("light, with a frame", Look { page: [250, 250, 245], ground: [250, 250, 245], frame: Some([60, 60, 60]), cell: 22, shadow: false, junk: 0, step: 0.5, ..look() }),
            ("no gaps, a slow key", Look { gap: 0, hard: false, cell: 18, step: 0.4, junk: 3, ..look() }),
            ("narrow", Look { size: (8, 16), cell: 26, frame: Some([200, 200, 200]), shadow: false, step: 0.6, junk: 0, ..look() }),
        ]
    }

    #[test]
    fn is_known_by_what_is_seen_alone() {
        for (name, l) in looks() {
            for seed in [3, 8, 21, 34, 5, 13] {
                let area = (0.0, 0.0, (l.size.0 as usize * l.cell + 160) as f64, (l.size.1 as usize * l.cell + 60) as f64);
                let mut g = Game::new(l.clone(), seed);
                assert_eq!(crate::boards::recognise(&mut g, area, &|| false), Some(crate::boards::Board::Falling), "{name} {seed}");
            }
        }
    }

    #[test]
    fn clears_rows_in_wells_of_many_looks() {
        for (name, l) in looks() {
            for seed in [3, 8, 21, 34] {
                let area = (0.0, 0.0, (l.size.0 as usize * l.cell + 160) as f64, (l.size.1 as usize * l.cell + 60) as f64);
                let mut g = Game::new(l.clone(), seed);
                let s = run(&mut g, &Config { rows: 6, max_secs: 240.0, ..Default::default() }, area, &|| false).unwrap_or_else(|e| panic!("{name} {seed}: {e}"));
                assert_eq!(s.well, l.size, "{name} {seed}: {s:?}");
                assert!(g.rows >= 6 && s.rows == g.rows && s.ended == "the count is reached", "{name} {seed}: {} {s:?}", g.rows);
            }
        }
    }

    #[test]
    fn says_when_it_is_over_and_when_nothing_falls() {
        let area = (0.0, 0.0, 300.0, 340.0);
        let mut g = Game::new(look(), 4);
        g.over = true;
        assert!(run(&mut g, &Config::default(), area, &|| false).unwrap_err().to_string().contains("start the game first"));
        // Filled up in the middle of the game.
        let mut g = Game::new(Look { junk: 15, step: 0.12, ..look() }, 5);
        let s = run(&mut g, &Config { max_secs: 30.0, ..Default::default() }, area, &|| false);
        assert!(s.is_err() || s.is_ok_and(|s| !s.ended.is_empty()));
        assert_eq!(run(&mut Game::new(look(), 4), &Config::default(), area, &|| true).unwrap().ended, "stopped");
    }
}
