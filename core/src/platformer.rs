//! A reflex for platform runners: the player runs by itself, one key jumps,
//! and the way ahead is made of things to land on (blocks, pillars, steps)
//! and things that kill (spikes, pits). `runner.rs` models a flat track with
//! things to jump over, which fails as soon as the way goes up a block.
//!
//! The method is the one of the Mario A* bots: know the physics, simulate
//! ahead, press when the simulation says so. Nothing is learned and nothing
//! about a particular game is written down:
//!   1. Every look, the whole way ahead is on screen. It is read afresh each
//!      time into a map of columns: where something is, and whether its top
//!      is flat (solid: stand on it, die on its side) or not (hazard).
//!   2. Structure is told from backdrop and decoration by its ink: the
//!      colour of the ground line, or far darker than the backdrop. Hollow
//!      outlines are filled by flooding the sky from the top.
//!   3. The player is the centroid of its own colour, which does not change
//!      when it spins in the air.
//!   4. Gravity, take-off speed and key lag are fitted to the player's first
//!      jump; scroll speed is the shift of the skyline between looks.
//!   5. Each look, the player's box is simulated ahead against the map,
//!      branching "jump or not" at every grounded step. The jump goes at the
//!      middle of the window of take-off times that live longest, and the
//!      key is sent one lag before, so "jump on landing" is held down before
//!      the landing.
use std::collections::{HashMap, VecDeque};

use anyhow::{Result, bail};

use crate::runner::{Host, Rect, standing};
use crate::vision::Frame;

#[derive(Clone, Debug)]
pub struct Config {
    pub key: String,
    pub games: usize,
    pub max_secs: f64,
    /// First guess of key-to-screen lag, replaced by what the first jump shows.
    pub lag_secs: f64,
    /// How much of the player's size the drawn hazards are shrunk by on each
    /// side: games draw their spikes larger than what kills.
    pub forgive: f64,
    /// Remember where attempts ended and avoid the choice made there.
    pub learn: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { key: "space".into(), games: 1, max_secs: 300.0, lag_secs: 0.03, forgive: 0.12, learn: false }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GameStats {
    pub secs: f64,
    pub jumps: usize,
    pub looks: usize,
    pub look_ms: f64,
    pub lag_ms: f64,
    /// In player sizes and seconds.
    pub speed: f64,
    pub gravity: f64,
    pub takeoff: f64,
    pub ended: String,
}

fn luma(p: &[u8]) -> i32 {
    (p[0] as i32 + 2 * p[1] as i32 + p[2] as i32) / 4
}

fn dist(p: &[u8], c: &[i32; 3]) -> i32 {
    (p[0] as i32 - c[0]).abs() + (p[1] as i32 - c[1]).abs() + (p[2] as i32 - c[2]).abs()
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

/// Something in one column of the map: rows `top..bot`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub top: i32,
    pub bot: i32,
    /// Flat on top: it can be stood on. Otherwise it kills.
    pub solid: bool,
}

/// What one look shows, in cells.
pub struct Map {
    pub w: usize,
    pub h: usize,
    pub cols: Vec<Vec<Run>>,
    /// The player's centre and how many cells of its colour were found.
    pub player: Option<(f64, f64, usize)>,
    /// It looks as it did at the start.
    pub whole: bool,
    /// Cells of its colour, their spread sideways and up-down, their width.
    pub blob: (usize, f64, f64, f64),
}

impl Map {
    /// A small picture of the map: solid white, hazard grey.
    pub fn render(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.w * self.h];
        for (x, col) in self.cols.iter().enumerate() {
            for r in col {
                for y in r.top.max(0) as usize..(r.bot as usize).min(self.h) {
                    out[y * self.w + x] = if r.solid { 255 } else { 120 };
                }
            }
        }
        if let Some((cx, cy, _)) = self.player {
            let (x, y) = (cx as usize, cy as usize);
            for d in 0..6 {
                for (a, b) in [(x + d, y), (x.saturating_sub(d), y), (x, y + d), (x, y.saturating_sub(d))] {
                    if a < self.w && b < self.h {
                        out[b * self.w + a] = 200;
                    }
                }
            }
        }
        out
    }

    /// The top of the highest thing in each column (`h` where there is none).
    fn skyline(&self) -> Vec<i16> {
        self.cols.iter().map(|c| c.first().map_or(self.h as i16, |r| r.top as i16)).collect()
    }
}

/// Reads a frame into a map.
#[derive(Clone, Debug)]
pub struct Eye {
    /// Pixels per cell.
    pub q: usize,
    /// The player's size in cells: the unit of everything.
    pub b: f64,
    /// The player's centre column, in cells.
    pub px: f64,
    pub pcol: [i32; 3],
    pub ink: [i32; 3],
    /// From the player's centre down to its feet, in cells.
    pub half: f64,
    /// How many cells of its colour the player shows as its usual self.
    pub n0: f64,
    last_cy: Option<f64>,
}

impl Eye {
    /// Are the proportions between a pixel's channels those of the player's colour?
    fn tint(&self, p: &[u8]) -> bool {
        let k = (0..3).max_by_key(|&c| self.pcol[c]).unwrap_or(1);
        let (top, mine) = (p[k] as i32, self.pcol[k].max(1));
        (0..3).all(|c| (p[c] as i32 * mine - self.pcol[c] * top).abs() * 8 <= mine * top.max(1))
    }

    pub fn look(&mut self, f: &Frame) -> Map {
        let q = self.q;
        let (gw, gh) = (f.w / q, f.h / q);
        let half = (q / 2).max(1);
        let mut inkm = vec![false; gw * gh];
        let mut whitem = vec![false; gw * gh];
        let mut mine = vec![false; gw * gh];
        let mut lo = vec![0u8; gw * gh];
        // The brightest sample of each cell.
        let mut hi = vec![[0u8; 3]; gw * gh];
        let mut med = vec![[0i32; 3]; gh];
        let mut medl = vec![0i32; gh];
        for cy in 0..gh {
            let mut bins = [[0u32; 64]; 4];
            for cx in 0..gw {
                let (mut lmin, mut lmax) = (255, -1);
                let mut is_mine = false;
                let i = cy * gw + cx;
                for (dx, dy) in [(0, 0), (half, 0), (0, half), (half, half)] {
                    let (x, y) = ((cx * q + dx).min(f.w - 1), (cy * q + dy).min(f.h - 1));
                    let p = &f.data[(y * f.w + x) * 4..];
                    let l = luma(p);
                    lmin = lmin.min(l);
                    if l > lmax {
                        lmax = l;
                        hi[i] = [p[0], p[1], p[2]];
                    }
                    // Its colour, in brightness and in tint: a lamp of a near
                    // colour (more red or more blue for the same green) is not it.
                    is_mine |= dist(p, &self.pcol) < 90 && self.tint(p);
                }
                lo[i] = lmin as u8;
                mine[i] = is_mine;
                let p = &f.data[(cy * q * f.w + cx * q) * 4..];
                for c in 0..3 {
                    bins[c][(p[c] >> 2) as usize] += 1;
                }
                bins[3][(luma(p) >> 2) as usize] += 1;
            }
            // The backdrop of this row: its median colour.
            let mid = |b: &[u32; 64]| {
                let (mut n, mut k) = (0, 0);
                while k < 63 && n + b[k] < gw as u32 / 2 {
                    n += b[k];
                    k += 1;
                }
                k as i32 * 4 + 2
            };
            med[cy] = [mid(&bins[0]), mid(&bins[1]), mid(&bins[2])];
            medl[cy] = mid(&bins[3]);
        }
        // A row that is mostly structure (a long platform, the ground line)
        // has no backdrop of its own: take the upper quartile of the rows
        // around it, a player and a half up and down. Structure is darker
        // than the backdrop far more often than brighter.
        let r = (1.5 * self.b) as usize;
        let over = |y: usize, pick: &dyn Fn(usize) -> i32| {
            let mut v: Vec<i32> = (y.saturating_sub(r)..(y + r + 1).min(gh)).map(pick).collect();
            v.sort_unstable();
            v[v.len() * 3 / 4]
        };
        let back: Vec<i32> = (0..gh).map(|y| over(y, &|k| medl[k])).collect();
        let backc: Vec<[i32; 3]> = (0..gh).map(|y| [over(y, &|k| med[k][0]), over(y, &|k| med[k][1]), over(y, &|k| med[k][2])]).collect();

        // The player: the centroid of its colour around its own column.
        let (c0, c1) = (((self.px - 0.8 * self.b).max(0.0)) as usize, ((self.px + 0.8 * self.b) as usize).min(gw));
        let find = |r0: usize, r1: usize| {
            let (mut n, mut sx, mut sy, mut sxx, mut syy) = (0usize, 0.0, 0.0, 0.0, 0.0);
            let (mut x0, mut x1) = (usize::MAX, 0usize);
            for y in r0..r1 {
                for x in c0..c1 {
                    if mine[y * gw + x] {
                        let (fx, fy) = (x as f64 + 0.5, y as f64 + 0.5);
                        n += 1;
                        sx += fx;
                        sy += fy;
                        sxx += fx * fx;
                        syy += fy * fy;
                        (x0, x1) = (x0.min(x), x1.max(x));
                    }
                }
            }
            if (n as f64) < 0.12 * self.b * self.b {
                return None;
            }
            let (mx, my) = (sx / n as f64, sy / n as f64);
            // In one piece: a square's spread is 0.29 of its side.
            let (dx, dy) = ((sxx / n as f64 - mx * mx).max(0.0).sqrt(), (syy / n as f64 - my * my).max(0.0).sqrt());
            (dx.max(dy) <= 0.5 * self.b).then_some((mx, my, n, dx, dy, (x1 + 1 - x0) as f64))
        };
        let near = self.last_cy.and_then(|cy| find(((cy - 1.7 * self.b).max(0.0)) as usize, ((cy + 1.7 * self.b) as usize).min(gh)));
        let found = near.or_else(|| find(0, gh));
        // Its usual self, or something else in its colour (another vehicle,
        // or its pieces flying apart).
        // Its usual self has its usual amount of colour, in one piece. With
        // clearly less, still in one piece, it rides something else. Pieces
        // flying apart are neither.
        let full = if self.n0 > 0.0 { self.n0 } else { 0.6 * self.b * self.b };
        let found = found.filter(|p| p.2 as f64 >= 0.3 * full && p.3.max(p.4) <= 0.42 * self.b);
        let whole = found.is_some_and(|p| p.2 as f64 >= 0.8 * full && p.3.max(p.4) <= 0.37 * self.b);
        let blob = found.map_or((0, 0.0, 0.0, 0.0), |p| (p.2, p.3, p.4, p.5));
        let player = found.map(|p| (p.0, p.1, p.2));
        self.last_cy = player.map(|p| p.1);

        for i in 0..gw * gh {
            let b = back[i / gw];
            let dark = (lo[i] as i32) * 20 < b * 9 && (lo[i] as i32) + 18 < b;
            // Ink over the backdrop, at any strength from 30%: lines fade
            // toward the edges of the picture and where things appear.
            let bc = &backc[i / gw];
            let (mut dot, mut len) = (0i32, 0i32);
            for c in 0..3 {
                let d = self.ink[c] - bc[c];
                dot += (hi[i][c] as i32 - bc[c]) * d;
                len += d * d;
            }
            let a = dot as f64 / len.max(1) as f64;
            let mut off = 0.0;
            for c in 0..3 {
                off += (hi[i][c] as f64 - bc[c] as f64 - a * (self.ink[c] - bc[c]) as f64).abs();
            }
            let white = a >= 0.3 && off <= 70.0;
            inkm[i] = (white || dark) && !mine[i];
            whitem[i] = white && !mine[i];
        }
        // The player itself is not part of the way.
        if let Some((_, cy, _)) = player {
            let (x0, x1) = (((self.px - 0.5 * self.b - 1.0).max(0.0)) as usize, ((self.px + 0.5 * self.b + 2.0) as usize).min(gw));
            let (y0, y1) = (((cy - 0.5 * self.b - 1.0).max(0.0)) as usize, ((cy + self.half - 1.0).max(0.0) as usize).min(gh));
            for y in y0..y1 {
                for x in x0..x1 {
                    inkm[y * gw + x] = false;
                }
            }
        }
        // Flood the sky from the top: what it cannot reach is occupied, so a
        // block drawn as an outline is filled.
        let mut sky = vec![false; gw * gh];
        let mut stack: Vec<usize> = (0..gw).filter(|&x| !inkm[x]).collect();
        for &i in &stack {
            sky[i] = true;
        }
        while let Some(i) = stack.pop() {
            let (x, y) = (i % gw, i / gw);
            let mut go = |j: usize| {
                if !inkm[j] && !sky[j] {
                    sky[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                go(i - 1);
            }
            if x + 1 < gw {
                go(i + 1);
            }
            if y > 0 {
                go(i - gw);
            }
            if y + 1 < gh {
                go(i + gw);
            }
        }
        // Thin things (an antenna, a speck of outline) are not in the way.
        let mut occ: Vec<bool> = sky.iter().map(|s| !s).collect();
        let thin = ((0.09 * self.b) as usize).max(1);
        for y in 0..gh {
            let mut x = 0;
            while x < gw {
                if !occ[y * gw + x] {
                    x += 1;
                    continue;
                }
                let s = x;
                while x < gw && occ[y * gw + x] {
                    x += 1;
                }
                if x - s <= thin {
                    for i in s..x {
                        occ[y * gw + i] = false;
                    }
                }
            }
        }
        let mut cols: Vec<Vec<Run>> = Vec::with_capacity(gw);
        for x in 0..gw {
            let mut runs: Vec<Run> = Vec::new();
            let mut y = 0;
            while y < gh {
                if !occ[y * gw + x] {
                    y += 1;
                    continue;
                }
                let s = y;
                while y < gh && occ[y * gw + x] {
                    y += 1;
                }
                match runs.last_mut() {
                    Some(l) if s as i32 - l.bot <= 1 => l.bot = y as i32,
                    _ => runs.push(Run { top: s as i32, bot: y as i32, solid: false }),
                }
            }
            cols.push(runs);
        }
        // Solid: the top stays level for a third of a player's width...
        let need = (0.33 * self.b) as usize;
        let tol = (0.08 * self.b).round() as i32;
        let tops: Vec<Vec<i32>> = cols.iter().map(|c| c.iter().map(|r| r.top).collect()).collect();
        for x in 0..gw {
            for k in 0..cols[x].len() {
                let t = tops[x][k];
                let level = |c: usize| tops[c].iter().any(|&u| (u - t).abs() <= 1);
                let mut n = 1;
                let mut c = x;
                while c > 0 && n < need && level(c - 1) {
                    c -= 1;
                    n += 1;
                }
                c = x;
                while c + 1 < gw && n < need && level(c + 1) {
                    c += 1;
                    n += 1;
                }
                // And the top is drawn in the ink of the ground (under the
                // player its own dark rim may lie a row above that line).
                let inked = (t..(t + 3).min(gh as i32)).any(|y| whitem[y as usize * gw + x]);
                cols[x][k].solid = n >= need && inked;
            }
        }
        // ...a small bump on a level top (a knob, a lamp) belongs to it...
        let bump = (0.4 * self.b) as usize;
        let solid_top = |cols: &Vec<Vec<Run>>, c: usize, near: i32, tol: i32| cols[c].iter().find(|r| r.solid && (r.top - near).abs() <= tol).map(|r| r.top);
        let mut x = 1;
        while x + 1 < gw {
            let mut done = false;
            for k in 0..cols[x].len() {
                let r = cols[x][k];
                if r.solid {
                    continue;
                }
                // The level to the left of this column, just under its top.
                let Some(l) = cols[x - 1].iter().find(|u| u.solid && u.top >= r.top && u.top <= r.top + (0.5 * self.b) as i32 && u.top < r.bot).map(|u| u.top) else { continue };
                let mut e = x;
                while e < gw && e - x <= bump && solid_top(&cols, e, l, tol).is_none() && cols[e].iter().any(|u| !u.solid && u.top <= l && u.bot > l) {
                    e += 1;
                }
                if e < gw && e - x <= bump && solid_top(&cols, e, l, tol).is_some() {
                    for c in x..e {
                        for u in cols[c].iter_mut() {
                            if !u.solid && u.top <= l && u.bot > l {
                                u.top = l;
                                u.solid = true;
                            }
                        }
                    }
                    x = e;
                    done = true;
                    break;
                }
            }
            if !done {
                x += 1;
            }
        }
        // ...a level stretch too short to stand on is not a floor, and neither
        // is a short one sunk between hazards (the bottom of a pit).
        let wide = (0.7 * self.b) as usize;
        let rise = |cols: &Vec<Vec<Run>>, c: usize, t: i32, any: bool| cols[c].iter().any(|u| (any || !u.solid) && u.top <= t - 2 && u.bot >= t - 1);
        let mut x = 0;
        while x < gw {
            let mut next = x + 1;
            for k in 0..cols[x].len() {
                if !cols[x][k].solid || (x > 0 && solid_top(&cols, x - 1, cols[x][k].top, tol).is_some()) {
                    continue;
                }
                // A stretch starts here: follow it to the right.
                let (t0, mut t, mut z) = (cols[x][k].top, cols[x][k].top, x);
                while z + 1 < gw
                    && let Some(u) = solid_top(&cols, z + 1, t, tol)
                    && (u - t0).abs() <= tol
                {
                    t = u;
                    z += 1;
                }
                let len = z - x + 1;
                let cut = x == 0 || z + 1 >= gw;
                let near = ((0.3 * self.b) as usize).min(x).min(gw - 1 - z);
                let sunk = len < (2.0 * self.b) as usize && !cut && {
                    let (l, r) = ((1..=near).any(|d| rise(&cols, x - d, t0, false)), (1..=near).any(|d| rise(&cols, z + d, t, false)));
                    (l && (r || (1..=near).any(|d| rise(&cols, z + d, t, true)))) || (r && (1..=near).any(|d| rise(&cols, x - d, t0, true)))
                };
                if (len < wide && !cut) || sunk {
                    let mut t = t0;
                    for c in x..=z {
                        if let Some(u) = cols[c].iter_mut().find(|r| r.solid && (r.top - t).abs() <= tol) {
                            t = u.top;
                            u.solid = false;
                        }
                    }
                }
                next = next.max(x + 1);
            }
            x = next;
        }
        // What touches the player now does not kill, or it would be dead:
        // its own corners when it spins, sparks, its trail.
        if let Some((_, cy, _)) = player {
            let m = 0.75 * self.b;
            for c in ((self.px - m).max(0.0)) as usize..((self.px + m) as usize).min(gw) {
                cols[c].retain(|r| r.solid || (r.top as f64) > cy + m || (r.bot as f64) < cy - m);
            }
        }
        Map { w: gw, h: gh, cols, player, whole, blob }
    }
}

/// The measured physics, in cells and seconds (rows grow downward).
#[derive(Clone, Copy, Debug)]
pub struct Physics {
    pub v: f64,
    pub g: f64,
    pub v0: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Flight {
    Dead(usize),
    /// Alive as far as can be seen.
    Far,
    Land(usize, f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Dead,
    Ground(f64),
    Air(f64, f64),
}

/// Simulates the player's box ahead through a map.
pub struct Sim<'a> {
    map: &'a Map,
    ph: Physics,
    b: f64,
    px: f64,
    forgive: f64,
    /// Seconds per step.
    dt: f64,
    /// Steps to the edge of what can be seen.
    pub n_max: usize,
    memo: HashMap<(u32, i32), u32>,
    rooms: HashMap<(u32, i32), f64>,
    /// Places (steps from now) where a jump is known to have ended badly.
    avoid: Vec<(i64, i64)>,
}

impl<'a> Sim<'a> {
    pub fn new(map: &'a Map, ph: Physics, b: f64, px: f64, forgive: f64) -> Self {
        let dt = 1.0 / 120.0;
        // Things fade in at the far edge: do not trust the last stretch.
        let reach = map.w as f64 - 1.3 * b - (px + 0.5 * b);
        let n_max = (reach / (ph.v * dt)).max(0.0) as usize;
        Self { map, ph, b, px, forgive, dt, n_max, memo: HashMap::new(), rooms: HashMap::new(), avoid: Vec::new() }
    }

    fn x(&self, n: usize) -> f64 {
        self.px + self.ph.v * self.dt * n as f64
    }

    fn col(&self, x: f64) -> &[Run] {
        let i = x.max(0.0) as usize;
        self.map.cols.get(i).map_or(&[], |c| c.as_slice())
    }

    /// Does the box at step `n` with its feet at `feet` touch a hazard?
    fn hazard(&self, n: usize, feet: f64) -> bool {
        let x = self.x(n);
        let m = self.forgive * self.b;
        let (a, z) = (x - 0.5 * self.b + m, x + 0.5 * self.b - m);
        let (top, bot) = (feet - self.b + m, feet - m);
        let mut c = a;
        while c <= z {
            if self.col(c).iter().any(|r| !r.solid && (r.top as f64) < bot && (r.bot as f64) > top) {
                return true;
            }
            c += 2.0;
        }
        false
    }

    /// Solids under and around the box: the surface it comes to stand on, or
    /// a deadly hit, or nothing.
    fn solids(&self, n: usize, was: f64, feet: f64, falling: bool) -> (Option<f64>, bool) {
        let x = self.x(n);
        let (a, z) = (x - 0.42 * self.b, x + 0.42 * self.b);
        let mut land: Option<f64> = None;
        let mut c = a;
        while c <= z {
            for r in self.col(c) {
                if !r.solid || (r.top as f64) >= feet || (r.bot as f64) <= feet - self.b {
                    continue;
                }
                let top = r.top as f64;
                if falling && was <= top + 0.25 * self.b {
                    // Coming down from a flight, count on a landing only with
                    // a third of the box over the top: the flight may fall a
                    // little short or long of what was reckoned.
                    if was < feet - 0.01 && (c < x - 0.32 * self.b || c > x + 0.32 * self.b) {
                        continue;
                    }
                    land = Some(land.map_or(top, |l: f64| l.min(top)));
                } else {
                    // Not from above: its side or its underside. Deadly once
                    // the middle of the box is in it.
                    let (ia, iz) = (x - 0.2 * self.b, x + 0.2 * self.b);
                    let (it, ib) = (feet - 0.75 * self.b, feet - 0.25 * self.b);
                    if c >= ia && c <= iz && top < ib && (r.bot as f64) > it {
                        return (None, true);
                    }
                }
            }
            c += 2.0;
        }
        (land, false)
    }

    fn supported(&self, n: usize, feet: f64) -> Option<f64> {
        let x = self.x(n);
        let (a, z) = (x - 0.42 * self.b, x + 0.42 * self.b);
        let mut best: Option<f64> = None;
        let mut c = a;
        while c <= z {
            for r in self.col(c) {
                if r.solid && (r.top as f64 - feet).abs() <= 2.0 {
                    best = Some(best.map_or(r.top as f64, |l: f64| l.min(r.top as f64)));
                }
            }
            c += 2.0;
        }
        best
    }

    /// One step on the ground, from step `n` to `n + 1`.
    fn walk(&self, n: usize, feet: f64) -> Step {
        if self.hazard(n + 1, feet) {
            return Step::Dead;
        }
        let (land, dead) = self.solids(n + 1, feet, feet + 0.5, true);
        if dead {
            return Step::Dead;
        }
        if let Some(top) = land {
            return Step::Ground(top);
        }
        match self.supported(n + 1, feet) {
            Some(top) => Step::Ground(top),
            None => Step::Air(feet, 0.0),
        }
    }

    /// One step in the air.
    fn fly(&self, n: usize, feet: f64, vy: f64) -> Step {
        let (g, dt) = (self.ph.g, self.dt);
        let new = feet + vy * dt + 0.5 * g * dt * dt;
        let vy2 = vy + g * dt;
        if self.hazard(n + 1, new) {
            return Step::Dead;
        }
        let (land, dead) = self.solids(n + 1, feet, new, vy2 >= 0.0);
        if dead || new > self.map.h as f64 + self.b {
            return Step::Dead;
        }
        match land {
            Some(top) => Step::Ground(top),
            None => Step::Air(new, vy2),
        }
    }

    /// Fly from step `n` until something happens.
    fn flight(&self, mut n: usize, mut feet: f64, mut vy: f64) -> Flight {
        while n < self.n_max {
            match self.fly(n, feet, vy) {
                Step::Dead => return Flight::Dead(n),
                Step::Ground(top) => return Flight::Land(n + 1, top),
                Step::Air(f, v) => (feet, vy) = (f, v),
            }
            n += 1;
        }
        Flight::Far
    }

    /// How many steps the player lives, flying from step `n`, then choosing
    /// its jumps as well as can be.
    fn air(&mut self, n: usize, feet: f64, vy: f64) -> usize {
        match self.flight(n, feet, vy) {
            Flight::Dead(n) => n,
            Flight::Far => self.n_max,
            Flight::Land(n, top) => self.ground(n, top),
        }
    }

    fn avoided(&self, n: usize) -> bool {
        let at = (self.x(n) - self.px) as i64;
        self.avoid.iter().any(|(a, z)| at >= *a && at <= *z)
    }

    fn jump(&mut self, n: usize, feet: f64) -> usize {
        if self.avoided(n) {
            return n;
        }
        self.air(n, feet, -self.ph.v0)
    }

    /// The same, standing at step `n`.
    fn ground(&mut self, n: usize, feet: f64) -> usize {
        if n >= self.n_max {
            return self.n_max;
        }
        let key = (n as u32, feet.round() as i32);
        if let Some(v) = self.memo.get(&key) {
            return *v as usize;
        }
        let a = self.jump(n, feet);
        let b = if a >= self.n_max {
            a
        } else {
            match self.walk(n, feet) {
                Step::Dead => n,
                Step::Ground(top) => self.ground(n + 1, top),
                Step::Air(f, v) => self.air(n + 1, f, v),
            }
        };
        let v = a.max(b);
        self.memo.insert(key, v as u32);
        v
    }

    /// This stretch of ground from step `n`: for every `stride`th step, what
    /// a jump there leads to (None: death sooner or later; Some(None): out of
    /// sight alive; Some(Some(landing)): a landing from which the player can
    /// live on), and whether never jumping here lives too.
    #[allow(clippy::type_complexity)]
    fn stretch(&mut self, mut n: usize, mut feet: f64, stride: usize) -> (Vec<(usize, Option<Option<(usize, f64)>>)>, bool) {
        let mut out = Vec::new();
        let n0 = n;
        loop {
            if n >= self.n_max {
                return (out, true);
            }
            if (n - n0) % stride == 0 {
                let j = if self.avoided(n) {
                    None
                } else {
                    match self.flight(n, feet, -self.ph.v0) {
                        Flight::Dead(_) => None,
                        Flight::Far => Some(None),
                        Flight::Land(m, top) => (self.ground(m, top) >= self.n_max).then_some(Some((m, top))),
                    }
                };
                out.push((n, j));
            }
            match self.walk(n, feet) {
                Step::Dead => return (out, false),
                Step::Ground(top) => feet = top,
                Step::Air(f, v) => {
                    let lives = self.air(n + 1, f, v) >= self.n_max;
                    return (out, lives);
                }
            }
            n += 1;
        }
    }

    /// How much room the next jump has after landing at step `n`: half the
    /// longest run of take-offs that live, in steps. Plenty if none is needed.
    fn room(&mut self, n: usize, feet: f64) -> f64 {
        let key = (n as u32, feet.round() as i32);
        if let Some(v) = self.rooms.get(&key) {
            return *v;
        }
        let (js, stay) = self.stretch(n, feet, 2);
        let mut best = 0usize;
        let mut cur = 0usize;
        for (_, j) in &js {
            cur = if j.is_some() { cur + 2 } else { 0 };
            best = best.max(cur);
        }
        let v = if stay { f64::MAX } else { best as f64 / 2.0 };
        self.rooms.insert(key, v);
        v
    }

    /// The best moment for the next take-off, in seconds from now, and how
    /// long the best plan lives (in steps; `n_max` is "as far as can be
    /// seen"). None: no jump is needed from where the player stands or lands.
    pub fn plan(&mut self, feet: f64, vy: f64, grounded: bool) -> (Option<f64>, usize) {
        let (when, lives, _) = self.plan_from(feet, vy, grounded);
        (when, lives)
    }

    /// As `plan`, and when the player is in the air: when it lands.
    pub fn plan_from(&mut self, feet: f64, vy: f64, grounded: bool) -> (Option<f64>, usize, Option<f64>) {
        let (mut n, mut feet) = (0usize, feet);
        let mut land = None;
        if !grounded {
            match self.flight(0, feet, vy) {
                Flight::Dead(n) => return (None, n, None),
                Flight::Far => return (None, self.n_max, None),
                Flight::Land(m, top) => (n, feet) = (m, top),
            }
            land = Some(n as f64 * self.dt);
        }
        let (js, stay) = self.stretch(n, feet, 1);
        if stay {
            return (None, self.n_max, land);
        }
        if js.iter().any(|j| j.1.is_some()) {
            // Among the take-offs that live: the one with the most room, for
            // itself (steps to the nearer end of its run) and for the jump
            // after it. Room beyond a tenth of a second is all the same.
            let cap = 0.1 / self.dt;
            let mut score = vec![-1.0f64; js.len()];
            let mut i = 0;
            while i < js.len() {
                if js[i].1.is_none() {
                    i += 1;
                    continue;
                }
                let a = i;
                while i < js.len() && js[i].1.is_some() {
                    i += 1;
                }
                for k in a..i {
                    // A run that starts where the stretch starts has no early
                    // end: a key held down jumps on landing.
                    let left = if a == 0 { f64::MAX } else { (k - a + 1) as f64 };
                    let right = (i - k) as f64;
                    let next = match js[k].1 {
                        Some(Some((m, top))) => self.room(m, top),
                        _ => f64::MAX,
                    };
                    score[k] = left.min(right).min(next).min(cap);
                }
            }
            let best = score.iter().cloned().fold(-1.0, f64::max);
            // The last run of the best: earlier ones are hops nobody needs.
            let last = score.iter().rposition(|s| *s >= best - 0.5).unwrap_or(0);
            let mut first = last;
            while first > 0 && score[first - 1] >= best - 0.5 {
                first -= 1;
            }
            let mid = (js[first].0 + js[last].0) as f64 / 2.0;
            return (Some(mid * self.dt), self.n_max, land);
        }
        // Nothing lives as far as can be seen: live as long as can be.
        let mut jumps: Vec<(usize, usize)> = Vec::new();
        let stay;
        loop {
            if n >= self.n_max {
                stay = self.n_max;
                break;
            }
            jumps.push((n, self.jump(n, feet)));
            match self.walk(n, feet) {
                Step::Dead => {
                    stay = n;
                    break;
                }
                Step::Ground(top) => feet = top,
                Step::Air(f, v) => {
                    stay = self.air(n + 1, f, v);
                    break;
                }
            }
            n += 1;
        }
        let best = jumps.iter().map(|j| j.1).max().unwrap_or(0);
        if stay >= best {
            return (None, stay, land);
        }
        let last = jumps.iter().rposition(|j| j.1 == best).unwrap_or(0);
        let mut first = last;
        while first > 0 && jumps[first - 1].1 == best {
            first -= 1;
        }
        let mid = (jumps[first].0 + jumps[last].0) as f64 / 2.0;
        (Some(mid * self.dt), best, land)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    Down,
    Up,
    /// The player is gone: the attempt is over.
    Over,
}

/// A flight being watched: the row it left and its speed then, the highest
/// row since, the lowest row since the top, and whether the top is behind.
#[derive(Clone, Copy, Debug)]
struct Launch {
    level: f64,
    speed: f64,
    high: f64,
    deep: f64,
    apex: bool,
}

/// The pure part: frames in, key presses out.
pub struct Brain {
    pub eye: Eye,
    cfg: Config,
    pub v: Option<f64>,
    pub g: Option<f64>,
    pub v0: Option<f64>,
    pub lag: f64,
    vs: Vec<f64>,
    fits: Vec<(f64, f64, f64)>,
    sky: VecDeque<(f64, Vec<i16>)>,
    last: Option<(f64, f64)>,
    look_dt: f64,
    down: bool,
    down_at: f64,
    /// The press that started the jump being measured, and the feet row then.
    press: Option<(f64, f64)>,
    arc: Vec<(f64, f64)>,
    was_grounded: bool,
    launch: Option<Launch>,
    level: f64,
    lost_since: Option<f64>,
    /// How far the view has moved down in all, in cells.
    cam: f64,
    odd: usize,
    flown: VecDeque<(f64, f64)>,
    began: Option<f64>,
    halves: Vec<f64>,
    /// How far the way has scrolled since the attempt began, in cells.
    pub travelled: f64,
    last_jump_at: f64,
    /// Where earlier attempts ended, with the take-off that led there.
    deaths: Vec<f64>,
    pub stats: GameStats,
    trace: bool,
    pub maps: VecDeque<(f64, usize, usize, Vec<u8>)>,
    keep_maps: usize,
}

impl Brain {
    pub fn new(eye: Eye, cfg: &Config) -> Self {
        Self {
            eye,
            cfg: cfg.clone(),
            v: None,
            g: None,
            v0: None,
            lag: cfg.lag_secs,
            vs: Vec::new(),
            fits: Vec::new(),
            sky: VecDeque::new(),
            last: None,
            look_dt: 0.02,
            down: false,
            down_at: 0.0,
            press: None,
            arc: Vec::new(),
            was_grounded: true,
            launch: None,
            level: 0.0,
            lost_since: None,
            cam: 0.0,
            odd: 0,
            flown: VecDeque::new(),
            began: None,
            halves: Vec::new(),
            travelled: 0.0,
            last_jump_at: 0.0,
            deaths: Vec::new(),
            stats: GameStats::default(),
            trace: std::env::var_os("OXIDIVE_PLAT_TRACE").is_some(),
            maps: VecDeque::new(),
            keep_maps: if std::env::var_os("OXIDIVE_PLAT_DUMP").is_some() { 90 } else { 0 },
        }
    }

    /// A new attempt: keep what was measured.
    pub fn restart(&mut self) {
        if self.cfg.learn && self.last_jump_at > 0.0 {
            self.deaths.push(self.last_jump_at);
        }
        self.sky.clear();
        self.last = None;
        self.press = None;
        self.arc.clear();
        self.was_grounded = true;
        self.launch = None;
        self.lost_since = None;
        self.odd = 0;
        self.flown.clear();
        self.began = None;
        self.travelled = 0.0;
        self.last_jump_at = 0.0;
        self.eye.last_cy = None;
        self.maps.clear();
        self.stats = GameStats::default();
    }

    /// The measured physics, with the genre's usual values (in blocks: a
    /// scroll of 10.4 a second, gravity 94, take-off 20.3, as measured on a
    /// well-known level at normal speed) for what is not measured yet, so
    /// the first spike of a level, which comes before the scroll can be
    /// measured on a flat start, is jumped too.
    fn physics(&self) -> Option<Physics> {
        let b = self.eye.b;
        Some(Physics { v: self.v.unwrap_or(10.4 * b), g: self.g.unwrap_or(94.0 * b), v0: self.v0.unwrap_or(20.3 * b) })
    }

    /// Scroll speed: how far the skyline moved since a look a little ago.
    fn measure_speed(&mut self, t: f64, map: &Map) {
        let sky = map.skyline();
        let b = self.eye.b;
        if let Some((t0, old)) = self.sky.front()
            && t - t0 >= 0.08
        {
            let dt = t - t0;
            let (lo, hi) = match self.v {
                Some(v) => (((v * dt) - 0.25 * b).max(1.0) as usize, ((v * dt) + 0.25 * b) as usize),
                None => (2, (30.0 * b * dt) as usize),
            };
            let edge = (1.5 * b) as usize;
            let w = sky.len();
            // The floor: the most common top. Only what stands out of it counts.
            let mut count: HashMap<i16, usize> = HashMap::new();
            for s in &sky {
                *count.entry(*s).or_default() += 1;
            }
            let floor = count.into_iter().max_by_key(|c| c.1).map_or(0, |c| c.0);
            let cap = (b / 3.0) as i32;
            let cost = |s: usize| -> Option<f64> {
                if s + edge + 8 >= w {
                    return None;
                }
                let (mut sum, mut n, mut feat) = (0i64, 0i64, 0usize);
                for c in 0..w - s - edge {
                    let (a, z) = (old[c + s] as i32, sky[c] as i32);
                    sum += (a - z).abs().min(cap) as i64;
                    n += 1;
                    if (z - floor as i32).abs() > 2 {
                        feat += 1;
                    }
                }
                (feat as f64 >= 0.3 * b).then(|| sum as f64 / n as f64)
            };
            let mut best: Option<(usize, f64)> = None;
            for s in lo..=hi {
                if let Some(c) = cost(s)
                    && best.is_none_or(|b| c < b.1)
                {
                    best = Some((s, c));
                }
            }
            if let Some((s, c)) = best
                && s > lo
                && s < hi
                && let (Some(a), Some(z)) = (cost(s - 1), cost(s + 1))
                && c < 0.5 * cost(0).unwrap_or(f64::MAX).max(0.02)
            {
                let d = a - 2.0 * c + z;
                let frac = if d > 1e-9 { 0.5 * (a - z) / d } else { 0.0 };
                self.vs.push((s as f64 + frac.clamp(-0.5, 0.5)) / dt);
                if self.vs.len() > 31 {
                    self.vs.remove(0);
                }
                if self.vs.len() >= 3 {
                    self.v = Some(median(&mut self.vs.clone()));
                }
            }
        }
        self.sky.push_back((t, sky));
        while self.sky.len() > 6 {
            self.sky.pop_front();
        }
    }

    /// A jump just ended: fit a parabola to it.
    fn fit_arc(&mut self) {
        let Some((press, ground)) = self.press.take() else { return };
        let pts = std::mem::take(&mut self.arc);
        if pts.len() < 8 {
            return;
        }
        // y = a t^2 + b t + c, by least squares, with t from the press.
        let n = pts.len() as f64;
        let (mut s1, mut s2, mut s3, mut s4, mut y0, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for &(t, y) in &pts {
            let t = t - press;
            s1 += t;
            s2 += t * t;
            s3 += t * t * t;
            s4 += t * t * t * t;
            y0 += y;
            y1 += y * t;
            y2 += y * t * t;
        }
        let det = |m: [[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
        let d = det([[s4, s3, s2], [s3, s2, s1], [s2, s1, n]]);
        if d.abs() < 1e-12 {
            return;
        }
        let a = det([[y2, s3, s2], [y1, s2, s1], [y0, s1, n]]) / d;
        let b = det([[s4, y2, s2], [s3, y1, s1], [s2, y0, n]]) / d;
        let c = det([[s4, s3, y2], [s3, s2, y1], [s2, s1, y0]]) / d;
        let worst = pts.iter().map(|&(t, y)| (a * (t - press) * (t - press) + b * (t - press) + c - y).abs()).fold(0.0, f64::max);
        if self.trace {
            eprintln!("arc: {} points a={a:.1} b={b:.1} c={c:.1} worst={worst:.2} ground={ground:.1}", pts.len());
        }
        if a <= 0.0 || worst > 0.3 * self.eye.b {
            return;
        }
        // Take-off: where the parabola leaves the ground row, going up.
        let disc = b * b - 4.0 * a * (c - ground);
        if disc <= 0.0 {
            return;
        }
        let t0 = (-b - disc.sqrt()) / (2.0 * a);
        let v0 = -(2.0 * a * t0 + b);
        if v0 <= 0.0 || !(-0.05..0.4).contains(&t0) {
            return;
        }
        self.fits.push((2.0 * a, v0, t0.max(0.0)));
        if self.fits.len() > 9 {
            self.fits.remove(0);
        }
        let pick = |k: usize| median(&mut self.fits.iter().map(|f| [f.0, f.1, f.2][k]).collect::<Vec<_>>());
        (self.g, self.v0, self.lag) = (Some(pick(0)), Some(pick(1)), pick(2));
        if self.trace {
            eprintln!("fit: g={:.1} v0={:.1} lag={:.3} (this one {:.1} {:.1} {:.3}, worst {:.2}) in blocks: g={:.1} v0={:.2}", self.g.unwrap(), self.v0.unwrap(), self.lag, 2.0 * a, v0, t0, worst, self.g.unwrap() / self.eye.b, self.v0.unwrap() / self.eye.b);
        }
    }

    /// Flying: hold the key or not. The free height ahead is followed column
    /// by column as a funnel (each column's gap cut down to what the gaps
    /// before it leave open); the key is held whenever the player, a little
    /// later at its present speed, would be under the funnel's middle.
    fn steer(&mut self, map: &Map, cy: f64, t: f64) -> bool {
        let b = self.eye.b;
        self.flown.push_back((t, cy));
        while self.flown.len() > 5 {
            self.flown.pop_front();
        }
        // Speed: the slope of the last looks (single time stamps jitter).
        let n = self.flown.len() as f64;
        let (mt, my) = (self.flown.iter().map(|p| p.0).sum::<f64>() / n, self.flown.iter().map(|p| p.1).sum::<f64>() / n);
        let (mut num, mut den) = (0.0, 0.0);
        for (pt, py) in &self.flown {
            num += (pt - mt) * (py - my);
            den += (pt - mt) * (pt - mt);
        }
        let vy = if den > 1e-9 { num / den } else { 0.0 };
        let v = self.v.unwrap_or(10.0 * b);
        let pad = 0.6 * b;
        let (mut lo, mut hi) = (0.0f64, map.h as f64);
        let first = (self.eye.px - 0.5 * b).max(0.0) as usize;
        let last = ((self.eye.px + 0.5 * b + 0.5 * v) as usize).min(map.w.saturating_sub((1.3 * b) as usize));
        let mut c = first;
        while c < last {
            // The gaps of this column, top to bottom.
            let mut gaps: Vec<(f64, f64)> = Vec::new();
            let mut top = 0.0;
            for r in &map.cols[c] {
                if r.top as f64 - top > 1.0 {
                    gaps.push((top, r.top as f64));
                }
                top = r.bot as f64;
            }
            if map.h as f64 - top > 1.0 {
                gaps.push((top, map.h as f64));
            }
            // The one that shares the most with the funnel so far.
            let pick = gaps.iter().map(|g| (g.1.min(hi) - g.0.max(lo), *g)).max_by(|a, z| a.0.total_cmp(&z.0));
            let Some((share, g)) = pick else { break };
            let (a, z) = ((g.0 + pad).max(lo), (g.1 - pad).min(hi));
            if share <= 0.0 || z - a < 0.2 * b {
                // No way through at this height: as far as the funnel goes,
                // but aim at that column's widest gap from now on.
                if c == first {
                    (lo, hi) = (g.0, g.1);
                }
                break;
            }
            (lo, hi) = (a, z);
            c += 2;
        }
        let aim = (lo + hi) / 2.0;
        let ahead = cy + vy * 0.14;
        if self.trace {
            eprintln!("t={t:.3} fly y={cy:.1} vy={vy:.0} funnel={lo:.0}..{hi:.0} aim={aim:.0} key={} blob={:?}", (ahead > aim) as u8, map.blob);
        }
        ahead > aim
    }

    pub fn step(&mut self, f: &Frame, t: f64) -> Vec<Act> {
        let mut out = Vec::new();
        let map = self.eye.look(f);
        self.stats.looks += 1;
        let began = *self.began.get_or_insert(t);
        if self.keep_maps > 0 {
            self.maps.push_back((t, map.w, map.h, map.render()));
            while self.maps.len() > self.keep_maps {
                self.maps.pop_front();
            }
        }
        let Some((_, cy, _)) = map.player else {
            let since = *self.lost_since.get_or_insert(t);
            if t - since > 0.3 {
                if self.down {
                    self.down = false;
                    out.push(Act::Up);
                }
                out.push(Act::Over);
            }
            return out;
        };
        self.lost_since = None;
        if !map.whole {
            // Not its usual self: another vehicle. Until shown otherwise it
            // is one that climbs while the key is held and sinks when not.
            self.odd += 1;
            if self.odd >= 3 {
                self.last = None;
                self.launch = None;
                self.press = None;
                let want = self.steer(&map, cy, t);
                if want != self.down {
                    self.down = want;
                    self.down_at = t;
                    out.push(if want { Act::Down } else { Act::Up });
                }
                return out;
            }
        } else {
            if self.odd >= 3 && self.down {
                self.down = false;
                out.push(Act::Up);
            }
            self.odd = 0;
            self.flown.clear();
        }
        let b = self.eye.b;
        let dt = self.last.map_or(0.0, |l| t - l.0);
        if dt > 0.0 {
            self.look_dt = 0.8 * self.look_dt + 0.2 * dt.min(0.1);
            if let Some(v) = self.v {
                self.travelled += v * dt;
            }
        }
        // How far the view moved up or down since the last look: the same
        // shapes, shifted sideways by the scroll, stand that much lower.
        if let (Some(v), Some((t1, old))) = (self.v, self.sky.back())
            && dt > 0.0
            && (t - t1 - dt).abs() < 1e-6
        {
            let sky = map.skyline();
            let s = (v * dt).round() as usize;
            let mut d: Vec<f64> = (0..sky.len().saturating_sub(s + (1.5 * b) as usize)).filter(|&c| (old[c + s] as usize) < map.h && (sky[c] as usize) < map.h).map(|c| (sky[c] - old[c + s]) as f64).collect();
            if d.len() >= 8 {
                let shift = median(&mut d);
                if shift.abs() <= 0.5 * b {
                    self.cam += shift;
                    self.level += shift;
                    if let Some(l) = self.launch.as_mut() {
                        l.level += shift;
                        l.high += shift;
                        l.deep += shift;
                    }
                }
            }
        }
        self.measure_speed(t, &map);

        // Where it stands: a solid top right under its feet, and no motion.
        let px = self.eye.px;
        let under = |feet: f64, tol: f64| -> Option<f64> {
            let mut best: Option<f64> = None;
            let mut c = px - 0.42 * b;
            while c <= px + 0.42 * b {
                for r in map.cols.get(c.max(0.0) as usize).map_or(&[][..], |c| c.as_slice()) {
                    if r.solid && (r.top as f64 - feet).abs() <= tol && best.is_none_or(|l| (r.top as f64 - feet).abs() < (l - feet).abs()) {
                        best = Some(r.top as f64);
                    }
                }
                c += 2.0;
            }
            best
        };
        let mut feet = cy + self.eye.half;
        let still = self.last.is_some_and(|l| (cy - l.1).abs() <= 0.05 * b);
        // The first looks of the first attempt: how far its feet are from
        // its centre.
        if self.halves.len() < 3 {
            if still && let Some(top) = under(cy + 0.5 * b, 0.3 * b) {
                self.halves.push(top - cy);
                if self.halves.len() == 3 {
                    self.eye.half = median(&mut self.halves.clone());
                    if self.trace {
                        eprintln!("half={:.2} b={:.1} px={:.1} q={}", self.eye.half, b, px, self.eye.q);
                    }
                }
            }
            self.last = Some((t, cy));
            return out;
        }
        let support = under(feet, 0.16 * b);
        // Standing: a solid top under the feet, and either no motion or a
        // fall that has just reached it.
        let rising = self.last.is_some_and(|l| cy < l.1 - 0.04 * b);
        let grounded = support.is_some() && !rising && (still || self.launch.is_some_and(|l| l.apex));
        let mut vy = 0.0;
        if grounded {
            feet = support.unwrap();
            self.launch = None;
            self.level = feet;
        } else {
            // Left the ground: upward is a jump, else a fall.
            let mut l = self.launch.unwrap_or(Launch { level: self.level, speed: if feet < self.level - 1.0 { self.v0.unwrap_or(0.0) } else { 0.0 }, high: feet, deep: feet, apex: false });
            l.high = l.high.min(feet);
            l.apex = l.apex || feet > l.high + 1.5 || l.speed == 0.0;
            if l.apex {
                l.deep = l.deep.max(feet);
                if feet < l.deep - 2.0 {
                    // Going up again: it touched down and jumped between two looks.
                    let level = under(l.deep, 0.3 * b).unwrap_or(l.deep);
                    l = Launch { level, speed: self.v0.unwrap_or(0.0), high: feet, deep: feet, apex: false };
                }
            } else {
                l.deep = feet;
            }
            self.launch = Some(l);
            if let Some(g) = self.g {
                // Speed from height: time stamps of frames jitter, heights do not.
                let e = (l.speed * l.speed + 2.0 * g * (feet - l.level)).max(0.0).sqrt();
                vy = if l.apex { e } else { -e };
            } else if let Some((_, y0)) = self.last
                && dt > 0.0
            {
                vy = (cy - y0) / dt;
            }
        }
        self.last = Some((t, cy));

        // The jump being measured.
        if self.press.is_some() {
            if !grounded {
                self.arc.push((t, feet - self.cam));
            } else if !self.arc.is_empty() {
                self.fit_arc();
            } else if let Some((p, _)) = self.press
                && t - p > 0.25
            {
                self.press = None; // the game took no notice of the press
            }
        }
        if grounded && !self.was_grounded {
            self.arc.clear();
        }
        self.was_grounded = grounded;

        let mut want = false;
        let mut note = String::new();
        if self.g.is_none() {
            // One jump with nothing around, to measure the jump and the lag.
            let clear = map.cols.iter().skip((px + b) as usize).take((7.0 * b) as usize).all(|c| c.iter().all(|r| r.solid || (r.bot as f64) < feet - 4.0 * b));
            if grounded && self.press.is_none() && clear && t - began > 0.1 {
                want = true;
            } else if self.down && t - self.down_at < 0.1 {
                want = true;
            }
        } else if let Some(ph) = self.physics() {
            let mut sim = Sim::new(&map, ph, b, px, self.cfg.forgive);
            for d in &self.deaths {
                let rel = d - self.travelled;
                sim.avoid.push(((rel - 0.25 * b) as i64, (rel + 0.25 * b) as i64));
            }
            let (when, lives, land) = sim.plan_from(feet, vy, grounded);
            if let Some(w) = when {
                want = w <= self.lag + 0.5 * self.look_dt;
                // A jump wanted right on landing: hold the key from well
                // before, so a look that comes late cannot miss it.
                if let Some(l) = land {
                    want |= w - l <= 0.03 && w <= 0.25;
                }
            }
            if self.trace {
                note = format!("plan={:?} lives={}/{}", when.map(|w| (w * 1e3).round()), lives, sim.n_max);
            }
        }
        // A press too short may fall between two frames of the game.
        if self.down && !want && t - self.down_at < 0.045 {
            want = true;
        }
        if want && !self.down {
            self.down = true;
            self.down_at = t;
            out.push(Act::Down);
            if grounded || self.press.is_none() {
                self.press = Some((t, feet - self.cam));
                self.arc.clear();
            }
            self.stats.jumps += 1;
            self.last_jump_at = self.travelled;
        } else if !want && self.down {
            self.down = false;
            out.push(Act::Up);
        }
        if self.trace {
            eprintln!("t={t:.3} feet={feet:.1} vy={vy:.0} {} v={:.0} key={} {note} blob={:?}", if grounded { "G" } else { "A" }, self.v.unwrap_or(0.0), self.down as u8, map.blob);
        }
        self.stats.lag_ms = self.lag * 1e3;
        self.stats.speed = self.v.unwrap_or(0.0) / b;
        self.stats.gravity = self.g.unwrap_or(0.0) / b;
        self.stats.takeoff = self.v0.unwrap_or(0.0) / b;
        out
    }
}

/// The colour that sets the player apart: the most common one among the
/// pixels of its middle that stand out from the backdrop.
fn player_colour(f: &Frame, bx: (usize, usize, usize, usize)) -> [i32; 3] {
    let (x, y, w, h) = bx;
    let mut bg = [0u32; 64];
    for yy in (0..f.h).step_by(4) {
        for xx in (0..f.w).step_by(8) {
            bg[(luma(&f.data[(yy * f.w + xx) * 4..]) >> 2) as usize] += 1;
        }
    }
    let back = bg.iter().enumerate().max_by_key(|b| b.1).map_or(0, |b| b.0 as i32 * 4 + 2);
    let mut bins: HashMap<(i32, i32, i32), (i64, [i64; 3])> = HashMap::new();
    for yy in y + h * 15 / 100..(y + h * 85 / 100).min(f.h) {
        for xx in x + w * 15 / 100..(x + w * 85 / 100).min(f.w) {
            let p = &f.data[(yy * f.w + xx) * 4..];
            if luma(p) - back > 40 {
                let e = bins.entry((p[0] as i32 / 40, p[1] as i32 / 40, p[2] as i32 / 40)).or_default();
                e.0 += 1;
                for c in 0..3 {
                    e.1[c] += p[c] as i64;
                }
            }
        }
    }
    let (n, sum) = bins.values().max_by_key(|v| v.0).copied().unwrap_or((1, [0; 3]));
    [(sum[0] / n.max(1)) as i32, (sum[1] / n.max(1)) as i32, (sum[2] / n.max(1)) as i32]
}

/// The ink the ground line is drawn in: the brightest row near the feet.
fn ground_ink(f: &Frame, bx: (usize, usize, usize, usize)) -> [i32; 3] {
    let (x, y, w, h) = bx;
    let (a, z) = ((x + 2 * w).min(f.w), (x + 6 * w).min(f.w));
    let mut best = (0i64, [255, 255, 255]);
    for yy in (y + h * 3 / 4)..(y + h * 3 / 2).min(f.h) {
        let (mut l, mut s, mut n) = (0i64, [0i64; 3], 0i64);
        for xx in (a..z).step_by(2) {
            let p = &f.data[(yy * f.w + xx) * 4..];
            l += luma(p) as i64;
            n += 1;
            for c in 0..3 {
                s[c] += p[c] as i64;
            }
        }
        if n > 0 && l / n > best.0 {
            best = (l / n, [(s[0] / n) as i32, (s[1] / n) as i32, (s[2] / n) as i32]);
        }
    }
    best.1
}

/// An eye for a frame of `strip`, given the standing player's box in pixels
/// of that frame.
pub fn make_eye(f: &Frame, bx: (usize, usize, usize, usize)) -> Eye {
    let q = ((bx.3 as f64 / 26.0).round() as usize).max(1);
    let b = bx.3 as f64 / q as f64;
    Eye { q, b, px: (bx.0 as f64 + bx.2 as f64 / 2.0) / q as f64, pcol: player_colour(f, bx), ink: ground_ink(f, bx), half: b / 2.0, n0: 0.0, last_cy: None }
}

/// Play: find the player, then look and press until it is gone, for
/// `cfg.games` attempts (the game starts over by itself). `area` is where
/// the game is, in points.
pub fn run(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool) -> Result<Vec<GameStats>> {
    let begin = host.now();
    let (eye, strip) = loop {
        // The player stands on the ground line, in one place, for a few looks.
        let mut looks: Vec<Vec<(usize, usize, usize, usize)>> = Vec::new();
        let mut found: Option<Rect> = None;
        while host.now() - begin < 10.0 {
            // Stopped while still looking for the player: no key after that.
            if cancel() {
                return Ok(vec![GameStats { ended: "stopped".into(), ..Default::default() }]);
            }
            let f = host.grab(area)?;
            let k = f.w as f64 / area.2.max(1.0);
            looks.push(standing(&f).into_iter().filter(|p| p.3 * 40 >= f.h).collect());
            let n = looks.len();
            if n >= 3 {
                let near = |p: &(usize, usize, usize, usize), l: &(usize, usize, usize, usize)| p.0.abs_diff(l.0) <= 2 && p.1.abs_diff(l.1) <= (p.3 / 8).max(2) && p.3.abs_diff(l.3) <= (p.3 / 8).max(2);
                if let Some(p) = looks[n - 1].iter().find(|p| looks[n - 3..n - 1].iter().all(|l| l.iter().any(|q| near(p, q)))) {
                    // Its outline reads a few pixels short when it glows less:
                    // the tallest of the looks is its size, and it is square.
                    let tall = looks[n - 3..].iter().flat_map(|l| l.iter().filter(|q| near(p, q))).map(|q| q.3.max(q.2)).max().unwrap_or(p.3) as f64;
                    let (cx, feet) = (p.0 as f64 + p.2 as f64 / 2.0, (p.1 + p.3) as f64);
                    found = Some((area.0 + (cx - tall / 2.0) / k, area.1 + (feet - tall) / k, tall / k, tall / k));
                    break;
                }
            }
            host.sleep(0.03);
        }
        let Some((px, py, pw, ph)) = found else {
            bail!("no player found: the game must be visible, with the player standing on its ground line");
        };
        // Watch from a little behind the player to the right edge, the whole
        // height: when the way climbs, the view follows and the ground sinks.
        let sx = (px - 1.5 * pw).max(area.0);
        let strip = (sx, area.1, area.0 + area.2 - sx, area.3);
        let f = host.grab(strip)?;
        let k = f.w as f64 / strip.2.max(1.0);
        let bx = (((px - sx) * k) as usize, ((py - area.1) * k) as usize, (pw * k) as usize, (ph * k) as usize);
        let mut eye = make_eye(&f, bx);
        // It must be found again by its colour, in one piece: what stood
        // there may have been a piece of the last attempt's wreck.
        let mut ok = true;
        let (mut cx, mut cells) = (0.0, 0usize);
        for _ in 0..3 {
            let f = host.grab(strip)?;
            let m = eye.look(&f);
            ok &= m.whole;
            cx = m.player.map_or(0.0, |p| p.0);
            cells = m.blob.0;
        }
        if ok {
            // Its colour says where it is, better than its outline did.
            eye.px = cx;
            eye.n0 = cells as f64;
            break (eye, strip);
        }
        host.sleep(0.1);
    };
    let mut brain = Brain::new(eye, cfg);
    if brain.trace {
        eprintln!("strip={strip:?} eye={:?}", brain.eye);
    }
    let dump = std::env::var_os("OXIDIVE_PLAT_DUMP").map(std::path::PathBuf::from);
    // The last pictures before each game over, for a look afterwards.
    let shots = std::env::var_os("OXIDIVE_PLAT_FRAMES").map(std::path::PathBuf::from);
    let mut kept: VecDeque<(f64, Frame)> = VecDeque::new();
    let mut games = Vec::new();
    // A game that ends at once (joined mid-attempt, or the first jump came
    // before the speed was known) is not counted: up to 3 more tries.
    let mut short = 0;
    'games: for n in 0..cfg.games.max(1) + 3 {
        if games.len() - short >= cfg.games.max(1) {
            break;
        }
        if n > 0 {
            brain.restart();
            // Wait for the player to stand again.
            let mut seen = 0;
            loop {
                if host.now() - begin > cfg.max_secs || cancel() {
                    break 'games;
                }
                let f = host.grab(strip)?;
                seen = if brain.eye.look(&f).whole { seen + 1 } else { 0 };
                if seen >= 3 {
                    break;
                }
            }
        }
        let t0 = host.now();
        if brain.trace {
            eprintln!("== game {n} at {t0:.3}");
        }
        let mut ended = "time up";
        let mut held = false;
        'game: loop {
            if host.now() - begin > cfg.max_secs {
                break;
            }
            if cancel() {
                ended = "stopped";
                break;
            }
            let before = host.now();
            let f = host.grab(strip)?;
            let t = host.now();
            let acts = brain.step(&f, t);
            if brain.trace && host.now() - before > 0.06 {
                eprintln!("slow look: grab {:.0} ms, think {:.0} ms", (t - before) * 1e3, (host.now() - t) * 1e3);
            }
            if shots.is_some() && brain.stats.looks % 3 == 0 {
                kept.push_back((t - t0, f));
                while kept.len() > 30 {
                    kept.pop_front();
                }
            }
            for a in acts {
                match a {
                    Act::Down => {
                        host.key_down(&cfg.key)?;
                        held = true;
                    }
                    Act::Up => {
                        host.key_up(&cfg.key)?;
                        held = false;
                    }
                    Act::Over => {
                        ended = "game over";
                        break 'game;
                    }
                }
            }
        }
        if held {
            host.key_up(&cfg.key)?;
        }
        if let Some(dir) = &shots {
            let _ = std::fs::create_dir_all(dir);
            for (i, (t, f)) in kept.drain(..).enumerate() {
                let _ = image::save_buffer(dir.join(format!("g{n}_{i:02}_{t:.3}.png")), &f.data, f.w as u32, f.h as u32, image::ColorType::Rgba8);
            }
        }
        if let Some(dir) = &dump {
            let _ = std::fs::create_dir_all(dir);
            for (i, (t, w, h, px)) in brain.maps.iter().enumerate() {
                let mut data = format!("P5\n{w} {h}\n255\n").into_bytes();
                data.extend_from_slice(px);
                let _ = std::fs::write(dir.join(format!("g{n}_{i:03}_{:.3}.pgm", t - t0)), data);
            }
        }
        let mut s = brain.stats.clone();
        s.secs = host.now() - t0 - if ended == "game over" { 0.2 } else { 0.0 };
        s.look_ms = (host.now() - t0) * 1e3 / s.looks.max(1) as f64;
        s.ended = ended.into();
        let quick = ended == "game over" && s.secs < 2.5;
        games.push(s);
        if ended != "game over" {
            break;
        }
        if quick && short < 3 {
            short += 1;
        }
    }
    Ok(games)
}

#[cfg(test)]
mod png_probe {
    use super::*;

    /// `OXIDIVE_PNG=shot.png OXIDIVE_BOX=x,y,w,h cargo test -p oxidive-core platformer::png_probe -- --nocapture`:
    /// the map of a saved picture, written beside it as `.map.pgm`. The box is
    /// the standing player in a first picture `OXIDIVE_PNG0` (default: the same).
    #[test]
    fn map_of_a_saved_picture() {
        let Some(p) = std::env::var_os("OXIDIVE_PNG") else { return };
        let load = |p: &std::ffi::OsStr| {
            let im = image::open(p).unwrap().to_rgba8();
            Frame { w: im.width() as usize, h: im.height() as usize, data: im.into_raw(), bgra: false }
        };
        let f0 = load(&std::env::var_os("OXIDIVE_PNG0").unwrap_or(p.clone()));
        let bx = match std::env::var("OXIDIVE_BOX") {
            Ok(s) => {
                let v: Vec<usize> = s.split(',').filter_map(|x| x.parse().ok()).collect();
                (v[0], v[1], v[2], v[3])
            }
            Err(_) => crate::runner::locate(&f0).expect("no player"),
        };
        let mut eye = make_eye(&f0, bx);
        println!("box {bx:?} eye {eye:?}");
        for p in std::env::split_paths(&p) {
            let f = load(p.as_os_str());
            let t = std::time::Instant::now();
            let map = eye.look(&f);
            println!("{}: {}x{} player {:?} in {:?}", p.display(), map.w, map.h, map.player, t.elapsed());
            let mut data = format!("P5\n{} {}\n255\n", map.w, map.h).into_bytes();
            data.extend_from_slice(&map.render());
            std::fs::write(p.with_extension("map.pgm"), data).unwrap();
            if let Ok(c) = std::env::var("OXIDIVE_COLS") {
                let v: Vec<usize> = c.split(',').filter_map(|x| x.parse().ok()).collect();
                for x in v[0]..v[1] {
                    println!("  col {x}: {:?}", map.cols[x].iter().map(|r| (r.top, r.bot, r.solid as u8)).collect::<Vec<_>>());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str) -> Frame {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/gd").join(name);
        let im = image::open(p).unwrap().to_rgba8();
        Frame { w: im.width() as usize, h: im.height() as usize, data: im.into_raw(), bgra: false }
    }

    /// Two saved pictures of a real game: the player standing at the start,
    /// and two spikes, a block, a pit of thorns, and pillars two and three
    /// blocks high, with lamps on antennas and crystals in the pit.
    #[test]
    fn tells_blocks_from_spikes_and_pits_in_a_saved_picture() {
        let bx = (154, 434, 94, 96);
        let mut eye = make_eye(&load("start.png"), bx);
        let start = eye.look(&load("start.png"));
        assert!(start.whole, "the player is found by its colour: {:?}", start.blob);
        let ground = start.cols[(eye.px + 3.0 * eye.b) as usize].iter().rev().find(|r| r.solid).expect("ground ahead").top;
        let map = eye.look(&load("pillars.png"));
        let b = eye.b;
        if std::env::var_os("OXIDIVE_SHOW").is_some() {
            println!("ground {ground} eye {eye:?}");
            for x in (0..map.w).step_by(6) {
                println!("{x}: {:?}", map.cols[x]);
            }
        }
        // What stands in a column, above the ground line: its top and whether it is solid.
        let at = |x: usize| map.cols[x].iter().find(|r| r.bot >= ground).map(|r| (ground - r.top, r.solid));
        // Walking along: hazard (spikes), a solid one block up, hazard (pit),
        // a solid two blocks up, hazard (pit). The third pillar is still
        // fading in at the edge, where nothing is trusted.
        let mut seen: Vec<(bool, f64)> = Vec::new();
        for x in (eye.px + b) as usize..map.w - (1.5 * b) as usize {
            let Some((up, solid)) = at(x) else { continue };
            let kind = (solid, if solid { (up as f64 / b).round() } else { -1.0 });
            if up <= 2 && solid {
                continue; // bare ground
            }
            if seen.last() != Some(&kind) {
                seen.push(kind);
            }
        }
        assert_eq!(seen, vec![(false, -1.0), (true, 1.0), (false, -1.0), (true, 2.0), (false, -1.0)], "spikes, block, pit, pillar, pit");
    }

    /// A small platform runner drawn in memory in the manner of the real
    /// one: a backdrop that darkens upward, a white ground line, blocks as
    /// white outlines with a dark fill, spikes as outlined triangles, pits of
    /// black thorns, a green player. Hazards kill in a box much smaller than
    /// what is drawn; keys land two frames late; pictures are one frame old.
    struct Game {
        t: f64,
        x: f64,
        y: f64,
        vy: f64,
        ground: bool,
        key: bool,
        keys: Vec<(f64, bool)>,
        dead: Option<f64>,
        old: Option<Frame>,
        solids: Vec<(f64, f64, f64, f64)>,
        spikes: Vec<(f64, f64)>,
        pits: Vec<(f64, f64)>,
        jumps: usize,
    }

    const U: f64 = 48.0;
    const W: usize = 1100;
    const H: usize = 480;
    const GY: f64 = 400.0;
    const PX: f64 = 300.0;
    const DT: f64 = 1.0 / 60.0;

    impl Game {
        fn level() -> Self {
            let mut g = Self { t: 0.0, x: 0.0, y: 0.0, vy: 0.0, ground: true, key: false, keys: Vec::new(), dead: None, old: None, solids: Vec::new(), spikes: Vec::new(), pits: Vec::new(), jumps: 0 };
            g.spikes.extend([(17.0, 0.0), (32.0, 0.0), (33.0, 0.0), (48.0, 0.0), (49.0, 0.0)]);
            g.solids.extend([(50.0, 0.0, 1.0, 1.0), (54.0, 0.0, 1.0, 2.0), (58.0, 0.0, 1.0, 3.0)]);
            g.pits.push((51.0, 58.0));
            g.spikes.extend([(79.0, 0.0), (80.0, 0.0)]);
            g.solids.extend([(86.0, 0.0, 8.0, 1.0), (97.0, 0.0, 11.0, 1.0)]);
            g.pits.push((94.0, 97.0));
            g.spikes.push((102.0, 1.0));
            g
        }
        fn tick(&mut self) {
            for _ in 0..2 {
                let dt = DT / 2.0;
                self.t += dt;
                let due: Vec<bool> = self.keys.iter().filter(|k| k.0 <= self.t).map(|k| k.1).collect();
                self.keys.retain(|k| k.0 > self.t);
                if let Some(k) = due.last() {
                    self.key = *k;
                }
                if self.dead.is_some() {
                    continue;
                }
                self.x += 10.386 * dt;
                let was = self.y;
                if self.ground && self.key {
                    self.vy = 19.9;
                    self.ground = false;
                    self.jumps += 1;
                }
                if !self.ground {
                    self.y += self.vy * dt - 0.5 * 93.2 * dt * dt;
                    self.vy -= 93.2 * dt;
                }
                // The player's centre is at x, its feet at y.
                let mut floor: Option<f64> = if self.y <= 0.0 { Some(0.0) } else { None };
                for &(sx, sy, sw, sh) in &self.solids {
                    let top = sy + sh;
                    if self.x + 0.42 <= sx || self.x - 0.42 >= sx + sw || self.y >= top || self.y + 1.0 <= sy {
                        continue;
                    }
                    if self.vy <= 0.0 && was >= top - 0.34 {
                        floor = Some(floor.map_or(top, |f| f.max(top)));
                    } else if self.x + 0.15 > sx && self.x - 0.15 < sx + sw && self.y + 0.65 > sy && self.y + 0.35 < top {
                        self.dead = Some(self.x);
                    }
                }
                match floor {
                    Some(f) if self.vy <= 0.0 => (self.y, self.vy, self.ground) = (f, 0.0, true),
                    _ => self.ground = false,
                }
                let hit = |cx: f64, cy: f64, w: f64, h: f64| (self.x - cx).abs() < 0.5 + w / 2.0 && (self.y + 0.5 - cy).abs() < 0.5 + h / 2.0;
                if self.spikes.iter().any(|s| hit(s.0 + 0.5, s.1 + 0.5, 0.2, 0.4)) || self.pits.iter().any(|p| (p.0 as usize..p.1 as usize).any(|b| !self.solids.iter().any(|s| s.0 as usize == b && s.1 == 0.0) && hit(b as f64 + 0.5, 0.18, 0.3, 0.36))) {
                    self.dead = Some(self.x);
                }
            }
        }
        fn draw(&self) -> Frame {
            let mut data = vec![0u8; W * H * 4];
            for y in 0..H {
                let c = [22u8, 20, (70 + y * 90 / H) as u8, 255];
                for x in 0..W {
                    data[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&c);
                }
            }
            let mut put = |x: f64, y: f64, c: [u8; 3]| {
                if x >= 0.0 && y >= 0.0 && (x as usize) < W && (y as usize) < H {
                    let i = (y as usize * W + x as usize) * 4;
                    data[i..i + 3].copy_from_slice(&c);
                }
            };
            let (white, black) = ([240u8, 246, 255], [2u8, 2, 6]);
            let sx = |wx: f64| PX + (wx - self.x) * U;
            for x in 0..W {
                for d in 0..3 {
                    put(x as f64, GY + d as f64, white);
                }
            }
            for &(a, z) in &self.pits {
                for x in sx(a) as i64..sx(z) as i64 {
                    let tooth = 8.0 + (x.rem_euclid(10) as f64 - 5.0).abs() * 2.4;
                    for d in 0..tooth as i64 {
                        put(x as f64, GY - 1.0 - d as f64, black);
                    }
                    // A crystal now and then: bright, coloured, harmless.
                    if x.rem_euclid(97) < 9 {
                        for d in 10..40 {
                            put(x as f64, GY - d as f64, [60, 250, 200]);
                        }
                    }
                }
            }
            for &(bx, by, bw, bh) in &self.solids {
                let (x0, x1, y0, y1) = (sx(bx) as i64, sx(bx + bw) as i64, (GY - (by + bh) * U) as i64, (GY - by * U) as i64);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let edge = x - x0 < 3 || x1 - x <= 3 || y - y0 < 3 || (y1 - y <= 3 && by > 0.0);
                        put(x as f64, y as f64, if edge { white } else { black });
                    }
                }
                // A lamp on a thin antenna.
                let mx = (x0 + x1) / 2;
                for d in 0..30 {
                    put(mx as f64, (y0 - d) as f64, black);
                }
                for dy in -5i64..=5 {
                    for dx in -5i64..=5 {
                        if dx * dx + dy * dy <= 25 {
                            put((mx + dx) as f64, (y0 - 36 + dy) as f64, [60, 250, 200]);
                        }
                    }
                }
            }
            for &(px, py) in &self.spikes {
                let (x0, base) = (sx(px), GY - py * U);
                for r in 0..U as i64 {
                    let half = (r as f64 + 1.0) / 2.0;
                    for x in (x0 + U / 2.0 - half) as i64..=(x0 + U / 2.0 + half) as i64 {
                        let edge = (x as f64 - (x0 + U / 2.0 - half)) < 3.0 || ((x0 + U / 2.0 + half) - x as f64) < 3.0 || r >= U as i64 - 3;
                        put(x as f64, base - U + r as f64, if edge { white } else { black });
                    }
                }
            }
            if self.dead.is_none() {
                let (x0, y0) = (PX - U / 2.0, GY - self.y * U - U);
                for y in 0..U as i64 {
                    for x in 0..U as i64 {
                        let edge = x < 3 || y < 3 || x >= U as i64 - 3 || y >= U as i64 - 3;
                        put(x0 + x as f64, y0 + y as f64, if edge { [190, 255, 170] } else { [116, 250, 75] });
                    }
                }
            }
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
        fn tap(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
        fn key_down(&mut self, _: &str) -> Result<()> {
            self.keys.push((self.t + 2.0 * DT, true));
            Ok(())
        }
        fn key_up(&mut self, _: &str) -> Result<()> {
            self.keys.push((self.t + 2.0 * DT, false));
            Ok(())
        }
        fn now(&mut self) -> f64 {
            self.t
        }
        fn sleep(&mut self, secs: f64) {
            for _ in 0..(secs / DT) as usize {
                self.tick();
            }
        }
    }

    #[test]
    fn plays_a_drawn_level_of_spikes_blocks_pits_and_pillars() {
        let mut g = Game::level();
        let cfg = Config { max_secs: 10.6, ..Default::default() };
        let s = run(&mut g, &cfg, (0.0, 0.0, W as f64, H as f64), &|| false).unwrap().remove(0);
        assert_eq!(g.dead, None, "died at block {:?} after {} jumps: {s:?}", g.dead, g.jumps);
        assert!(g.x > 108.0, "reached block {:.1}", g.x);
        // It measured the game from the screen: 10.386 blocks/s, 93.2 blocks/s2, 19.9 blocks/s.
        assert!((9.9..10.9).contains(&s.speed) && (85.0..101.0).contains(&s.gravity) && (18.9..20.9).contains(&s.takeoff), "{s:?}");
    }

    /// The planner alone, on a map written by hand: a floor, then a pit with
    /// one pillar to land on, then floor again.
    #[test]
    fn plans_a_landing_on_a_pillar() {
        let b = 24.0;
        let (w, h, floor) = (480usize, 200usize, 180i32);
        let mut cols: Vec<Vec<Run>> = (0..w).map(|_| vec![Run { top: floor, bot: floor + 3, solid: true }]).collect();
        for (x, col) in cols.iter_mut().enumerate() {
            if (150..246).contains(&x) {
                *col = vec![Run { top: floor - 8, bot: floor + 3, solid: false }];
            }
            if (190..214).contains(&x) {
                *col = vec![Run { top: floor - 24, bot: floor + 3, solid: true }];
            }
        }
        let map = Map { w, h, cols, player: None, whole: true, blob: (0, 0.0, 0.0, 0.0) };
        let ph = Physics { v: 10.4 * b, g: 93.0 * b, v0: 19.9 * b };
        let mut sim = Sim::new(&map, ph, b, 40.0, 0.12);
        let (when, lives) = sim.plan(floor as f64, 0.0, true);
        assert_eq!(lives, sim.n_max, "a way through exists");
        // The pit starts 110 cells ahead (0.44 s); a jump of 3.8 blocks must
        // start within reach of the pillar 150 cells ahead.
        let at = when.expect("a jump is needed");
        assert!((0.15..0.42).contains(&at), "take-off in {at:.3} s");
        // With no pillar there is no way, and it says so.
        let mut cols2 = map.cols.clone();
        for col in cols2.iter_mut().take(214).skip(190) {
            *col = vec![Run { top: floor - 8, bot: floor + 3, solid: false }];
        }
        let map2 = Map { w, h, cols: cols2, player: None, whole: true, blob: (0, 0.0, 0.0, 0.0) };
        let mut sim2 = Sim::new(&map2, ph, b, 40.0, 0.12);
        assert!(sim2.plan(floor as f64, 0.0, true).1 < sim2.n_max);
    }
}
