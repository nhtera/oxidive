//! A reflex for fly-through-the-gap games: the player falls, a key lifts it,
//! and walls with a gap come at it. Like `runner.rs`, nothing is assumed
//! about the game's numbers: the loop finds the player as the thing that
//! moves right after the start key, takes the colour around it as the sky,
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

fn at(f: &Frame, x: usize, y: usize) -> &[u8] {
    &f.data[(y * f.w + x) * 4..]
}

/// What the first two pictures after the start show: the player's box, the
/// sky's colour and the box of the playing field, all in pixels.
pub struct Scene {
    pub player: (usize, usize, usize, usize),
    pub sky: [u8; 3],
    pub field: (usize, usize, usize, usize),
}

/// Find the player as what moved between two pictures taken a moment apart,
/// right after the start (nothing else moves yet).
pub fn locate(a: &Frame, b: &Frame) -> Option<Scene> {
    if a.w != b.w || a.h != b.h || a.w < 40 || a.h < 40 {
        return None;
    }
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for y in (0..a.h).step_by(2) {
        for x in (0..a.w).step_by(2) {
            let (p, q) = (at(a, x, y), at(b, x, y));
            if far(p, [q[0], q[1], q[2]]) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    if x0 == usize::MAX || x1 - x0 < 4 || y1 - y0 < 4 || x1 - x0 > a.w / 4 || y1 - y0 > a.h / 2 {
        return None;
    }
    // The sky is what surrounds the place where it moved.
    let mut ring: Vec<[u8; 3]> = Vec::new();
    let (rx0, ry0, rx1, ry1) = (x0.saturating_sub(4), y0.saturating_sub(4), (x1 + 4).min(b.w - 1), (y1 + 4).min(b.h - 1));
    for x in (rx0..=rx1).step_by(2) {
        for y in [ry0, ry1] {
            let p = at(b, x, y);
            ring.push([p[0], p[1], p[2]]);
        }
    }
    for y in (ry0..=ry1).step_by(2) {
        for x in [rx0, rx1] {
            let p = at(b, x, y);
            ring.push([p[0], p[1], p[2]]);
        }
    }
    let mut sky = [0u8; 3];
    for (c, s) in sky.iter_mut().enumerate() {
        let mut v: Vec<u8> = ring.iter().map(|p| p[c]).collect();
        v.sort_unstable();
        *s = v[v.len() / 2];
    }
    // The player in the second picture: what is not sky where it moved.
    let (mut px0, mut py0, mut px1, mut py1) = (usize::MAX, usize::MAX, 0, 0);
    for y in y0.saturating_sub(2)..=(y1 + 2).min(b.h - 1) {
        for x in x0.saturating_sub(2)..=(x1 + 2).min(b.w - 1) {
            if far(at(b, x, y), sky) {
                (px0, py0, px1, py1) = (px0.min(x), py0.min(y), px1.max(x), py1.max(y));
            }
        }
    }
    if px0 == usize::MAX || px1 - px0 < 4 || py1 - py0 < 4 {
        return None;
    }
    // The field: sky in every direction from the player, to its edges.
    let walk = |mut x: i64, mut y: i64, dx: i64, dy: i64| -> usize {
        let mut miss = 0;
        let mut last = (x, y);
        loop {
            x += dx;
            y += dy;
            if x < 0 || y < 0 || x >= b.w as i64 || y >= b.h as i64 {
                break;
            }
            if far(at(b, x as usize, y as usize), sky) {
                miss += 1;
                if miss > 3 {
                    break;
                }
            } else {
                miss = 0;
                last = (x, y);
            }
        }
        if dx != 0 { last.0 as usize } else { last.1 as usize }
    };
    let (cx, cy) = (((px0 + px1) / 2) as i64, ((py0 + py1) / 2) as i64);
    let top = walk(cx, py0 as i64 - 1, 0, -1);
    let bottom = walk(cx, py1 as i64 + 1, 0, 1);
    let left = walk(px0 as i64 - 1, cy, -1, 0);
    let right = walk(px1 as i64 + 1, cy, 1, 0);
    if bottom <= top + 3 * (py1 - py0) || right <= px1 + 3 * (px1 - px0) {
        return None;
    }
    Some(Scene { player: (px0, py0, px1 - px0 + 1, py1 - py0 + 1), sky, field: (left, top, right - left + 1, bottom - top + 1) })
}

/// The pure part: pictures of the field (from just behind the player to its
/// right edge, full height) in, presses out.
pub struct Pilot {
    px0: usize,
    px1: usize,
    ph: f64,
    sky: [u8; 3],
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
    /// The look in which the last press showed: its rise, the speed before it, its length and its time.
    turn: Option<(f64, f64, f64, f64)>,
    gap: Option<(f64, f64)>,
    gate_rear: f64,
    /// How fast walls come, pixels a second.
    wall_v: f64,
    lost_since: f64,
    last_hash: u64,
    still_since: f64,
    pub stats: GameStats,
    trace: bool,
}

pub enum Do {
    Press,
    Over,
}

impl Pilot {
    /// `player` is its box in pixels of the strip, `vy` its speed if known.
    pub fn new(player: (f64, f64, f64, f64), sky: [u8; 3], cfg: &Config, t: f64) -> Self {
        Self {
            px0: player.0 as usize,
            px1: (player.0 + player.2) as usize,
            ph: player.3,
            sky,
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
            turn: None,
            gap: None,
            gate_rear: 0.0,
            wall_v: 0.0,
            lost_since: f64::NAN,
            last_hash: 0,
            still_since: f64::NAN,
            stats: GameStats::default(),
            trace: std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some(),
        }
    }

    /// Runs of not-sky pixels down one column: (start, end) rows.
    fn runs(&self, f: &Frame, x: usize) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut start = None;
        for y in 0..f.h {
            let solid = far(at(f, x, y), self.sky);
            match (solid, start) {
                (true, None) => start = Some(y),
                (false, Some(s)) => {
                    out.push((s, y));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            out.push((s, f.h));
        }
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

        // The player: the run in its own columns that touches neither edge
        // (those are walls) and is about its height, nearest where it was.
        let cx = (self.px0 + self.px1) / 2;
        let guess = self.y + self.vy * dt;
        let me = self
            .runs(f, cx.min(f.w - 1))
            .into_iter()
            .filter(|r| r.0 > 0 && r.1 < f.h && ((r.1 - r.0) as f64) < 1.6 * self.ph && ((r.1 - r.0) as f64) > 0.4 * self.ph)
            .min_by(|a, b| (a.0 as f64 - guess).abs().total_cmp(&(b.0 as f64 - guess).abs()));
        match me {
            Some(r) => {
                let y = r.0 as f64;
                if dt > 0.0 && hash_changed {
                    let v = (y - self.y) / dt;
                    if !self.press_seen && t > self.last_press && v < self.vy - 0.3 * self.vj.max(self.ph) && v < 0.0 {
                        // The press shows: the player turned upward during
                        // this look. The next look tells when exactly.
                        self.press_seen = true;
                        self.turn = Some((y - self.y, self.vy, dt, t));
                        self.since_press.clear();
                    } else if self.press_seen {
                        // Looks that lie wholly after the press.
                        let tm = t - dt / 2.0;
                        self.since_press.push((tm, v));
                        if let Some((dy, v_before, dt0, t_seen)) = self.turn.take() {
                            // The look that held the turn was part fall, part
                            // rise. With the clean speeds on both sides, the
                            // moment of the turn inside it (tau) follows, and
                            // from it the key lag and the lift's speed, both
                            // finer than one look.
                            let den = v_before - v + 1.5 * self.g * dt0;
                            let tau = if den.abs() > 1.0 { ((dy - v * dt0 + self.g * dt0 * dt0) / den).clamp(0.0, dt0) } else { dt0 / 2.0 };
                            self.lags.push((t_seen - dt0 + tau - self.last_press).clamp(0.005, 0.25));
                            self.lag = median(&self.lags, 9);
                            let vj = -v + self.g * (dt0 - tau + dt / 2.0);
                            if vj > self.ph {
                                self.vjs.push(vj);
                                self.vj = median(&self.vjs, 9);
                            }
                        } else {
                            // Fall speed grows evenly between presses: gravity.
                            let (t0, v0) = self.since_press[0];
                            if tm - t0 >= 0.06 {
                                let g = (v - v0) / (tm - t0);
                                if g > 2.0 * self.ph {
                                    self.gs.push(g);
                                    self.g = median(&self.gs, 15);
                                }
                            }
                        }
                    }
                    self.vy = v;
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

        // Walls: columns that are mostly not sky. The gates that matter are
        // the first two whose rear is not yet behind the player.
        let step = ((self.ph / 8.0) as usize).max(1);
        let solid = |x: usize| (0..f.h).step_by(step).filter(|&y| far(at(f, x, y), self.sky)).count() as f64 * step as f64 / h > 0.3;
        let mut gates: Vec<(f64, f64, f64, f64)> = Vec::new();
        let mut x = 0;
        while x < f.w && gates.len() < 2 {
            if solid(x) {
                let s = x;
                while x < f.w && solid(x) {
                    x += step;
                }
                let e = x.min(f.w);
                if e > self.px0 {
                    // Its gap: between the wall hanging from the top and the
                    // wall standing on the bottom, read in a column the
                    // player is not in.
                    let mid = (s + e) / 2;
                    let col = if mid + 2 >= self.px0 && mid <= self.px1 + 2 { if e > self.px1 + 4 { (self.px1 + 3).max(s) } else { s.max(1).min(self.px0.saturating_sub(3)) } } else { mid };
                    let runs = self.runs(f, col.min(f.w - 1));
                    let top = runs.first().filter(|r| r.0 == 0).map_or(0.0, |r| r.1 as f64);
                    let bottom = runs.last().filter(|r| r.1 == f.h).map_or(h, |r| r.0 as f64);
                    if bottom - top > 1.3 * self.ph {
                        gates.push((s as f64, e as f64, top, bottom));
                    }
                }
            }
            x += step;
        }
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
            None => aim(0.25 * h, 0.75 * h),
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
                        let clear = ((rear - self.px0 as f64) / self.wall_v).max(0.0);
                        let fall = self.y + self.ph + self.vy * clear + 0.5 * self.g * clear * clear;
                        if fall < bottom - 0.15 * self.ph {
                            low = aim(t2, b2);
                        }
                    }
                }
                low
            }
        };
        low = low.min(h - half - 0.25 * self.ph);
        let waiting = !self.press_seen && t - self.last_press < self.lag + 2.0 * dt.max(0.016) + 0.03;
        let ahead = self.lag + dt / 2.0;
        let yc = self.y + self.ph / 2.0 + self.vy * ahead + 0.5 * self.g * ahead * ahead;
        if !waiting && yc >= low {
            out.push(Do::Press);
            self.stats.presses += 1;
            self.last_press = t;
            self.press_seen = false;
        }
        if self.trace && self.stats.ticks % 4 == 0 {
            eprintln!("t={t:.3} y={:.0} vy={:.0} gap={:?} low={low:.0} lag={:.3} g={:.0} vj={:.0}", self.y, self.vy, self.gap.map(|g| (g.0 as i32, g.1 as i32)), self.lag, self.g, self.vj);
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
    let mut games = Vec::new();
    for n in 0..cfg.games.max(1) {
        if n > 0 {
            host.sleep(1.3);
        }
        let mut scene = None;
        let mut frames = None;
        for _ in 0..3 {
            host.tap(cfg.start_key.as_deref().unwrap_or(&cfg.key))?;
            host.sleep(0.05);
            let a = host.grab(area)?;
            let ta = host.now();
            host.sleep(0.04);
            let b = host.grab(area)?;
            let tb = host.now();
            if let Some(s) = locate(&a, &b) {
                scene = Some(s);
                frames = Some((a.w, tb - ta));
                break;
            }
            host.sleep(0.12);
        }
        let (Some(sc), Some((fw, _))) = (scene, frames) else {
            bail!("no player found: after the start key, exactly one thing must move on a plain background");
        };
        let k = fw as f64 / area.2.max(1.0);
        let (px, py, pw, ph) = sc.player;
        // Watch from just behind the player to the field's right edge.
        let sx = px.saturating_sub(pw / 2).max(sc.field.0);
        let strip_px = (sx, sc.field.1, sc.field.0 + sc.field.2 - sx, sc.field.3);
        let strip = (area.0 + strip_px.0 as f64 / k, area.1 + strip_px.1 as f64 / k, strip_px.2 as f64 / k, strip_px.3 as f64 / k);
        let f = host.grab(strip)?;
        let k2 = f.w as f64 / strip_px.2.max(1) as f64;
        let t0 = host.now();
        let mut pilot = Pilot::new(((px - sx) as f64 * k2, (py - strip_px.1) as f64 * k2, pw as f64 * k2, ph as f64 * k2), sc.sky, cfg, t0);
        if pilot.trace {
            eprintln!("player={:?} field={:?} sky={:?} strip={strip:?} frame={}x{}", sc.player, sc.field, sc.sky, f.w, f.h);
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
                    Do::Press => host.tap(&cfg.key)?,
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
