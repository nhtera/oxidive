//! A reflex for tap-timing games: notes travel down lanes to a row of
//! targets, and each lane's key must be pressed as its note reaches the
//! target. Like `runner.rs`, nothing about the game is assumed:
//!   1. Press each lane's key once before the notes come. What lights up is
//!      that lane's target, and the time it takes to show is the key lag.
//!   2. Anything that differs from the first picture and moves is a note.
//!      Each note is tracked with its own speed.
//!   3. Press a lane's key when its note is one key lag away from the target.
//! Games that show nothing on a key press, and held notes, are not covered.
use anyhow::{Result, bail};

use crate::runner::{Host, Rect};
use crate::vision::Frame;

#[derive(Clone, Debug)]
pub struct Config {
    /// One key per lane, left to right.
    pub keys: Vec<String>,
    /// Starts the game. None = it is already running.
    pub start_key: Option<String>,
    pub max_secs: f64,
    /// Stop when no note has moved for this long (after the first one).
    pub quiet_secs: f64,
    pub lag_secs: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { keys: Vec::new(), start_key: None, max_secs: 300.0, quiet_secs: 5.0, lag_secs: 0.05 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub secs: f64,
    pub presses: usize,
    pub notes: usize,
    pub ticks: usize,
    pub tick_ms: f64,
    pub lag_ms: f64,
    /// Note speed at the first and last press, in pixels a second.
    pub speed_first: f64,
    pub speed_last: f64,
    pub ended: String,
}

fn differs(a: &Frame, b: &Frame, x: usize, y: usize) -> bool {
    let (p, q) = (&a.data[(y * a.w + x) * 4..], &b.data[(y * b.w + x) * 4..]);
    (p[0] as i32 - q[0] as i32).abs() + (p[1] as i32 - q[1] as i32).abs() + (p[2] as i32 - q[2] as i32).abs() > 50
}

/// The box of everything in `f` that differs from `base`, outside `skip`
/// boxes (x0, y0, x1, y1).
fn changed_box(f: &Frame, base: &Frame, skip: &[(usize, usize, usize, usize)]) -> Option<(usize, usize, usize, usize)> {
    let (mut x0, mut y0, mut x1, mut y1, mut n) = (usize::MAX, usize::MAX, 0, 0, 0);
    for y in (0..f.h.min(base.h)).step_by(2) {
        for x in (0..f.w.min(base.w)).step_by(2) {
            if differs(f, base, x, y) && !skip.iter().any(|s| x + 6 >= s.0 && x <= s.2 + 6 && y + 6 >= s.1 && y <= s.3 + 6) {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
                n += 1;
            }
        }
    }
    (n >= 6).then_some((x0, y0, x1, y1))
}

#[derive(Debug, Clone)]
struct Lane {
    /// Columns of the lane and rows of its target, in pixels of the strip.
    x0: usize,
    x1: usize,
    ty0: usize,
    ty1: usize,
    /// Do not look at the target until then: it is lit by our own press.
    lit_until: f64,
    notes: Vec<Note>,
}

#[derive(Debug, Clone)]
struct Note {
    y: f64,
    y0: f64,
    t0: f64,
    v: f64,
    seen: f64,
    fired: bool,
}

/// The pure part: pictures of the lanes in, lane indexes to press out.
pub struct Tapper {
    base: Frame,
    lanes: Vec<Lane>,
    lag: f64,
    /// How long a target stays lit after a press.
    lit: f64,
    v_all: f64,
    last_t: f64,
    pub last_note: f64,
    pub stats: Stats,
    trace: bool,
}

impl Tapper {
    /// `targets` are each lane's lit box (x0, y0, x1, y1) in pixels of `base`.
    pub fn new(base: Frame, targets: &[(usize, usize, usize, usize)], lag: f64, lit: f64) -> Self {
        let lanes = targets.iter().map(|t| Lane { x0: t.0, x1: t.2, ty0: t.1, ty1: t.3, lit_until: 0.0, notes: Vec::new() }).collect();
        Self { base, lanes, lag, lit, v_all: 0.0, last_t: f64::NAN, last_note: f64::NAN, stats: Stats { lag_ms: lag * 1e3, ..Default::default() }, trace: std::env::var_os("OXIDIVE_RUNNER_TRACE").is_some() }
    }

    pub fn step(&mut self, f: &Frame, t: f64) -> Vec<usize> {
        let mut press = Vec::new();
        self.stats.ticks += 1;
        let dt = if self.last_t.is_nan() { 0.016 } else { (t - self.last_t).max(1e-4) };
        self.last_t = t;
        if f.w != self.base.w || f.h != self.base.h {
            return press;
        }
        let (lag, v_all) = (self.lag, self.v_all);
        for (li, lane) in self.lanes.iter_mut().enumerate() {
            // Rows of the lane that differ from the first picture, as runs.
            let lit = t < lane.lit_until;
            let xs: Vec<usize> = (lane.x0 + (lane.x1 - lane.x0) / 4..=lane.x1 - (lane.x1 - lane.x0) / 4).step_by(4).collect();
            let mut runs: Vec<(usize, usize)> = Vec::new();
            let mut start: Option<usize> = None;
            for y in 0..f.h {
                let masked = lit && y + 4 >= lane.ty0 && y <= lane.ty1 + 4;
                let on = !masked && xs.iter().filter(|&&x| differs(f, &self.base, x, y)).count() * 2 >= xs.len();
                match (on, start) {
                    (true, None) => start = Some(y),
                    (false, Some(s)) => {
                        if y - s >= 3 {
                            runs.push((s, y));
                        }
                        start = None;
                    }
                    _ => {}
                }
            }
            if let Some(s) = start.filter(|s| f.h - s >= 3) {
                runs.push((s, f.h));
            }
            let target = (lane.ty0 + lane.ty1) as f64 / 2.0;
            for n in &mut lane.notes {
                n.y += n.v * dt;
            }
            let mut used = vec![false; runs.len()];
            for n in &mut lane.notes {
                let tol = (n.v.abs() * dt * 0.7 + 8.0).max(10.0);
                let hit = runs.iter().enumerate().filter(|(i, r)| !used[*i] && ((r.0 + r.1) as f64 / 2.0 - n.y).abs() <= tol).min_by(|a, b| ((a.1.0 + a.1.1) as f64 / 2.0 - n.y).abs().total_cmp(&((b.1.0 + b.1.1) as f64 / 2.0 - n.y).abs()));
                if let Some((i, r)) = hit {
                    used[i] = true;
                    // A run cut by the picture's edge is still coming in.
                    if r.0 > 0 && r.1 < f.h {
                        n.y = (r.0 + r.1) as f64 / 2.0;
                        if n.t0.is_nan() {
                            (n.y0, n.t0) = (n.y, t);
                        } else if t - n.t0 >= 0.05 {
                            n.v = (n.y - n.y0) / (t - n.t0);
                        }
                    }
                    n.seen = t;
                }
            }
            for (i, r) in runs.iter().enumerate() {
                if !used[i] {
                    lane.notes.push(Note { y: (r.0 + r.1) as f64 / 2.0, y0: 0.0, t0: f64::NAN, v: v_all, seen: t, fired: false });
                }
            }
            lane.notes.retain(|n| t - n.seen < 0.25 && n.y > -50.0 && n.y < f.h as f64 + 50.0);
            for n in &mut lane.notes {
                // Only what has really moved toward the target is a note.
                let moved = !n.t0.is_nan() && (n.y - n.y0).abs() > 12.0 && t - n.t0 >= 0.05;
                if n.fired || !moved || n.v == 0.0 {
                    continue;
                }
                let left = (target - n.y) / n.v;
                if left > -0.03 {
                    self.last_note = t;
                }
                if left <= lag + dt / 2.0 && left > -0.06 {
                    n.fired = true;
                    press.push(li);
                    lane.lit_until = t + lag + self.lit + 0.03;
                    self.stats.presses += 1;
                    self.stats.notes += 1;
                    if self.stats.speed_first == 0.0 {
                        self.stats.speed_first = n.v.abs();
                    }
                    self.stats.speed_last = n.v.abs();
                    self.v_all = n.v;
                    if self.trace {
                        eprintln!("t={t:.3} lane {li} press: y={:.0} target={target:.0} v={:.0} left={left:.3} lag={lag:.3}", n.y, n.v);
                    }
                }
            }
        }
        press
    }
}

/// Play: start, learn the targets and the lag from one press per key, then
/// press each note in time. `area` is where the game is, in points.
pub fn run(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool) -> Result<Stats> {
    if cfg.keys.is_empty() {
        bail!("give the lanes' keys, left to right");
    }
    if let Some(k) = &cfg.start_key {
        host.tap(k)?;
        host.sleep(0.25);
    }
    let base = host.grab(area)?;
    let mut targets: Vec<(usize, usize, usize, usize)> = Vec::new();
    let (mut lags, mut lits) = (Vec::new(), Vec::new());
    for key in &cfg.keys {
        if cancel() {
            return Ok(Stats { ended: "stopped".into(), ..Default::default() });
        }
        // What is already different (a note coming in) is not this key's light.
        let before = host.grab(area)?;
        let skip: Vec<(usize, usize, usize, usize)> = changed_box(&before, &base, &[]).into_iter().collect();
        let t0 = host.now();
        host.tap(key)?;
        let mut found = None;
        let mut prev_t = t0;
        while host.now() - t0 < 0.35 {
            let f = host.grab(area)?;
            let t = host.now();
            if let Some(b) = changed_box(&f, &base, &skip) {
                found = Some((b, (t + prev_t) / 2.0));
                break;
            }
            prev_t = t;
        }
        let Some((b, t_on)) = found else {
            bail!("pressing {key:?} lit nothing on screen: this reflex needs a game that shows each key press at its target (if the game is in plain view: the page needs keyboard focus, and the app running this needs Screen Recording permission, System Settings > Privacy & Security)");
        };
        lags.push(t_on - t0);
        // Wait for the light to go out, and note how long it stays.
        loop {
            let f = host.grab(area)?;
            let t = host.now();
            if changed_box(&f, &base, &skip).is_none() || t - t_on > 0.6 {
                lits.push(t - t_on);
                break;
            }
        }
        targets.push(b);
    }
    targets.sort_by_key(|t| t.0);
    if targets.windows(2).any(|w| w[1].0 < w[0].2) {
        bail!("two keys lit the same place: check the keys and their order");
    }
    lags.sort_by(|a, b| a.total_cmp(b));
    lits.sort_by(|a, b| a.total_cmp(b));
    let lag = lags[lags.len() / 2].clamp(0.005, 0.25);
    let lit = lits[lits.len() / 2].clamp(0.02, 0.6);
    // Watch only the lanes: a strip from the first to the last, full height.
    let k = base.w as f64 / area.2.max(1.0);
    let (sx0, sx1) = (targets[0].0.saturating_sub(4), (targets[targets.len() - 1].2 + 4).min(base.w - 1));
    let strip = (area.0 + sx0 as f64 / k, area.1, (sx1 - sx0) as f64 / k, area.3);
    let sbase = host.grab(strip)?;
    let k2 = sbase.w as f64 / (sx1 - sx0).max(1) as f64;
    let local: Vec<(usize, usize, usize, usize)> = targets.iter().map(|t| (((t.0 - sx0) as f64 * k2) as usize, (t.1 as f64 * k2) as usize, (((t.2 - sx0) as f64 * k2) as usize).min(sbase.w - 1), (t.3 as f64 * k2) as usize)).collect();
    let mut tp = Tapper::new(sbase, &local, lag, lit);
    if tp.trace {
        eprintln!("targets={targets:?} lag={lag:.3} lit={lit:.3} strip={strip:?}");
    }
    let t0 = host.now();
    let mut ended = "time up";
    loop {
        let t = host.now();
        if t - t0 > cfg.max_secs {
            break;
        }
        if cancel() {
            ended = "stopped";
            break;
        }
        if !tp.last_note.is_nan() && t - tp.last_note > cfg.quiet_secs {
            ended = "no more notes";
            break;
        }
        let f = host.grab(strip)?;
        let t = host.now();
        for lane in tp.step(&f, t) {
            host.tap(&cfg.keys[lane])?;
        }
    }
    let mut s = tp.stats.clone();
    s.secs = host.now() - t0;
    s.tick_ms = s.secs * 1e3 / s.ticks.max(1) as f64;
    s.lag_ms = lag * 1e3;
    s.ended = ended.into();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small four-lane tap game drawn in memory: a target lights for six
    /// frames when its key lands (two frames late); pictures are one frame old.
    struct Game {
        t: f64,
        /// (time it is due on the target, lane, hit).
        notes: Vec<(f64, usize, bool)>,
        keys: Vec<(f64, usize)>,
        lit: [f64; 4],
        errs: Vec<f64>,
        stray: usize,
        old: Option<Frame>,
    }

    const W: usize = 320;
    const H: usize = 300;
    const DT: f64 = 1.0 / 60.0;
    const TARGET: f64 = 250.0;

    impl Game {
        fn speed(due: f64) -> f64 {
            240.0 + due * 12.0
        }
        fn tick(&mut self) {
            self.t += DT;
            let due: Vec<usize> = self.keys.iter().filter(|k| k.0 <= self.t).map(|k| k.1).collect();
            self.keys.retain(|k| k.0 > self.t);
            for lane in due {
                self.lit[lane] = self.t + 6.0 * DT;
                let t = self.t;
                match self.notes.iter_mut().filter(|n| n.1 == lane && !n.2 && (n.0 - t).abs() < 0.12).min_by(|a, b| (a.0 - t).abs().total_cmp(&(b.0 - t).abs())) {
                    Some(n) => {
                        n.2 = true;
                        self.errs.push(t - n.0);
                    }
                    None => self.stray += 1,
                }
            }
        }
        fn draw(&self) -> Frame {
            let mut data = vec![30u8; W * H * 4];
            let mut rect = |x0: f64, y0: f64, x1: f64, y1: f64, c: u8| {
                for y in (y0.max(0.0) as usize)..(y1.min(H as f64).max(0.0) as usize) {
                    for x in (x0 as usize)..(x1 as usize) {
                        data[(y * W + x) * 4..(y * W + x) * 4 + 3].copy_from_slice(&[c, c, c]);
                    }
                }
            };
            for lane in 0..4 {
                let x = 20.0 + lane as f64 * 70.0;
                rect(x + 5.0, TARGET - 12.0, x + 65.0, TARGET + 12.0, if self.lit[lane] > self.t { 250 } else { 70 });
            }
            for n in self.notes.iter().filter(|n| !n.2) {
                let y = TARGET - (n.0 - self.t) * Self::speed(n.0);
                if y > -10.0 && y < H as f64 + 10.0 {
                    let x = 20.0 + n.1 as f64 * 70.0;
                    rect(x + 12.0, y - 7.0, x + 58.0, y + 7.0, 200);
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
        fn tap(&mut self, key: &str) -> Result<()> {
            if let Some(lane) = ["d", "f", "j", "k"].iter().position(|k| *k == key) {
                self.keys.push((self.t + 2.0 * DT, lane));
            }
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
    fn hits_every_note_on_time_as_they_speed_up() {
        let mut notes = Vec::new();
        let (mut t, mut seed) = (4.0, 9u64);
        while t < 20.0 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            notes.push((t, ((seed >> 33) % 4) as usize, false));
            t += if (seed >> 40) % 3 == 0 { 0.2 } else { 0.4 };
        }
        let total = notes.len();
        let mut g = Game { t: 0.0, notes, keys: Vec::new(), lit: [0.0; 4], errs: Vec::new(), stray: 0, old: None };
        let cfg = Config { keys: ["d", "f", "j", "k"].map(String::from).to_vec(), max_secs: 30.0, quiet_secs: 2.0, ..Default::default() };
        let s = run(&mut g, &cfg, (0.0, 0.0, W as f64, H as f64), &|| false).unwrap();
        // Four strays are the four presses that found the targets.
        assert_eq!((g.errs.len(), g.stray), (total, 4), "{s:?}");
        let worst = g.errs.iter().fold(0.0f64, |m, e| m.max(e.abs()));
        assert!(worst < 0.035, "worst timing error {worst:.3} s: {s:?}");
        assert_eq!(s.ended, "no more notes");
    }
}
