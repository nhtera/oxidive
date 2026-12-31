//! A reflex for endless runners (Chrome's Dino and its kind). The box rule in
//! `reflex.rs` presses when something reaches a fixed spot, which is too late
//! once the game speeds up. This loop tracks each obstacle instead: it
//! measures how fast the obstacle comes, how wide and tall it is, how long
//! the player's own jump lasts and how late a key press lands, and presses at
//! the moment that carries the player over. Nothing here knows Dino's
//! numbers: all of it is measured on screen, from the player's own size.
//!
//! The method, from the best public Dino bots and the game's own source:
//!   1. Trigger on time to contact, not on distance, so speed does not matter.
//!   2. Jump early inside the safe window, so the landing comes soon after the
//!      obstacle and leaves room for the next one.
//!   3. Fall fast (the down key) once the obstacle is behind, when another one
//!      is already in sight: at top speed a full jump is longer than the gap.
//!   4. Keep tracks alive by dead reckoning when the picture goes blind (the
//!      day/night fade) or the obstacle is under the player.
use anyhow::{Result, bail};

use crate::vision::Frame;

/// A rectangle: x, y, w, h.
pub type Rect = (f64, f64, f64, f64);

/// What the loop needs from the machine, with its own clock so the same loop
/// runs against a real screen or a game stepped frame by frame in a test.
pub trait Host {
    /// A picture of a region given in points.
    fn grab(&mut self, r: Rect) -> Result<Frame>;
    fn tap(&mut self, key: &str) -> Result<()>;
    fn key_down(&mut self, key: &str) -> Result<()>;
    fn key_up(&mut self, key: &str) -> Result<()>;
    /// Seconds since some fixed moment.
    fn now(&mut self) -> f64;
    fn sleep(&mut self, secs: f64);
}

#[derive(Clone, Debug)]
pub struct Config {
    pub jump_key: String,
    /// Falls fast when pressed in the air (Dino: `down`). None = never.
    pub drop_key: Option<String>,
    /// Starts (and restarts) the game. None = the game is already running.
    pub start_key: Option<String>,
    /// The longest an opening scene may last after the start key; the player
    /// is looked for as soon as it stands still.
    pub intro_secs: f64,
    /// Play this many games in a row.
    pub games: usize,
    /// Stop after this long, in total.
    pub max_secs: f64,
    /// First guesses, replaced by what the first jump shows.
    pub lag_secs: f64,
    pub air_secs: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { jump_key: "space".into(), drop_key: None, start_key: None, intro_secs: 2.6, games: 1, max_secs: 300.0, lag_secs: 0.05, air_secs: 0.6 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GameStats {
    pub secs: f64,
    pub jumps: usize,
    pub drops: usize,
    /// Presses the game ignored and the loop repeated.
    pub retries: usize,
    pub ticks: usize,
    pub tick_ms: f64,
    /// Measured: key press to the player leaving the ground on screen.
    pub lag_ms: f64,
    pub air_ms: f64,
    /// Peak of a jump, in player heights.
    pub peak: f64,
    /// Scroll speed at the first and last obstacle, in player widths a second.
    pub speed_first: f64,
    pub speed_last: f64,
    pub obstacles: usize,
    pub ended: String,
}

fn luma(p: &[u8]) -> i32 {
    (p[0] as i32 + 2 * p[1] as i32 + p[2] as i32) / 4
}

/// Most common brightness among the sampled pixels of some rows.
fn background(f: &Frame, x0: usize, x1: usize, y0: usize, y1: usize, q: usize) -> i32 {
    let mut bins = [0u32; 64];
    for y in (y0..y1.min(f.h)).step_by(q) {
        for x in (x0..x1.min(f.w)).step_by(q * 2) {
            bins[(luma(&f.data[(y * f.w + x) * 4..]) >> 2) as usize] += 1;
        }
    }
    let top = bins.iter().enumerate().max_by_key(|b| b.1).map(|b| b.0).unwrap_or(0);
    (top as i32) * 4 + 2
}

/// Find the player in a picture of the game: the largest solid thing standing
/// on a long thin line (the ground). Returns its box in pixels.
pub fn locate(f: &Frame) -> Option<(usize, usize, usize, usize)> {
    standing(f).into_iter().next()
}

/// Everything that could be the player: blobs standing on a long line,
/// biggest first. On a whole window that is also icons on a toolbar's edge.
pub fn standing(f: &Frame) -> Vec<(usize, usize, usize, usize)> {
    let g = (f.w / 700).max(1);
    let (gw, gh) = (f.w / g, f.h / g);
    if gw < 40 || gh < 20 {
        return Vec::new();
    }
    let bg = background(f, 0, f.w, 0, f.h, g);
    let mut m = vec![false; gw * gh];
    for y in 0..gh {
        for x in 0..gw {
            m[y * gw + x] = (luma(&f.data[(y * g * f.w + x * g) * 4..]) - bg).abs() > 60;
        }
    }
    // Long runs are the ground line (or window edges): take them out, and
    // remember where they were.
    let mut line = vec![false; gw * gh];
    for y in 0..gh {
        let mut x = 0;
        while x < gw {
            if !m[y * gw + x] {
                x += 1;
                continue;
            }
            let s = x;
            while x < gw && m[y * gw + x] {
                x += 1;
            }
            if x - s > gw / 5 {
                for i in s..x {
                    line[y * gw + i] = true;
                    m[y * gw + i] = false;
                }
            }
        }
    }
    let mut seen = vec![false; gw * gh];
    let mut all: Vec<(usize, (usize, usize, usize, usize))> = Vec::new();
    for start in 0..gw * gh {
        if !m[start] || seen[start] {
            continue;
        }
        let (mut n, mut x0, mut y0, mut x1, mut y1) = (0usize, usize::MAX, usize::MAX, 0, 0);
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % gw, i / gw);
            n += 1;
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < gw && (ny as usize) < gh {
                    let j = ny as usize * gw + nx as usize;
                    if m[j] && !seen[j] {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
        if w < 8 || h < 8 || w > h * 3 || h > w * 3 {
            continue;
        }
        // It must stand on a line: a ground run at the level of its feet.
        // (The line may break under the player, so look beside it too.)
        let (a, b) = (x0.saturating_sub(w), (x1 + w).min(gw - 1));
        let stands = (y0 + h / 2..(y1 + h / 2 + 2).min(gh)).any(|y| (a..=b).any(|x| line[y * gw + x]));
        if stands {
            all.push((n, (x0, y0, x1, y1)));
        }
    }
    all.sort_by(|a, b| b.0.cmp(&a.0));
    all.truncate(40);
    all.into_iter().map(|(_, (x0, y0, x1, y1))| {
    let mut y1 = y1;
    // The feet reach below the line: follow the player's columns down.
    let h = y1 - y0 + 1;
    let mut gap = 0;
    for y in y1 + 1..(y1 + h / 2 + 2).min(gh) {
        if (x0..=x1).any(|x| m[y * gw + x] || line[y * gw + x]) {
            if (x0..=x1).any(|x| m[y * gw + x]) {
                y1 = y;
            }
            gap = 0;
        } else {
            gap += 1;
            if gap > 2 {
                break;
            }
        }
    }
    (x0 * g, y0 * g, (x1 - x0 + 1) * g, (y1 - y0 + 1) * g)
    }).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// Press the jump key and keep it down: Dino cuts a jump short when the
    /// key comes up early, and a short hop does not clear a tall cactus.
    Jump,
    JumpUp,
    DropDown,
    DropUp,
    /// The picture froze: game over.
    Over,
}

#[derive(Debug, Clone)]
struct Ob {
    front: f64,
    width: f64,
    /// The whole obstacle has been seen (its rear was inside the picture).
    whole: bool,
    /// Its top, in rows of the strip.
    top: f64,
    x0: f64,
    t0: f64,
    v: f64,
    seen: f64,
    jumped: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Player {
    Ground,
    /// A press was sent at `press`; `off` is when the player was seen in the air.
    Air { press: f64, off: Option<f64>, dropped: Option<f64>, hidden: bool },
}

/// The pure part: pictures of the strip in, key presses out.
pub struct Tracker {
    // Geometry, in pixels of the strip.
    px0: f64,
    px1: f64,
    top: f64,
    h: f64,
    w: f64,
    q: usize,
    drop: bool,
    // What has been measured.
    lag: f64,
    air: f64,
    peak: f64,
    lags: Vec<f64>,
    airs: usize,
    v_ground: Option<f64>,
    obs: Vec<Ob>,
    player: Player,
    ready_at: f64,
    /// When to let go of the jump key.
    release_at: Option<f64>,
    /// Until then the player may still look longer than it is (see `step`).
    duck_until: f64,
    calibrated: bool,
    min_top: f64,
    /// How full the lower-body rows are when the player stands.
    low0: f64,
    last_t: f64,
    last_hash: u64,
    still_since: f64,
    /// The band under the ground line: in games whose ground scrolls, its
    /// stopping is the game over (the rest of the picture may keep moving:
    /// an explosion, a pulsing background).
    ground_hash: u64,
    ground_still: f64,
    /// The ground band was seen moving in this game, without a stop, for
    /// half a second (a scrolling ground, not a thing passing by).
    ground_moved: bool,
    ground_moving_since: f64,
    /// The player's own colour, from its first looks: with it the player is
    /// found in its column wherever it is, in the air or on a step.
    pcol: Option<[i32; 3]>,
    /// The row of its feet when it stands (moves when it lands on a step).
    feet0: f64,
    /// Recent feet rows, newest last, to see it come to rest at a new level.
    feet_hist: Vec<(f64, f64)>,
    /// How long the picture had stood still when the game over was seen.
    pub over_wait: f64,
    /// How much of the lower body showed where the player stands, last look.
    low: f64,
    pub stats: GameStats,
    trace: bool,
}

impl Tracker {
    /// `player` is the standing player's box in pixels of the strip.
    pub fn new(player: (f64, f64, f64, f64), cfg: &Config) -> Self {
        let (x, y, w, h) = player;
        Self {
            px0: x,
            px1: x + w,
            top: y,
            h,
            w,
            q: ((h / 47.0).round() as usize).max(1),
            drop: cfg.drop_key.is_some(),
            lag: cfg.lag_secs,
            air: cfg.air_secs,
            peak: 2.0 * h,
            lags: Vec::new(),
            airs: 0,
            v_ground: None,
            obs: Vec::new(),
            player: Player::Ground,
            ready_at: 0.0,
            release_at: None,
            duck_until: 0.0,
            calibrated: false,
            min_top: f64::MAX,
            low0: 0.0,
            last_t: f64::NAN,
            last_hash: 0,
            still_since: f64::NAN,
            ground_hash: 0,
            ground_still: f64::NAN,
            ground_moved: false,
            ground_moving_since: f64::NAN,
            pcol: None,
            feet0: y + h,
            feet_hist: Vec::new(),
            over_wait: 0.45,
            low: 1.0,
            stats: GameStats::default(),
            trace: std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some(),
        }
    }

    /// A new attempt of a game that starts over by itself: forget the
    /// obstacles and the frozen picture, keep what was measured of the jump.
    pub fn restart(&mut self) {
        self.obs.clear();
        self.player = Player::Ground;
        self.ready_at = 0.0;
        self.release_at = None;
        self.duck_until = 0.0;
        self.last_t = f64::NAN;
        self.last_hash = 0;
        self.still_since = f64::NAN;
        self.ground_hash = 0;
        self.ground_still = f64::NAN;
        self.ground_moved = false;
        self.ground_moving_since = f64::NAN;
        self.feet_hist.clear();
        let (lag, air, peak) = (self.stats.lag_ms, self.stats.air_ms, self.stats.peak);
        self.stats = GameStats { lag_ms: lag, air_ms: air, peak, ticks: 4, ..Default::default() };
    }

    /// The player's rows (top, bottom) in this picture, found by its colour
    /// in the middle of its own columns.
    fn player_rows(&self, f: &Frame) -> Option<(f64, f64)> {
        let c = self.pcol?;
        let q = self.q;
        let (c0, c1) = ((self.px0 + 0.05 * self.w) as usize, ((self.px0 + 0.95 * self.w) as usize).min(f.w));
        let ncol = (c0..c1).step_by(q).count().max(1);
        let rows: Vec<usize> = (0..f.h)
            .step_by(q)
            .filter(|&y| {
                let n = (c0..c1).step_by(q).filter(|&x| {
                    let p = &f.data[(y * f.w + x) * 4..];
                    (p[0] as i32 - c[0]).abs() + (p[1] as i32 - c[1]).abs() + (p[2] as i32 - c[2]).abs() < 90
                }).count();
                n * 6 >= ncol
            })
            .collect();
        // The longest run of rows, small gaps (the face) joined.
        let (mut best, mut cur): (Option<(usize, usize)>, Option<(usize, usize)>) = (None, None);
        for &y in &rows {
            cur = match cur {
                Some((a, b)) if y <= b + 3 * q + (0.15 * self.h) as usize => Some((a, y)),
                _ => Some((y, y)),
            };
            if let Some((a, b)) = cur
                && best.is_none_or(|(x, z)| b - a > z - x)
            {
                best = Some((a, b));
            }
        }
        let (a, b) = best?;
        ((b - a) as f64 >= 0.4 * self.h).then_some((a as f64, (b + q) as f64))
    }

    /// Rows of the strip where obstacles that can hit a standing player pass:
    /// from just under the top of its head to just above the ground line.
    fn zone(&self, f: &Frame) -> (usize, usize) {
        (((self.top + 0.06 * self.h).max(0.0) as usize).min(f.h), ((self.top + 0.70 * self.h) as usize).min(f.h))
    }

    pub fn step(&mut self, f: &Frame, t: f64) -> Vec<Act> {
        let mut out = Vec::new();
        let dt = if self.last_t.is_nan() { 0.0 } else { (t - self.last_t).max(0.0) };
        self.last_t = t;
        self.stats.ticks += 1;
        let q = self.q;
        let (z0, z1) = self.zone(f);
        let ahead0 = ((self.px1 + 2.0) as usize).min(f.w);

        // Game over: nothing in the strip moves any more.
        let mut hash = 0xcbf29ce484222325u64;
        for y in (0..f.h).step_by(q * 2) {
            for x in (0..f.w).step_by(q * 2) {
                hash = (hash ^ luma(&f.data[(y * f.w + x) * 4..]) as u64).wrapping_mul(0x100000001b3);
            }
        }
        // The ground band's pattern: where the picture steps from one sample
        // to the next. A plain band has none, whatever its colour does (a
        // fade from day to night is not a scrolling ground), and a band with
        // no pattern says nothing about the game.
        let mut ghash = 0xcbf29ce484222325u64;
        let mut edges = 0usize;
        let (g0, g1) = (((self.top + 1.2 * self.h) as usize).min(f.h), ((self.top + 1.65 * self.h) as usize).min(f.h));
        for y in (g0..g1).step_by(q) {
            let mut before = luma(&f.data[y * f.w * 4..]);
            for x in (q..f.w).step_by(q) {
                let l = luma(&f.data[(y * f.w + x) * 4..]);
                let edge = (l - before).abs() > 24;
                edges += usize::from(edge);
                ghash = (ghash ^ u64::from(edge)).wrapping_mul(0x100000001b3);
                before = l;
            }
        }
        if edges == 0 {
            self.ground_still = t;
            self.ground_moving_since = f64::NAN;
        } else if ghash != self.ground_hash || self.ground_still.is_nan() {
            if !self.ground_still.is_nan() {
                if self.ground_moving_since.is_nan() {
                    self.ground_moving_since = t;
                }
                if t - self.ground_moving_since >= 0.5 {
                    self.ground_moved = true;
                }
            }
            self.ground_still = t;
        } else {
            self.ground_moving_since = f64::NAN;
        }
        self.ground_hash = ghash;
        let ground_stopped = self.ground_moved && t - self.ground_still >= 0.3;
        if hash != self.last_hash || self.still_since.is_nan() {
            self.last_hash = hash;
            self.still_since = t;
        }
        if ground_stopped || t - self.still_since >= 0.45 {
            self.over_wait = if t - self.still_since >= 0.45 { 0.45 } else { 0.3 };
            if let Player::Air { dropped: Some(_), .. } = self.player {
                out.push(Act::DropUp);
            }
            if self.release_at.take().is_some() {
                out.push(Act::JumpUp);
            }
            out.push(Act::Over);
            return out;
        }

        if self.release_at.is_some_and(|r| t >= r) {
            self.release_at = None;
            out.push(Act::JumpUp);
        }

        // What stands out from the background, column by column.
        let bg = background(f, 0, f.w, z0, z1, q);
        let ncol = f.w / q + 1;
        let mut contrast = vec![0i32; ncol];
        for y in (z0..z1).step_by(q) {
            let row = &f.data[y * f.w * 4..];
            for x in (0..f.w).step_by(q) {
                let c = (luma(&row[x * 4..]) - bg).abs();
                if c > contrast[x / q] {
                    contrast[x / q] = c;
                }
            }
        }
        // The ground line under the zone is always there: it says how strong
        // the picture's contrast is right now (the day/night fade takes it
        // to nothing and back), so clouds never pass for obstacles.
        let mut cref = 0;
        for y in (((self.top + 0.75 * self.h) as usize).min(f.h)..((self.top + 1.13 * self.h) as usize + 1).min(f.h)).step_by(q) {
            let row = &f.data[y * f.w * 4..];
            for x in (ahead0..f.w).step_by(q) {
                cref = cref.max((luma(&row[x * 4..]) - bg).abs());
            }
        }
        let blind = cref < 24;
        let thr = ((cref as f64 * 0.45) as i32).max(14);

        // Obstacles ahead: runs of columns, small gaps joined.
        let mut segs: Vec<(f64, f64, bool)> = Vec::new();
        if !blind {
            let join = (0.45 * self.w / q as f64) as usize;
            let mut i = ahead0 / q;
            while i < ncol {
                if contrast[i] <= thr {
                    i += 1;
                    continue;
                }
                let s = i;
                let mut e = i;
                let mut gap = 0;
                while i < ncol && gap <= join {
                    if contrast[i] > thr {
                        e = i;
                        gap = 0;
                    } else {
                        gap += 1;
                    }
                    i += 1;
                }
                let at_edge = (e + 2) * q >= f.w;
                if ((e - s + 1) * q) as f64 >= 0.15 * self.w || at_edge {
                    segs.push(((s * q) as f64, ((e + 1) * q) as f64, at_edge));
                }
            }
        }

        // Move every track by its speed, then fit the tracks to what is seen.
        for o in &mut self.obs {
            o.front -= o.v * dt;
        }
        let mut used = vec![false; segs.len()];
        let vg = self.v_ground;
        for o in &mut self.obs {
            if o.front <= self.px1 + 3.0 * q as f64 {
                continue; // under the player: no clean view of its front
            }
            let tol = (0.5 * self.w).max(0.6 * o.v * dt + 4.0 * q as f64);
            let hit = segs.iter().enumerate().filter(|(i, s)| !used[*i] && (s.0 - o.front).abs() <= tol).min_by(|a, b| (a.1.0 - o.front).abs().total_cmp(&(b.1.0 - o.front).abs()));
            if let Some((i, s)) = hit {
                used[i] = true;
                o.front = s.0;
                o.seen = t;
                if t - o.t0 >= 0.06 {
                    o.v = (o.x0 - o.front) / (t - o.t0);
                } else if let Some(v) = vg {
                    o.v = v;
                }
                if !s.2 {
                    o.width = if o.whole { o.width.max(s.1 - s.0) } else { s.1 - s.0 };
                    o.whole = true;
                } else if !o.whole {
                    o.width = s.1 - s.0;
                }
            }
        }
        for (i, s) in segs.iter().enumerate() {
            if used[i] {
                continue;
            }
            // A player that falls fast lands ducking, and a ducking player
            // is longer: its head is not an obstacle.
            if t < self.duck_until && s.0 < self.px1 + 0.6 * self.w {
                continue;
            }
            // Not the tail of something already tracked.
            if self.obs.iter().any(|o| s.0 < o.front + o.width + 0.3 * self.w && s.1 > o.front - 0.3 * self.w) {
                continue;
            }
            self.obs.push(Ob { front: s.0, width: s.1 - s.0, whole: !s.2, top: z1 as f64, x0: s.0, t0: t, v: vg.unwrap_or(0.0), seen: t, jumped: false });
            self.stats.obstacles += 1;
        }
        self.obs.sort_by(|a, b| a.front.total_cmp(&b.front));
        // How tall each visible obstacle is: its top row, looking a little
        // above the player's head too.
        let r0 = (self.top - 0.45 * self.h).max(0.0) as usize;
        for o in &mut self.obs {
            if o.seen != t || blind {
                continue;
            }
            let (a, b) = ((o.front as usize).min(f.w), ((o.front + o.width) as usize).min(f.w));
            'rows: for y in (r0..z1).step_by(q) {
                for x in (a..b).step_by(q) {
                    if (luma(&f.data[(y * f.w + x) * 4..]) - bg).abs() > thr {
                        o.top = o.top.min(y as f64);
                        break 'rows;
                    }
                }
            }
        }
        // Gone behind the player, or lost for too long.
        let back = self.px0;
        let (w, px1) = (self.w, self.px1);
        let mut finished: Vec<f64> = Vec::new();
        self.obs.retain(|o| {
            let behind = o.front + o.width < back - 0.6 * w;
            let lost = o.front > px1 + 0.3 * w && t - o.seen > if blind { 0.6 } else { 0.3 };
            if behind && o.v > 0.0 {
                finished.push(o.v);
            }
            !(behind || lost)
        });
        for v in finished {
            self.v_ground = Some(self.v_ground.map_or(v, |g| 0.5 * g + 0.5 * v));
            if self.stats.speed_first == 0.0 {
                self.stats.speed_first = v / self.w;
            }
            self.stats.speed_last = v / self.w;
        }
        if self.v_ground.is_none() {
            // Until one obstacle has gone by, the first one's speed will do.
            if let Some(o) = self.obs.iter().find(|o| t - o.t0 >= 0.1 && o.v > 0.0) {
                self.v_ground = Some(o.v);
            }
        }

        // The player: is the lower body where a standing player has it?
        let (l0, l1) = ((self.top + 0.50 * self.h) as usize, ((self.top + 0.68 * self.h) as usize).min(f.h));
        let (c0, c1) = ((self.px0 + 0.2 * self.w) as usize, ((self.px0 + 0.8 * self.w) as usize).min(f.w));
        let (mut cols, mut full) = (0, 0);
        for x in (c0..c1).step_by(q) {
            cols += 1;
            if (l0..l1).step_by(q).any(|y| (luma(&f.data[(y * f.w + x) * 4..]) - bg).abs() > thr) {
                full += 1;
            }
        }
        let mut low = full as f64 / cols.max(1) as f64;
        if self.stats.ticks <= 3 {
            self.low0 = self.low0.max(low);
            if self.pcol.is_none() {
                // The player's colour: the mean of its middle that stands out.
                // Brighter and darker than the background are kept apart (a
                // bright body with dark outlines): the larger part is its colour.
                // Within that part, the most common colour (a face or a
                // shine in another colour must not pull it away).
                let mut bins: std::collections::HashMap<(bool, i32, i32, i32), (i64, [i64; 3])> = std::collections::HashMap::new();
                let (mut parts, mut counts) = ([[0i64; 3]; 2], [0i64; 2]);
                for y in ((self.top + 0.15 * self.h) as usize..((self.top + 0.85 * self.h) as usize).min(f.h)).step_by(q) {
                    for x in ((self.px0 + 0.15 * self.w) as usize..((self.px0 + 0.85 * self.w) as usize).min(f.w)).step_by(q) {
                        let p = &f.data[(y * f.w + x) * 4..];
                        let d = luma(p) - bg;
                        if d.abs() > 40 {
                            let k = usize::from(d > 0);
                            for c in 0..3 {
                                parts[k][c] += p[c] as i64;
                            }
                            counts[k] += 1;
                            let e = bins.entry((d > 0, p[0] as i32 / 40, p[1] as i32 / 40, p[2] as i32 / 40)).or_default();
                            e.0 += 1;
                            for c in 0..3 {
                                e.1[c] += p[c] as i64;
                            }
                        }
                    }
                }
                let k = counts[1] >= counts[0];
                let _ = parts;
                let (n, sum) = bins.iter().filter(|(b, _)| b.0 == k).map(|(_, v)| *v).max_by_key(|v| v.0).unwrap_or((0, [0; 3]));
                let c = [(sum[0] / n.max(1)) as i32, (sum[1] / n.max(1)) as i32, (sum[2] / n.max(1)) as i32];
                // Only a colour of its own helps: one the ground and the
                // obstacles share would find them instead.
                let (mut inside, mut outside) = (0usize, 0usize);
                for y in (0..f.h).step_by(q) {
                    for x in (0..f.w).step_by(q) {
                        let p = &f.data[(y * f.w + x) * 4..];
                        if (p[0] as i32 - c[0]).abs() + (p[1] as i32 - c[1]).abs() + (p[2] as i32 - c[2]).abs() < 90 {
                            let inb = (x as f64) >= self.px0 && (x as f64) < self.px1 && (y as f64) >= self.top && (y as f64) < self.top + self.h;
                            if inb {
                                inside += 1;
                            } else {
                                outside += 1;
                            }
                        }
                    }
                }
                if n >= 6 && outside * 2 < inside {
                    self.pcol = Some(c);
                    if self.trace {
                        eprintln!("player colour {:?} from {n} samples, bg {bg}, {inside} in, {outside} out", self.pcol);
                    }
                }
            }
            return out; // first looks: learn what standing looks like
        }
        low /= self.low0.max(0.05);
        // Better: the player found by its colour. It stands when its feet
        // are at the standing row; when it comes to rest at another row (on
        // a step, or down from one), that row is the new standing row.
        let mut seen_by_colour = false;
        if let Some((_, feet)) = self.player_rows(f) {
            seen_by_colour = true;
            // At rest for 0.15 s: the top of a jump is still for less.
            self.feet_hist.push((t, feet));
            while self.feet_hist.len() > 2 && t - self.feet_hist[1].0 >= 0.15 {
                self.feet_hist.remove(0);
            }
            let rest = t - self.feet_hist[0].0 >= 0.15 && self.feet_hist.iter().all(|(_, y)| (y - feet).abs() <= 0.04 * self.h + q as f64);
            let pressed_lately = matches!(self.player, Player::Air { press, off: None, .. } if t - press < self.lag + 0.15);
            if rest && !pressed_lately && (feet - self.feet0).abs() > 0.3 * self.h {
                let shift = feet - self.feet0;
                self.feet0 = feet;
                self.top += shift;
                if self.trace {
                    eprintln!("t={t:.3} new standing row {feet:.0} (moved {shift:+.0})");
                }
            }
            low = if (feet - self.feet0).abs() <= 0.12 * self.h { 1.0 } else { 0.0 };
        } else {
            self.feet_hist.clear();
        }
        if self.trace && (self.stats.ticks % 6 == 0 || std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some_and(|v| v == "all")) {
            eprintln!("t={t:.3} feet={:?}/{:.0} low={low:.2} cref={cref} thr={thr} obs={:?} {:?}", self.feet_hist.last().map(|v| v.1), self.feet0, self.obs.iter().map(|o| (o.front as i32, o.width as i32, o.v as i32)).collect::<Vec<_>>(), self.player);
        }
        self.low = low;
        let hidden = !seen_by_colour && self.obs.iter().any(|o| o.front < self.px1 + 0.15 * self.w && o.front + o.width > self.px0 - 0.15 * self.w);
        let more_ahead = self.obs.iter().any(|o| !o.jumped && o.front > self.px1);

        if let Player::Air { press, off, dropped, hidden: was_hidden } = self.player {
            let rise = self.air / 2.0 * (1.0 - (1.0 - (0.5 * self.h / self.peak).min(0.95)).sqrt());
            match off {
                None => {
                    if low < 0.3 && !hidden && !blind {
                        // Seen in the air: how late the press landed.
                        let lag = (t - press - rise).clamp(0.005, 0.2);
                        self.lags.push(lag);
                        let mut l: Vec<f64> = self.lags.iter().rev().take(5).copied().collect();
                        l.sort_by(|a, b| a.total_cmp(b));
                        self.lag = l[l.len() / 2];
                        self.player = Player::Air { press, off: Some(t), dropped, hidden: was_hidden };
                    } else if hidden || blind {
                        if t - press > self.lag + rise + 0.03 {
                            self.player = Player::Air { press, off: Some(press + self.lag + rise), dropped, hidden: true };
                        }
                    } else if t - press > self.lag + rise + 0.07 {
                        // Still standing: the game ignored the press.
                        self.player = Player::Ground;
                        self.stats.retries += 1;
                        for o in &mut self.obs {
                            if o.front + o.width > self.px0 {
                                o.jumped = false;
                            }
                        }
                    }
                }
                Some(off_t) => {
                    // The first jump has nothing around it: measure its peak.
                    if !self.calibrated && dropped.is_none() {
                        let (a, b) = (self.px0 as usize, (self.px1 as usize).min(f.w));
                        'peak: for y in (0..(self.top as usize).min(f.h)).step_by(q) {
                            for x in (a..b).step_by(q) {
                                if (luma(&f.data[(y * f.w + x) * 4..]) - bg).abs() > 60 {
                                    self.min_top = self.min_top.min(y as f64);
                                    break 'peak;
                                }
                            }
                        }
                    }
                    let landed = low >= 0.6 && !hidden && !blind && t - off_t > 0.05;
                    let timed_out = t - press > self.lag + self.air * 1.25;
                    if landed || timed_out {
                        if landed && dropped.is_none() && !was_hidden {
                            if !self.calibrated && self.min_top < self.top - 0.8 * self.h {
                                self.peak = self.top - self.min_top;
                            }
                            let cut = (1.0 - (0.5 * self.h / self.peak).min(0.95)).sqrt();
                            let air = ((t - off_t) / cut).clamp(0.2, 2.0);
                            self.air = if self.airs == 0 { air } else { 0.6 * self.air + 0.4 * air };
                            self.airs += 1;
                            self.calibrated = true;
                        }
                        if dropped.is_some() {
                            out.push(Act::DropUp);
                            self.duck_until = t + self.lag + 0.1;
                        }
                        // The lower body shows a little before the feet touch.
                        let lead = if dropped.is_some() { rise * 0.3 } else { rise };
                        self.ready_at = t + (lead - self.lag + 0.012).max(0.0);
                        self.player = Player::Ground;
                    } else if self.drop && dropped.is_none() && self.calibrated && more_ahead && !hidden {
                        // The obstacle is behind and another is in sight: fall now.
                        let cleared = !self.obs.iter().any(|o| o.jumped && o.front + o.width > self.px0 - 0.15 * self.w);
                        if cleared {
                            self.duck_until = t + 0.6;
                            out.push(Act::DropDown);
                            self.stats.drops += 1;
                            self.player = Player::Air { press, off, dropped: Some(t), hidden: was_hidden };
                        }
                    } else if let Some(d) = dropped
                        && t - d > 0.5
                    {
                        out.push(Act::DropUp);
                        self.player = Player::Ground;
                    }
                }
            }
        }

        if self.player == Player::Ground && t >= self.ready_at {
            let mut fire = false;
            if !self.calibrated && self.lags.is_empty() && self.obs.is_empty() && self.stats.jumps == 0 {
                // One jump with nothing around, to measure the jump and the lag.
                fire = true;
            } else if let Some(i) = self.obs.iter().position(|o| !o.jumped && o.front + o.width > self.px0) {
                // Obstacles with gaps too narrow to land in between are one
                // jump: take them together.
                let mut j = i;
                while j + 1 < self.obs.len() && self.obs[j + 1].front - (self.obs[j].front + self.obs[j].width) < 1.2 * self.w {
                    j += 1;
                }
                let rear = self.obs[i..=j].iter().map(|o| o.front + o.width).fold(f64::MIN, f64::max);
                let top_all = self.obs[i..=j].iter().map(|o| o.top).fold(f64::MAX, f64::min);
                let whole_all = self.obs[i..=j].iter().all(|o| o.whole);
                for o in &mut self.obs[i + 1..=j] {
                    o.jumped = true; // marked now; unmarked below if no jump goes
                }
                let mut o = self.obs[i].clone();
                o.width = rear - o.front;
                o.top = top_all;
                o.whole = whole_all;
                let o = &mut o;
                let v = if o.v > 0.0 { o.v } else { self.v_ground.unwrap_or(0.0) };
                let d_front = o.front - self.px1;
                if v <= 0.0 {
                    fire = d_front < 1.2 * self.w;
                } else {
                    let height = (self.top + self.h - o.top).max(0.2 * self.h);
                    let s = (1.0 - (height / self.peak).min(0.95)).sqrt();
                    let (up, down) = (self.air / 2.0 * (1.0 - s), self.air / 2.0 * (1.0 + s));
                    let need = (o.width + self.w) / v;
                    let slack = (down - up) - need;
                    // Land soon after it, but keep part of the spare time behind.
                    let after = if slack > 0.0 { (0.35 * slack).clamp(0.02, 0.12).min(slack / 2.0) } else { slack / 2.0 };
                    let t_front = d_front / v;
                    let t_rear = (o.front + o.width - self.px0) / v;
                    let early = t_rear - (down - after) <= self.lag;
                    let last_call = t_front - self.lag <= up + 0.012;
                    fire = (o.whole && early) || last_call;
                    if self.trace && fire {
                        eprintln!("t={t:.3} jump d={:.0} v={:.0} W={:.0} H={:.0} up={up:.3} down={down:.3} t_front={t_front:.3} lag={:.3} air={:.3} peak={:.0} {}", d_front, v, o.width, height, self.lag, self.air, self.peak, if last_call && !early { "LATE" } else { "" });
                    }
                }
                for o in &mut self.obs[i..=j] {
                    o.jumped = fire;
                }
            }
            if fire {
                if self.release_at.take().is_some() {
                    out.push(Act::JumpUp);
                }
                self.release_at = Some(t + self.lag + (0.3 * self.air).max(0.12));
                out.push(Act::Jump);
                self.stats.jumps += 1;
                self.player = Player::Air { press: t, off: None, dropped: None, hidden: false };
            }
        }
        self.stats.lag_ms = self.lag * 1e3;
        self.stats.air_ms = self.air * 1e3;
        self.stats.peak = self.peak / self.h;
        out
    }
}

type Standing = Vec<(usize, usize, usize, usize)>;

/// Where the player stands, once it is sure; None when stopped.
fn find_player(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool, looks: &mut Vec<Standing>) -> Result<Option<Rect>> {
    // The player must stand in one place for a third of a second. That
    // also waits out an opening scene (Dino's first hop and slide into
    // place) without making a game with no such scene wait for nothing;
    // `intro_secs` is only the longest such a scene may last.
    let need = if cfg.start_key.is_some() && cfg.intro_secs > 0.0 { 5 } else { 1 };
    // On a dense screen the box wobbles by a few pixels up and down from
    // look to look; sideways it must not move at all (Dino slides in).
    let tol = |p: (usize, usize, usize, usize)| (p.3 / 8).max(2);
    let give_up = host.now() + cfg.intro_secs.max(0.0) + 2.0;
    let mut found: Option<Rect> = None;
    // `looks`: every look's standing things. A whole window also shows icons
    // standing on a toolbar's edge; they never leave their place. The
    // player does: it hops (or slides in) when a key is pressed.
    let near = |p: &(usize, usize, usize, usize), l: &(usize, usize, usize, usize)| p.0.abs_diff(l.0) <= 2 && p.1.abs_diff(l.1) <= tol(*p) && p.3.abs_diff(l.3) <= tol(*p);
    let began = host.now();
    let mut hopped: Option<f64> = None;
    while host.now() < give_up {
        // Stopped while still looking for the player: no key after that.
        if cancel() {
            return Ok(None);
        }
        let f = host.grab(area)?;
        let k = f.w as f64 / area.2.max(1.0);
        // Specks (a trail, sparks) are not the player.
        looks.push(standing(&f).into_iter().filter(|p| p.3 * 40 >= f.h).collect());
        let n = looks.len();
        // Seen to hop, it has only to be back on its feet: every look more
        // is time the first obstacle uses to arrive.
        let need = if hopped.is_some() { need.min(2) } else { need };
        let steady: Vec<(usize, usize, usize, usize)> = if n > need { looks[n - 1].iter().filter(|p| looks[n - 1 - need..n - 1].iter().all(|l| l.iter().any(|q| near(p, q)))).copied().collect() } else { Vec::new() };
        let away = |p: &(usize, usize, usize, usize)| looks.iter().filter(|l| !l.iter().any(|q| near(p, q))).count() >= 2;
        let alone = n > need && looks[n - 1 - need..].iter().all(|l| l.len() == 1);
        // Alone on the screen, it needs no proof.
        let pick = if alone { steady.first().copied() } else { steady.iter().find(|p| away(p)).copied() };
        if let Some(p) = pick {
            found = Some((area.0 + p.0 as f64 / k, area.1 + p.1 as f64 / k, p.2 as f64 / k, p.3 as f64 / k));
            break;
        }
        match hopped {
            // Several things stand still and none has moved: a hop shows
            // which of them the key moves.
            None if looks[n - 1].len() > 1 && !looks[n - 1].iter().any(away) && host.now() - began > 0.35 => {
                host.tap(&cfg.jump_key)?;
                hopped = Some(host.now());
            }
            // The key moved nothing that stands on a line: another kind
            // of game.
            Some(t) if host.now() - t > 1.5 && !looks.iter().flatten().any(away) => break,
            _ => {}
        }
        host.sleep(0.06);
    }
    let Some(player) = found else {
        bail!("no player found: the game must be visible, with the player standing on its ground line. Does the character float or fly with no ground under it? Then call flyer. Notes in lanes? Then tapper. (If the game is in plain view: the page needs keyboard focus, and the app running this needs Screen Recording permission, System Settings > Privacy & Security)");
    };
    Ok(Some(player))
}

/// A tracker for a player standing there, and the strip to watch: from just
/// behind it to the right edge, from well above a jump's peak down to a little
/// under the ground line. The ground's own texture often scrolls there, and it
/// is what shows the game is still running while no obstacle is in sight.
fn watch_player(host: &mut dyn Host, cfg: &Config, area: Rect, player: Rect) -> Result<(Tracker, Rect)> {
    let (px, py, pw, ph) = player;
    let sx = (px - 0.25 * pw).max(area.0);
    let sy = (py - 2.7 * ph).max(area.1);
    let strip = (sx, sy, area.0 + area.2 - sx, (py + 1.7 * ph - sy).min(area.1 + area.3 - sy));
    let f = host.grab(strip)?;
    let k = f.w as f64 / strip.2.max(1.0);
    let tr = Tracker::new(((px - sx) * k, (py - sy) * k, pw * k, ph * k), cfg);
    if tr.trace {
        eprintln!("player={player:?} strip={strip:?} frame={}x{} k={k}", f.w, f.h);
    }
    Ok((tr, strip))
}

/// Play: start the game, find the player, then track and press until the
/// game is over, for `cfg.games` games. `area` is where the game is, in
/// points (the browser window will do).
pub fn run(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool) -> Result<Vec<GameStats>> {
    let begin = host.now();
    let mut games = Vec::new();
    // A game with no start key starts over by itself after a game over, with
    // the player where it was: keep the tracker and what it measured.
    let mut kept: Option<(Tracker, Rect)> = None;
    for n in 0..cfg.games.max(1) {
        // The looks that found the player, for a second search.
        let mut fresh: Option<Vec<Standing>> = None;
        let (mut tr, mut strip) = if let Some((mut tr, strip)) = kept.take() {
            tr.restart();
            (tr, strip)
        } else {
        if let Some(k) = &cfg.start_key {
            if n > 0 {
                host.sleep(1.4); // Dino takes no key for 1.2 s after a game over
            }
            host.tap(k)?;
        }
        let mut looks = Vec::new();
        let Some(player) = find_player(host, cfg, area, cancel, &mut looks)? else {
            games.push(GameStats { ended: "stopped".into(), ..Default::default() });
            return Ok(games);
        };
        fresh = Some(looks);
        watch_player(host, cfg, area, player)?
        };
        let mut t0 = host.now();
        let mut ended = "time up";
        let mut gone = 0;
        let mut held = false;
        let mut jump_held = false;
        'game: loop {
            let t = host.now();
            if t - begin > cfg.max_secs {
                break;
            }
            if cancel() {
                ended = "stopped";
                break;
            }
            let f = host.grab(strip)?;
            let t = host.now();
            let acts = tr.step(&f, t);
            // Some games grow or move right after they start (Dino does, half
            // a second after its first hop): nothing stands where the player
            // was found, and everything read there is wrong. Look again, once.
            let over = acts.contains(&Act::Over);
            gone = if tr.low < 0.3 && (over || tr.player == Player::Ground) { gone + 1 } else { 0 };
            if t - t0 < 2.5 && gone >= if over { 1 } else { 3 } && let Some(mut looks) = fresh.take() {
                if jump_held {
                    host.key_up(&cfg.jump_key)?;
                    jump_held = false;
                }
                match find_player(host, cfg, area, cancel, &mut looks) {
                    Ok(Some(player)) => (tr, strip) = watch_player(host, cfg, area, player)?,
                    Ok(None) => {
                        ended = "stopped";
                        break;
                    }
                    Err(_) if over => {
                        ended = "game over";
                        break;
                    }
                    Err(e) => return Err(e),
                }
                (gone, t0) = (0, host.now());
                continue;
            }
            for a in acts {
                match a {
                    Act::Jump => {
                        host.key_down(&cfg.jump_key)?;
                        jump_held = true;
                    }
                    Act::JumpUp => {
                        host.key_up(&cfg.jump_key)?;
                        jump_held = false;
                    }
                    Act::DropDown => {
                        if let Some(k) = &cfg.drop_key {
                            host.key_down(k)?;
                            held = true;
                        }
                    }
                    Act::DropUp => {
                        if let Some(k) = &cfg.drop_key {
                            host.key_up(k)?;
                            held = false;
                        }
                    }
                    Act::Over => {
                        ended = "game over";
                        break 'game;
                    }
                }
            }
        }
        if held && let Some(k) = &cfg.drop_key {
            host.key_up(k)?;
        }
        if jump_held {
            host.key_up(&cfg.jump_key)?;
        }
        let mut s = tr.stats.clone();
        s.secs = host.now() - t0 - if ended == "game over" { tr.over_wait } else { 0.0 };
        s.tick_ms = (host.now() - t0) * 1e3 / s.ticks.max(1) as f64;
        s.ended = ended.into();
        games.push(s);
        if ended != "game over" {
            break;
        }
        if cfg.start_key.is_none() {
            kept = Some((tr, strip));
        }
    }
    Ok(games)
}

/// How long a tap in a game stays down, and up before the same key again:
/// many games look at the keys once per picture and miss a shorter one.
pub const TAP: f64 = 0.06;
const GAP: f64 = 0.035;

/// Taps under way. They are let go in passing, so that a player goes on
/// looking while a key is down.
#[derive(Default)]
struct Taps {
    /// Key, since when it is down.
    down: Vec<(String, f64)>,
    /// Key, since when it is up.
    up: Vec<(String, f64)>,
}

impl Taps {
    /// The keys to let go now.
    fn due(&mut self, now: f64) -> Vec<String> {
        let (out, stay) = std::mem::take(&mut self.down).into_iter().partition::<Vec<_>, _>(|k| now - k.1 >= TAP);
        self.down = stay;
        self.up.retain(|k| now - k.1 < GAP);
        self.up.extend(out.iter().map(|k| (k.0.clone(), now)));
        out.into_iter().map(|k| k.0).collect()
    }
    /// How long to wait before this key can go down again.
    fn wait(&self, key: &str, now: f64) -> f64 {
        let left = |v: &[(String, f64)], long: f64| v.iter().filter(|k| k.0 == key).map(|k| k.1 + long - now).fold(0.0, f64::max);
        left(&self.down, TAP).max(left(&self.up, GAP))
    }
}

/// The real machine as a `Host`.
/// Whatever ends it, no key stays down.
pub struct DesktopHost<'a> {
    pub d: &'a mut dyn crate::desktop::Desktop,
    pub start: std::time::Instant,
    watch: crate::engine::Watch,
    down: Vec<String>,
    taps: Taps,
}

impl<'a> DesktopHost<'a> {
    pub fn new(d: &'a mut dyn crate::desktop::Desktop) -> Self {
        let watch = crate::engine::Watch::new(d);
        // The keys belong to the window in front now, and to no other.
        let r = d.receiver(crate::guard::To::Keys);
        if let Some(g) = d.guard() {
            g.game = Some((r.pid, r.window));
        }
        Self { d, start: std::time::Instant::now(), watch, down: Vec::new(), taps: Taps::default() }
    }
    fn let_go(&mut self) -> Result<()> {
        let now = self.now();
        let mut all = Ok(());
        for k in self.taps.due(now) {
            let r = self.d.key_up(&k);
            self.watch.own_key();
            all = all.and(r);
        }
        all
    }
    /// Until this key is up, and long enough for a game to see it.
    fn free(&mut self, key: &str) -> Result<()> {
        loop {
            self.let_go()?;
            let now = self.now();
            let left = self.taps.wait(key, now);
            if left <= 0.0 {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_secs_f64(left + 0.0005));
        }
    }
    /// Says when the user's own hands are at the keys or the mouse.
    pub fn hands(&self) -> std::rc::Rc<std::cell::Cell<crate::engine::Hands>> {
        self.watch.state.clone()
    }
}

impl Drop for DesktopHost<'_> {
    fn drop(&mut self) {
        // The last tap is held as long as the others.
        let now = self.now();
        let left = self.taps.down.iter().map(|k| k.1 + TAP - now).fold(0.0, f64::max);
        std::thread::sleep(std::time::Duration::from_secs_f64(left));
        let taps = std::mem::take(&mut self.taps.down).into_iter().map(|k| k.0);
        for k in std::mem::take(&mut self.down).into_iter().chain(taps) {
            let _ = self.d.key_up(&k);
        }
        if let Some(g) = self.d.guard() {
            g.game = None;
        }
    }
}

impl Host for DesktopHost<'_> {
    fn grab(&mut self, r: Rect) -> Result<Frame> {
        self.let_go()?;
        self.watch.look(&mut *self.d);
        self.d.grab_region(r.0, r.1, r.2, r.3)
    }
    fn tap(&mut self, key: &str) -> Result<()> {
        if key.contains('+') {
            let r = self.d.key(key);
            self.watch.own_key();
            return r;
        }
        self.free(key)?;
        let r = self.d.key_down(key);
        self.watch.own_key();
        let now = self.now();
        self.taps.down.push((key.to_string(), now));
        r
    }
    fn key_down(&mut self, key: &str) -> Result<()> {
        self.free(key)?;
        self.down.push(key.to_string());
        let r = self.d.key_down(key);
        self.watch.own_key();
        r
    }
    fn key_up(&mut self, key: &str) -> Result<()> {
        self.down.retain(|k| k != key);
        let r = self.d.key_up(key);
        self.watch.own_key();
        r
    }
    fn now(&mut self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn sleep(&mut self, secs: f64) {
        let end = self.now() + secs.max(0.0);
        loop {
            // An error comes again with the next picture or key.
            let _ = self.let_go();
            let now = self.now();
            if now >= end {
                return;
            }
            let next = self.taps.down.iter().map(|k| k.1 + TAP).fold(end, f64::min);
            std::thread::sleep(std::time::Duration::from_secs_f64((next - now).max(0.0005)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tap_stays_down_long_enough_to_be_seen_and_holds_up_no_other_key() {
        let mut t = Taps::default();
        t.down.push(("left".into(), 1.0));
        // Another key may follow at once; the same one waits until it was up.
        assert_eq!(t.wait("up", 1.01), 0.0);
        assert!((t.wait("left", 1.01) - 0.05).abs() < 1e-9);
        t.down.push(("up".into(), 1.03));
        assert!(t.due(1.05).is_empty());
        assert_eq!(t.due(1.065), ["left"]);
        assert!((t.wait("left", 1.075) - 0.025).abs() < 1e-9);
        assert_eq!(t.due(1.11), ["up"]);
        assert_eq!((t.wait("left", 1.11), t.down.len()), (0.0, 0));
    }

    /// A small runner game drawn in memory: a 40x44 player on a ground line,
    /// blocks coming faster and faster, key presses that land two frames
    /// late and pictures that are one frame old.
    struct Game {
        t: f64,
        speed: f64,
        y: f64,
        vy: f64,
        air: bool,
        drop: bool,
        blocks: Vec<(f64, f64, f64)>,
        next_gap: f64,
        keys: Vec<(f64, &'static str, String)>,
        old: Option<Frame>,
        hits: usize,
        passed: usize,
        seed: u64,
        night: bool,
        icons: bool,
    }

    const W: usize = 640;
    const H: usize = 220;
    const GROUND: f64 = 170.0;
    const DT: f64 = 1.0 / 60.0;

    impl Game {
        fn new() -> Self {
            Self { t: 0.0, speed: 330.0, y: 0.0, vy: 0.0, air: false, drop: false, blocks: Vec::new(), next_gap: 900.0, keys: Vec::new(), old: None, hits: 0, passed: 0, seed: 7, night: false, icons: false }
        }
        fn rand(&mut self) -> f64 {
            self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.seed >> 33) % 1000) as f64 / 1000.0
        }
        fn tick(&mut self) {
            self.t += DT;
            let due: Vec<(&'static str, String)> = self.keys.iter().filter(|k| k.0 <= self.t).map(|k| (k.1, k.2.clone())).collect();
            self.keys.retain(|k| k.0 > self.t);
            for (kind, key) in due {
                match (kind, key.as_str()) {
                    ("down", "space") if !self.air => {
                        self.air = true;
                        self.vy = 620.0;
                    }
                    ("down", "down") => self.drop = self.air,
                    ("up", "down") => self.drop = false,
                    _ => {}
                }
            }
            if self.air {
                self.vy -= if self.drop { 6000.0 } else { 2200.0 } * DT;
                self.y += self.vy * DT;
                if self.y <= 0.0 {
                    (self.y, self.air, self.drop) = (0.0, false, false);
                }
            }
            self.speed = (self.speed + 12.0 * DT).min(800.0);
            self.night = (self.t / 9.0) as u64 % 2 == 1;
            let step = (self.speed * DT).floor();
            for b in &mut self.blocks {
                b.0 -= step;
            }
            let before = self.blocks.len();
            self.blocks.retain(|b| b.0 + b.1 > 0.0);
            self.passed += before - self.blocks.len();
            self.next_gap -= step;
            if self.next_gap <= 0.0 && self.t > 3.0 {
                let (w, h) = (20.0 + (self.rand() * 3.0).floor() * 18.0, 32.0 + self.rand() * 16.0);
                self.blocks.push((W as f64, w, h));
                // As in Dino: the gap grows with speed, and varies by half.
                self.next_gap = (w + self.speed * 0.45 + 70.0) * (1.0 + 0.5 * self.rand());
            }
            // The player is 40 wide at x 50..90, 44 tall.
            if self.blocks.iter().any(|b| b.0 < 88.0 && b.0 + b.1 > 52.0 && self.y < b.2 - 2.0) {
                self.hits += 1;
            }
        }
        fn draw(&self) -> Frame {
            let (bg, fg) = if self.night { (20u8, 190u8) } else { (247u8, 83u8) };
            let mut data = vec![bg; W * H * 4];
            let mut rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
                for y in (y0.max(0.0) as usize)..(y1.min(H as f64) as usize) {
                    for x in (x0.max(0.0) as usize)..(x1.min(W as f64) as usize) {
                        data[(y * W + x) * 4..(y * W + x) * 4 + 3].copy_from_slice(&[fg, fg, fg]);
                    }
                }
            };
            if self.icons {
                // A toolbar's edge with two buttons on it.
                rect(0.0, 30.0, W as f64, 32.0);
                rect(300.0, 12.0, 318.0, 30.0);
                rect(420.0, 12.0, 438.0, 30.0);
            }
            rect(0.0, GROUND, W as f64, GROUND + 2.0);
            rect(50.0, GROUND - 44.0 - self.y, 90.0, GROUND - self.y);
            for b in &self.blocks {
                rect(b.0, GROUND - b.2, b.0 + b.1, GROUND);
            }
            // A speck of dust that moves, so the picture is never frozen.
            let x = 600.0 - (self.t * 97.0) % 500.0;
            rect(x, GROUND + 2.0, x + 6.0, GROUND + 5.0);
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
        fn tap(&mut self, key: &str) -> Result<()> {
            self.key_down(key)
        }
        fn key_down(&mut self, key: &str) -> Result<()> {
            self.keys.push((self.t + 2.0 * DT, "down", key.into()));
            Ok(())
        }
        fn key_up(&mut self, key: &str) -> Result<()> {
            self.keys.push((self.t + 2.0 * DT, "up", key.into()));
            Ok(())
        }
        fn now(&mut self) -> f64 {
            self.t
        }
        fn sleep(&mut self, secs: f64) {
            for _ in 0..(secs / DT) as usize {
                self.tick();
            }
            self.old = None;
        }
    }

    #[test]
    fn finds_the_player_on_its_ground_line() {
        let g = Game::new();
        let p = locate(&g.draw()).unwrap();
        assert!(p.0.abs_diff(50) <= 1 && p.1.abs_diff(126) <= 1 && p.2.abs_diff(40) <= 2 && p.3.abs_diff(44) <= 3, "{p:?}");
    }

    #[test]
    fn a_whole_window_with_icons_costs_little_time() {
        let mut g = Game::new();
        g.icons = true;
        let cfg = Config { start_key: Some("space".into()), max_secs: 0.05, ..Default::default() };
        let s = run(&mut g, &cfg, (0.0, 0.0, W as f64, H as f64), &|| false).unwrap().remove(0);
        assert!(g.t < 1.9, "watching after {:.2} s: {s:?}", g.t);
    }

    /// Nothing to find, and every key counted.
    struct Blank(f64, usize);
    impl Host for Blank {
        fn grab(&mut self, r: Rect) -> Result<Frame> {
            self.0 += DT;
            let (w, h) = (r.2 as usize, r.3 as usize);
            Ok(Frame { w, h, data: vec![200; w * h * 4], bgra: false })
        }
        fn tap(&mut self, _: &str) -> Result<()> {
            self.1 += 1;
            Ok(())
        }
        fn key_down(&mut self, _: &str) -> Result<()> {
            self.1 += 1;
            Ok(())
        }
        fn key_up(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
        fn now(&mut self) -> f64 {
            self.0
        }
        fn sleep(&mut self, secs: f64) {
            self.0 += secs;
        }
    }

    #[test]
    fn a_stop_while_the_player_is_looked_for_ends_it_at_once() {
        let area = (0.0, 0.0, 64.0, 64.0);
        let (mut a, mut b, mut c, mut d) = (Blank(0.0, 0), Blank(0.0, 0), Blank(0.0, 0), Blank(0.0, 0));
        let stop = || true;
        assert_eq!(run(&mut a, &Config::default(), area, &stop).unwrap()[0].ended, "stopped");
        assert_eq!(crate::flyer::run(&mut b, &Default::default(), area, &stop).unwrap()[0].ended, "stopped");
        assert_eq!(crate::platformer::run(&mut c, &Default::default(), area, &stop).unwrap()[0].ended, "stopped");
        let keys = crate::tapper::Config { keys: vec!["d".into()], ..Default::default() };
        assert_eq!(crate::tapper::run(&mut d, &keys, area, &stop).unwrap().ended, "stopped");
        for h in [a, b, c, d] {
            assert!(h.0 < 0.1 && h.1 == 0, "{} s, {} keys", h.0, h.1);
        }
    }

    /// The game drawn small until `at`, then at its full size, as Dino's page
    /// does a moment after the first hop.
    struct Zoom(Game, f64);
    impl Host for Zoom {
        fn grab(&mut self, r: Rect) -> Result<Frame> {
            self.0.tick();
            let full = self.0.draw();
            let mut f = Frame { w: W, h: H, data: full.data.clone(), bgra: false };
            if self.0.t < self.1 {
                for y in 0..H {
                    for x in 0..W {
                        let from = if x < W / 2 && y < H / 2 { (y * 2 * W + x * 2) * 4 } else { 0 };
                        f.data[(y * W + x) * 4..(y * W + x) * 4 + 4].copy_from_slice(&full.data[from..from + 4]);
                    }
                }
            }
            Ok(crate::reflex::crop(&f, (r.0 as usize, r.1 as usize, r.2 as usize, r.3 as usize)))
        }
        fn tap(&mut self, key: &str) -> Result<()> {
            self.0.tap(key)
        }
        fn key_down(&mut self, key: &str) -> Result<()> {
            self.0.key_down(key)
        }
        fn key_up(&mut self, key: &str) -> Result<()> {
            self.0.key_up(key)
        }
        fn now(&mut self) -> f64 {
            self.0.t
        }
        fn sleep(&mut self, secs: f64) {
            self.0.sleep(secs)
        }
    }

    #[test]
    fn a_game_that_grows_after_it_starts_is_found_again() {
        for at in [1.5, 1.8, 2.1] {
            let mut g = Zoom(Game::new(), at);
            let cfg = Config { start_key: Some("space".into()), max_secs: 20.0, ..Default::default() };
            let s = run(&mut g, &cfg, (0.0, 0.0, W as f64, H as f64), &|| false).unwrap().remove(0);
            assert!(s.ended == "time up" && g.0.passed > 8 && g.0.hits == 0, "grown at {at}: passed {} hits {} {s:?}", g.0.passed, g.0.hits);
        }
    }

    fn play(drop: bool) -> (Game, GameStats) {
        let mut g = Game::new();
        let cfg = Config { drop_key: drop.then(|| "down".into()), intro_secs: 0.2, max_secs: 60.0, ..Default::default() };
        let s = run(&mut g, &cfg, (0.0, 0.0, W as f64, H as f64), &|| false).unwrap().remove(0);
        (g, s)
    }

    #[test]
    fn clears_every_block_as_the_game_speeds_up() {
        let (g, s) = play(false);
        assert!(g.passed > 60 && g.speed > 750.0, "passed {} at speed {}", g.passed, g.speed);
        assert_eq!(g.hits, 0, "{s:?}");
        // It measured the game: keys land 2 frames late on a picture 1 frame
        // old, and a jump lasts 2 * 620 / 2200 s.
        assert!((35.0..75.0).contains(&s.lag_ms), "{s:?}");
        assert!((500.0..620.0).contains(&s.air_ms), "{s:?}");
    }

    /// A 400x200 picture: a player on a ground line, a speck that keeps
    /// moving in the sky, and under the ground line either a plain band or
    /// dashes at `scroll`.
    fn scene(t: f64, bg: u8, scroll: Option<f64>) -> Frame {
        let (w, h) = (400usize, 200usize);
        let mut data = vec![bg; w * h * 4];
        let mut fill = |x0: usize, y0: usize, x1: usize, y1: usize, v: u8| {
            for y in y0..y1 {
                for x in x0..x1.min(w) {
                    data[(y * w + x) * 4..(y * w + x) * 4 + 3].fill(v);
                }
            }
        };
        fill(40, 80, 70, 120, 60);
        fill(0, 120, w, 122, 60);
        let sx = 80 + (t * 120.0) as usize % 300;
        fill(sx, 8, sx + 6, 14, 60);
        if let Some(off) = scroll {
            for k in 0..12 {
                let x = (k * 40 + 400 - off as usize % 40) % 400;
                fill(x, 128, x + 14, 146, 60);
            }
        }
        Frame { w, h, data, bgra: false }
    }

    #[test]
    fn a_fading_background_is_not_a_game_over() {
        // Day turns to night over a second, then stays: the band under the
        // ground line is plain all along, and the game goes on (the speck).
        let mut tr = Tracker::new((40.0, 80.0, 30.0, 40.0), &Config::default());
        for i in 0..120 {
            let t = i as f64 / 60.0;
            let acts = tr.step(&scene(t, 240 - (60.0 * t.min(1.0)) as u8, None), t);
            assert!(!acts.contains(&Act::Over), "game over called at {t:.2} s");
        }
    }

    #[test]
    fn a_ground_that_stops_scrolling_is_a_game_over() {
        // The ground scrolls for a second and stops; the speck moves on.
        let mut tr = Tracker::new((40.0, 80.0, 30.0, 40.0), &Config::default());
        let mut over = None;
        for i in 0..120 {
            let t = i as f64 / 60.0;
            if tr.step(&scene(t, 240, Some(t.min(1.0) * 300.0)), t).contains(&Act::Over) {
                over = Some(t);
                break;
            }
        }
        assert!(over.is_some_and(|t| (1.25..1.45).contains(&t)), "{over:?}");
    }

    #[test]
    fn falls_fast_when_another_block_is_in_sight() {
        let (g, s) = play(true);
        assert_eq!(g.hits, 0, "{s:?}");
        assert!(s.drops > 5, "{s:?}");
    }
}

#[cfg(test)]
mod png_probe {
    use super::*;

    /// `OXIDIVE_PNG=shot.png cargo test png_probe -- --nocapture`: what the
    /// locator makes of a saved screenshot.
    #[test]
    fn locate_in_a_saved_picture() {
        let Some(p) = std::env::var_os("OXIDIVE_PNG") else { return };
        let im = image::open(p).unwrap().to_rgba8();
        let f = Frame { w: im.width() as usize, h: im.height() as usize, data: im.into_raw(), bgra: false };
        println!("located: {:?}", locate(&f));
    }
}
