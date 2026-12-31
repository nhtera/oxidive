//! A local player for games steered by four keys on a board of cells: a worm
//! that never stops and must reach things without touching a wall or itself.
//! A planner's answer takes many of its steps, so the planner only names the
//! thing to collect; the Mac looks, finds the way and presses. Nothing about
//! the game is assumed:
//!   1. The first two steps of the worm show the cell size, where the cells
//!      lie, the ground's colours and the heading.
//!   2. Each cell is ground, the thing to collect, the worm, or something to
//!      keep away from. Lines between cells (a frame, thin walls) are read too.
//!   3. After every step: the shortest way that leaves room to go on, and one
//!      press when it turns.
//!
//! A worm that glides instead of stepping is not covered: it says so.
use anyhow::{Result, bail};
use std::collections::{HashMap, HashSet, VecDeque};

use crate::runner::{Host, Rect};
use crate::vision::Frame;

type Rgb = [u8; 3];
type Cell = (i32, i32);

#[derive(Clone, Debug)]
pub struct Config {
    /// Up, down, left, right.
    pub keys: [String; 4],
    pub start_key: Option<String>,
    /// The colour of what is to be collected. None = the rarest thing.
    pub target: Option<Rgb>,
    /// Stop after this many. 0 = play until the game is over.
    pub count: usize,
    pub max_secs: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self { keys: ["up", "down", "left", "right"].map(String::from), start_key: None, target: None, count: 0, max_secs: 300.0 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Stats {
    pub secs: f64,
    pub eaten: usize,
    pub steps: usize,
    pub turns: usize,
    pub tick_ms: f64,
    pub step_ms: f64,
    pub ended: String,
}

const DIRS: [Cell; 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];

fn px(f: &Frame, x: usize, y: usize) -> Rgb {
    let p = &f.data[(y * f.w + x) * 4..];
    if f.bgra { [p[2], p[1], p[0]] } else { [p[0], p[1], p[2]] }
}
fn far(a: Rgb, b: Rgb) -> i32 {
    (0..3).map(|i| (a[i] as i32 - b[i] as i32).abs()).sum()
}
fn add(a: Cell, b: Cell) -> Cell {
    (a.0 + b.0, a.1 + b.1)
}

/// Colours as a few groups with their share, the largest first.
fn groups(px: impl Iterator<Item = Rgb>) -> Vec<(Rgb, f64)> {
    let mut g: Vec<(Rgb, usize)> = Vec::new();
    let mut n = 0;
    for p in px {
        n += 1;
        match g.iter().position(|g| far(g.0, p) <= 36) {
            Some(i) => g[i].1 += 1,
            None if g.len() < 48 => g.push((p, 1)),
            None => {}
        }
    }
    g.sort_by_key(|g| std::cmp::Reverse(g.1));
    g.into_iter().map(|(c, k)| (c, k as f64 / n.max(1) as f64)).collect()
}

/// A patch that turned from ground into something: centre and size in pixels.
#[derive(Clone, Copy, Debug)]
struct Lit {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// The patches that came up on the ground between two pictures, and the
/// ground's colours around them.
fn lit(a: &Frame, b: &Frame, ground: &mut Vec<Rgb>) -> Vec<Lit> {
    let (w, h) = (b.w, b.h);
    let changed: Vec<bool> = (0..w * h).map(|i| far(px(a, i % w, i / w), px(b, i % w, i / w)) > 60).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for i in (0..w * h).filter(|&i| changed[i]) {
        (x0, y0, x1, y1) = (x0.min(i % w), y0.min(i / w), x1.max(i % w), y1.max(i / w));
    }
    if x1 < x0 {
        return Vec::new();
    }
    // The ground is what the changed places turn from or into and what is
    // common around them; the worm is only a few cells of that.
    let m = 4 * (x1 - x0).max(y1 - y0).max(8);
    let (ax, ay, bx, by) = (x0.saturating_sub(m), y0.saturating_sub(m), (x1 + m).min(w - 1), (y1 + m).min(h - 1));
    let around = groups((ay..=by).step_by(3).flat_map(|y| (ax..=bx).step_by(3).map(move |x| (x, y))).map(|(x, y)| px(b, x, y)));
    let turned = groups((0..w * h).filter(|&i| changed[i]).flat_map(|i| [px(a, i % w, i / w), px(b, i % w, i / w)]));
    for (c, _) in around.iter().filter(|g| g.1 >= 0.12) {
        if turned.iter().any(|t| t.1 >= 0.1 && far(t.0, *c) <= 50) && !ground.iter().any(|g| far(*g, *c) <= 36) {
            ground.push(*c);
        }
    }
    // From ground, or a glow on it, into something.
    let from_ground = |p: Rgb| ground.iter().map(|g| far(*g, p)).min().unwrap_or(0);
    let mut on: Vec<bool> = (0..w * h).map(|i| {
        let now = if changed[i] { from_ground(px(b, i % w, i / w)) } else { 0 };
        now > 50 && from_ground(px(a, i % w, i / w)) <= (now / 2).max(50)
    }).collect();
    let mut out = Vec::new();
    for s in 0..w * h {
        if !on[s] {
            continue;
        }
        on[s] = false;
        let (mut patch, mut k) = (vec![s], 0);
        while k < patch.len() {
            let (x, y) = (patch[k] % w, patch[k] / w);
            k += 1;
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < w && ny < h && on[ny * w + nx] {
                    on[ny * w + nx] = false;
                    patch.push(ny * w + nx);
                }
            }
        }
        // Without the faint glow that may lie around it.
        let off = |i: usize| from_ground(px(b, i % w, i / w));
        let mut offs: Vec<i32> = patch.iter().map(|i| off(*i)).collect();
        offs.sort_unstable();
        let least = offs[offs.len() * 9 / 10] / 2;
        let (mut n, mut sx, mut sy) = (0usize, 0usize, 0usize);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for i in patch.into_iter().filter(|i| off(*i) >= least) {
            let (x, y) = (i % w, i / w);
            (n, sx, sy) = (n + 1, sx + x, sy + y);
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        }
        let (bw, bh) = ((x1 - x0 + 1) as f64, (y1 - y0 + 1) as f64);
        if bw >= 4.0 && bh >= 4.0 && n as f64 >= 0.5 * bw * bh && (0.6..=1.7).contains(&(bw / bh)) {
            out.push(Lit { x: sx as f64 / n as f64, y: sy as f64 / n as f64, w: bw, h: bh });
        }
    }
    out
}

/// Two patches one step apart: the heading and the length of the step.
fn step_of(a: &Lit, b: &Lit) -> Option<(Cell, f64)> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let size = (b.w + b.h) / 2.0;
    let (along, across) = (dx.abs().max(dy.abs()), dx.abs().min(dy.abs()));
    if across > 0.2 * size || !(0.85 * size..=1.9 * size).contains(&along) || (a.w - b.w).abs().max((a.h - b.h).abs()) > 0.25 * size {
        return None;
    }
    Some((if dx.abs() > dy.abs() { (dx.signum() as i32, 0) } else { (0, dy.signum() as i32) }, along))
}

/// The cell size near `guess` at which the edges in the picture repeat best.
/// With few edges the guess, right to a fraction of a pixel, counts for more.
fn pitch(edges: &[f64], at: f64, guess: f64) -> f64 {
    let score = |p: f64| {
        let mut bins = [0.0f64; 40];
        for (i, e) in edges.iter().enumerate().filter(|e| *e.1 > 0.0) {
            let k = ((i as f64 - at) / p).rem_euclid(1.0) * 40.0;
            bins[k as usize % 40] += e;
        }
        (0..40).map(|i| (bins[i] + 0.5 * (bins[(i + 1) % 40] + bins[(i + 39) % 40])).powi(2)).sum::<f64>() * (1.0 - 0.5 * ((p - guess) / (guess * 0.025).max(0.35)).powi(2))
    };
    let r = (guess * 0.025).max(0.35);
    let mut best = (score(guess), guess);
    for i in -40..=40 {
        let p = guess + r * i as f64 / 40.0;
        let s = score(p);
        if s > best.0 * 1.0001 {
            best = (s, p);
        }
    }
    best.1
}

struct Grid {
    x: f64,
    y: f64,
    pw: f64,
    ph: f64,
    /// Cells wholly in the picture, inclusive.
    lo: Cell,
    hi: Cell,
}

impl Grid {
    /// Cell (0, 0) is centred on `at`.
    fn new(f: &Frame, at: (f64, f64), step: f64, ratio: f64) -> Self {
        let (mut ex, mut ey) = (vec![0.0; f.w], vec![0.0; f.h]);
        for y in (1..f.h).step_by(2) {
            for x in 1..f.w {
                if far(px(f, x, y), px(f, x - 1, y)) > 14 {
                    ex[x] += 1.0;
                }
            }
        }
        for x in (1..f.w).step_by(2) {
            for y in 1..f.h {
                if far(px(f, x, y), px(f, x, y - 1)) > 14 {
                    ey[y] += 1.0;
                }
            }
        }
        let (pw, ph) = (pitch(&ex, at.0, step), pitch(&ey, at.1, step * ratio));
        let mut g = Self { x: at.0, y: at.1, pw, ph, lo: (0, 0), hi: (0, 0) };
        g.span(f);
        g
    }
    fn span(&mut self, f: &Frame) {
        let range = |c: f64, p: f64, n: usize| (-((c - 0.45 * p) / p).floor() as i32, ((n as f64 - 1.0 - c - 0.45 * p) / p).floor() as i32);
        let ((lx, hx), (ly, hy)) = (range(self.x, self.pw, f.w), range(self.y, self.ph, f.h));
        (self.lo, self.hi) = ((lx, ly), (hx, hy));
    }
    fn holds(&self, c: Cell) -> bool {
        c.0 >= self.lo.0 && c.0 <= self.hi.0 && c.1 >= self.lo.1 && c.1 <= self.hi.1
    }
    fn cells(&self) -> impl Iterator<Item = Cell> + use<> {
        let (lo, hi) = (self.lo, self.hi);
        (lo.1..=hi.1).flat_map(move |y| (lo.0..=hi.0).map(move |x| (x, y)))
    }
    fn at(&self, f: &Frame, x: f64, y: f64) -> Rgb {
        let at = |c: f64, o: f64, p: f64, n: usize| ((o + c * p).round().max(0.0) as usize).min(n - 1);
        px(f, at(x, self.x, self.pw, f.w), at(y, self.y, self.ph, f.h))
    }
    /// What lies in a cell: None is bare ground, else its colour.
    fn thing(&self, f: &Frame, ground: &[Rgb], c: Cell) -> Option<Rgb> {
        let (mut own, mut middle) = (Vec::<(i32, Rgb)>::new(), 0);
        for (i, j) in (-3i32..=3).flat_map(|i| (-3i32..=3).map(move |j| (i, j))) {
            let p = self.at(f, c.0 as f64 + i as f64 * 0.1, c.1 as f64 + j as f64 * 0.1);
            let off = ground.iter().map(|g| far(*g, p)).min().unwrap_or(0);
            if off > 60 {
                own.push((off, p));
                middle += (i.abs() <= 1 && j.abs() <= 1) as usize;
            }
        }
        if own.len() < 5 {
            return None;
        }
        // Its colour is that of its clearest half, not of its soft edge.
        own.sort_by_key(|o| std::cmp::Reverse(o.0));
        own.truncate(own.len().div_ceil(2));
        // The glow of a thing beside it: faint, and not in the middle.
        if middle < 4 && own[own.len() / 2].0 < 200 {
            return None;
        }
        Some([0, 1, 2].map(|k| (own.iter().map(|o| o.1[k] as usize).sum::<usize>() / own.len()) as u8))
    }
    /// The strongest foreign colour on the way from a cell to its neighbour.
    fn between(&self, f: &Frame, ground: &[Rgb], c: Cell, d: Cell) -> Option<Rgb> {
        let n = (self.pw.max(self.ph) * 1.5) as i32;
        // How far the clearest place stands out from the faintest: a glow
        // along the whole way is no line.
        let line = |off: f64| {
            let way = (0..=n).map(|i| {
                let t = i as f64 / n as f64;
                let p = self.at(f, c.0 as f64 + d.0 as f64 * t + d.1 as f64 * off, c.1 as f64 + d.1 as f64 * t + d.0 as f64 * off);
                (ground.iter().map(|g| far(*g, p)).min().unwrap_or(0), p)
            });
            let least = way.clone().map(|p| p.0).min().unwrap_or(0);
            way.max_by_key(|p| p.0).map_or((0, [0; 3]), |p| (p.0 - least, p.1))
        };
        let weakest = [-0.2, 0.0, 0.2].map(line).into_iter().min_by_key(|p| p.0)?;
        (weakest.0 > 55).then_some(weakest.1)
    }
}

/// The board as it is played: cells, the worm and what it is after.
struct Pilot {
    grid: Grid,
    ground: Vec<Rgb>,
    target: Rgb,
    /// The colours of the head and the neck.
    own: Vec<Rgb>,
    /// The worm has the colour of what it is after.
    alike: bool,
    things: HashMap<Cell, Rgb>,
    /// Pairs of cells with a line between them.
    fence: HashSet<(Cell, Cell)>,
    /// The head first; with the order the head was seen to go.
    worm: VecDeque<Cell>,
    /// Cells of the worm from before it was followed: when they fall free is
    /// not known.
    old: HashSet<Cell>,
    dir: Cell,
    pressed: Option<Cell>,
    eaten: usize,
    steps: usize,
    lost: usize,
    /// What was eaten last, and at which step.
    meal: (HashSet<Cell>, usize),
    /// Half the head's width and height.
    half: (f64, f64),
    /// The board's ends are known from its own cells.
    fitted: bool,
    /// The grid as first measured, that of the fences, and for each axis the
    /// sums of where the head was seen: n, cell, cell², off, cell × off.
    first: [(f64, f64); 2],
    fenced: [(f64, f64); 2],
    seen: [[f64; 5]; 2],
}

#[derive(PartialEq, Debug)]
enum Seen {
    Same,
    Step,
    Lost,
    Other,
}

impl Pilot {
    fn new(f: &Frame, ground: Vec<Rgb>, head: &Lit, dir: Cell, step: f64, want: Option<Rgb>) -> Result<Self> {
        // In small cells a pixel more or less is how the worm is drawn, not
        // the shape of a cell.
        let ratio = if (head.h - head.w).abs() > (0.12 * head.w).max(2.5) { head.h / head.w } else { 1.0 };
        let (step, ratio) = if dir.0 == 0 { (step / ratio, ratio) } else { (step, ratio) };
        let grid = Grid::new(f, (head.x, head.y), step, ratio);
        let mut p = Self { grid, ground, target: [0; 3], own: Vec::new(), alike: false, things: HashMap::new(), fence: HashSet::new(), worm: VecDeque::from([(0, 0)]), old: HashSet::new(), dir, pressed: None, eaten: 0, steps: 0, lost: 0, meal: (HashSet::new(), 0), half: (head.w / 2.0, head.h / 2.0), fitted: false, first: [(0.0, 0.0); 2], fenced: [(0.0, 0.0); 2], seen: [[0.0; 5]; 2] };
        p.first = [(p.grid.x, p.grid.pw), (p.grid.y, p.grid.ph)];
        p.fenced = p.first;
        p.things = p.read(f);
        p.fit_to_chequers(f);
        // The worm: what joins on to the head in the head's or the neck's colour.
        let neck = (-dir.0, -dir.1);
        let own: Vec<Rgb> = [(0, 0), neck].iter().filter_map(|c| p.things.get(c).copied()).collect();
        let mut todo = VecDeque::from([(0, 0)]);
        while let Some(c) = todo.pop_front() {
            for d in DIRS {
                let n = add(c, d);
                if !p.worm.contains(&n) && p.things.get(&n).is_some_and(|t| own.iter().any(|o| far(*o, *t) <= 50)) {
                    p.worm.push_back(n);
                    p.old.insert(n);
                    todo.push_back(n);
                }
            }
        }
        // The thing to collect: nearest to the named colour, and rare.
        // Only on the board: text beside it is no food.
        p.find_fences(f);
        let mut board = HashSet::from([(0, 0)]);
        let mut todo = vec![(0, 0)];
        while let Some(c) = todo.pop() {
            for n in DIRS.map(|d| add(c, d)) {
                if p.grid.holds(n) && !p.fence.contains(&(c, n)) && board.insert(n) && (p.worm.contains(&n) || !p.things.contains_key(&n)) {
                    todo.push(n);
                }
            }
        }
        let rest: Vec<Rgb> = p.things.iter().filter(|(c, _)| board.contains(c) && !p.worm.contains(c)).map(|t| *t.1).collect();
        let best = rest.iter().min_by_key(|c| rest.iter().filter(|o| far(**o, **c) <= 60).count() as i32 * 12 + want.map_or(0, |w| far(w, **c)));
        let Some(&t) = best else { bail!("the worm is found, but nothing to collect is on the board") };
        if want.is_some_and(|w| far(w, t) > 260 || far(w, t) > 90 && own.iter().any(|o| far(w, *o) < 60)) {
            let seen: Vec<String> = groups(rest.into_iter()).iter().take(4).map(|g| format!("#{:02x}{:02x}{:02x}", g.0[0], g.0[1], g.0[2])).collect();
            bail!("the worm is found, but nothing on the board has the colour of what is to be collected; there is {}", seen.join(", "));
        }
        p.target = t;
        p.alike = own.iter().any(|o| far(*o, t) <= 90);
        p.own = own;
        Ok(p)
    }
    fn read(&self, f: &Frame) -> HashMap<Cell, Rgb> {
        self.grid.cells().filter_map(|c| self.grid.thing(f, &self.ground, c).map(|t| (c, t))).collect()
    }
    /// A chequered board without a frame: one of its two colours lies nowhere
    /// else, and never beside itself. Its cells show how far the board goes.
    fn fit_to_chequers(&mut self, f: &Frame) {
        // The mean colour of each bare cell: the two may differ by a shade only.
        let mean = |c: Cell| {
            let mut sum = [0u32; 3];
            for (i, j) in (-2..=2).flat_map(|i| (-2..=2).map(move |j| (i, j))) {
                let p = self.grid.at(f, c.0 as f64 + i as f64 * 0.15, c.1 as f64 + j as f64 * 0.15);
                (0..3).for_each(|k| sum[k] += p[k] as u32);
            }
            sum.map(|v| (v / 25) as u8)
        };
        let bare: HashMap<Cell, Rgb> = self.grid.cells().filter(|c| !self.things.contains_key(c)).map(|c| (c, mean(c))).collect();
        let two = [0, 1].map(|odd| {
            let near: Vec<Rgb> = bare.iter().filter(|(c, _)| c.0.abs() <= 4 && c.1.abs() <= 4 && (c.0 + c.1).rem_euclid(2) == odd).map(|c| *c.1).collect();
            groups(near.into_iter()).first().map_or([0; 3], |g| g.0)
        });
        if far(two[0], two[1]) < 10 {
            return;
        }
        let kind: HashMap<Cell, usize> = bare.iter().map(|(c, p)| (*c, (far(*p, two[1]) < far(*p, two[0])) as usize)).collect();
        for g in 0..2 {
            let own: Vec<Cell> = kind.iter().filter(|k| *k.1 == g).map(|k| *k.0).collect();
            let beside = own.iter().filter(|c| kind.get(&add(**c, (1, 0))) == Some(&g) || kind.get(&add(**c, (0, 1))) == Some(&g)).count();
            if own.len() >= 12 && beside * 20 <= own.len() {
                let ends = |v: Vec<i32>| (v.iter().copied().min().unwrap_or(0), v.iter().copied().max().unwrap_or(0));
                let (x, y) = (ends(own.iter().map(|c| c.0).collect()), ends(own.iter().map(|c| c.1).collect()));
                (self.grid.lo, self.grid.hi) = ((x.0, y.0), (x.1, y.1));
                self.fitted = true;
                self.things.retain(|c, _| c.0 >= x.0 && c.0 <= x.1 && c.1 >= y.0 && c.1 <= y.1);
                return;
            }
        }
    }
    /// Two steps tell the size of a cell to a tenth of a pixel, which is half a
    /// cell at the far end of a wide board: the way the head went tells it
    /// better, the further it goes.
    fn refine(&mut self, f: &Frame) {
        let (head, dir) = (self.worm[0], self.dir);
        let own = |p: Rgb| self.own.iter().any(|o| far(*o, p) <= 90);
        // How far the worm's colour goes from the middle of the head.
        let run = |from: (f64, f64), d: (f64, f64), end: f64| {
            let at = |k: usize| (from.0 + d.0 * k as f64 * 0.5, from.1 + d.1 * k as f64 * 0.5);
            let on = |k: &usize| {
                let (x, y) = at(*k);
                x >= 0.0 && y >= 0.0 && x < f.w as f64 && y < f.h as f64 && own(px(f, x as usize, y as usize))
            };
            Some((0..).take_while(on).last()? as f64 * 0.5).filter(|r| *r < end)
        };
        let mid = (self.grid.x + head.0 as f64 * self.grid.pw + 0.5, self.grid.y + head.1 as f64 * self.grid.ph + 0.5);
        let (along, across) = if dir.0 != 0 { (0, 1) } else { (1, 0) };
        let (p, half, sign) = ([self.grid.pw, self.grid.ph], [self.half.0, self.half.1], (dir.0 + dir.1) as f64);
        let (d, side) = ((dir.0 as f64, dir.1 as f64), (dir.1.abs() as f64, dir.0.abs() as f64));
        let mut off = [None; 2];
        if let (Some(a), Some(b)) = (run(mid, side, 0.9 * p[across]), run(mid, (-side.0, -side.1), 0.9 * p[across])) {
            off[across] = Some((a - b) / 2.0);
        }
        off[along] = run(mid, d, 1.2 * p[along]).map(|r| sign * (r - half[along]));
        for (k, c) in [head.0, head.1].into_iter().enumerate() {
            let now = [(self.grid.x, self.grid.pw), (self.grid.y, self.grid.ph)][k];
            let Some(o) = off[k].filter(|o| o.abs() < 0.6 * now.1) else { continue };
            let (n, o) = (c as f64, o + now.0 - self.first[k].0 + c as f64 * (now.1 - self.first[k].1));
            for (sum, v) in self.seen[k].iter_mut().zip([1.0, n, n * n, o, n * o]) {
                *sum += v;
            }
            // Least squares; the first measure counts as good to half a pixel
            // in place and an eighth of one in size.
            let [a, b, c, u, v] = self.seen[k];
            let (a, c) = (a + 1.0, c + 16.0);
            let det = a * c - b * b;
            let (at, by) = ((c * u - b * v) / det, (a * v - b * u) / det);
            let new = (self.first[k].0 + at, self.first[k].1 + by);
            if k == 0 { (self.grid.x, self.grid.pw) = new } else { (self.grid.y, self.grid.ph) = new }
        }
        // Moved by a fifth of a cell somewhere: what lies where is read anew.
        let now = [(self.grid.x, self.grid.pw), (self.grid.y, self.grid.ph)];
        let ends = [(self.grid.lo.0, self.grid.hi.0), (self.grid.lo.1, self.grid.hi.1)];
        let shift = |k: usize| [ends[k].0, ends[k].1].map(|c| ((now[k].0 - self.fenced[k].0 + c as f64 * (now[k].1 - self.fenced[k].1)) / now[k].1).abs()).into_iter().fold(0.0, f64::max);
        if shift(0).max(shift(1)) > 0.2 {
            if !self.fitted {
                self.grid.span(f);
            }
            self.things = self.read(f);
            self.fence.clear();
            self.find_fences(f);
            self.fenced = now;
        }
    }
    /// Lines between bare cells, unless every cell is drawn with one.
    fn find_fences(&mut self, f: &Frame) {
        // Judged around the worm: the board may be a small part of the picture.
        let near = |c: &Cell| c.0.abs() <= 6 && c.1.abs() <= 6;
        let (mut all, mut lines) = (0usize, Vec::new());
        for c in self.grid.cells() {
            for d in [(1, 0), (0, 1)] {
                let n = add(c, d);
                if self.grid.holds(n) && !self.things.contains_key(&c) && !self.things.contains_key(&n) {
                    all += near(&c) as usize;
                    if let Some(p) = self.grid.between(f, &self.ground, c, d) {
                        lines.push((c, n, p));
                    }
                }
            }
        }
        let common = groups(lines.iter().filter(|l| near(&l.0)).map(|l| l.2)).first().copied().filter(|g| g.1 * lines.iter().filter(|l| near(&l.0)).count() as f64 > 0.4 * all as f64);
        lines.retain(|l| common.is_none_or(|g| far(g.0, l.2) > 60));
        // A line beside a thing: told by the colour the others have.
        if let Some(colour) = groups(lines.iter().map(|l| l.2)).first().map(|g| g.0) {
            for c in self.grid.cells() {
                for d in [(1, 0), (0, 1)] {
                    let n = add(c, d);
                    let thing = |c: &Cell| self.things.contains_key(c);
                    if self.grid.holds(n) && (thing(&c) || thing(&n)) && !self.worm.contains(&c) && !self.worm.contains(&n) && self.line_of(f, colour, c, d) {
                        lines.push((c, n, colour));
                    }
                }
            }
        }
        // Lines on all four sides of one thing are its own outline or glow.
        let beside = |c: Cell, lines: &[(Cell, Cell, Rgb)]| lines.iter().filter(|l| l.0 == c || l.1 == c).count();
        let boxed: Vec<Cell> = self.things.keys().filter(|c| beside(**c, &lines) == 4).copied().collect();
        lines.retain(|l| !boxed.contains(&l.0) && !boxed.contains(&l.1));
        // A frame passes behind the worm and the things too: close its gaps.
        let mut runs: HashMap<(bool, i32), (i32, i32, usize)> = HashMap::new();
        for (a, b, _) in &lines {
            let (key, i) = if a.1 == b.1 { ((true, a.0), a.1) } else { ((false, a.1), a.0) };
            let r = runs.entry(key).or_insert((i, i, 0));
            *r = (r.0.min(i), r.1.max(i), r.2 + 1);
            self.fence.insert((*a, *b));
            self.fence.insert((*b, *a));
        }
        for ((upright, k), (lo, hi, n)) in runs {
            if n >= 6 && n as f64 >= 0.7 * (hi - lo + 1) as f64 {
                for i in lo..=hi {
                    let (a, b) = if upright { ((k, i), (k + 1, i)) } else { ((i, k), (i, k + 1)) };
                    // Between two bare cells a gap is a way through.
                    if !self.things.contains_key(&a) && !self.things.contains_key(&b) {
                        continue;
                    }
                    self.fence.insert((a, b));
                    self.fence.insert((b, a));
                }
            }
        }
    }
    /// Whether a line of this colour runs just where two cells meet.
    fn line_of(&self, f: &Frame, colour: Rgb, c: Cell, d: Cell) -> bool {
        (-8..=8).any(|i| {
            (-2..=2).all(|j| {
                let (t, off) = (0.5 + i as f64 * 0.02, j as f64 * 0.15);
                far(self.grid.at(f, c.0 as f64 + d.0 as f64 * t + d.1 as f64 * off, c.1 as f64 + d.1 as f64 * t + d.0 as f64 * off), colour) <= 75
            })
        })
    }
    fn is_target(&self, things: &HashMap<Cell, Rgb>, c: Cell) -> bool {
        !self.worm.contains(&c) && things.get(&c).is_some_and(|t| far(*t, self.target) <= 90)
    }

    fn see(&mut self, f: &Frame) -> Seen {
        let now = self.read(f);
        let mut was = std::mem::replace(&mut self.things, now);
        let turned = self.grid.cells().filter(|c| was.contains_key(c) != self.things.contains_key(c)).count();
        if turned as f64 > 0.25 * self.grid.cells().count() as f64 {
            return Seen::Other;
        }
        let mut new: Vec<Cell> = self.things.keys().filter(|c| !was.contains_key(c)).copied().collect();
        let gone = self.worm.iter().any(|c| !self.things.contains_key(c));
        let mut moved = false;
        // In one colour a new thing beside the head would pass for its next step.
        for _ in 0..if self.alike { 1 } else { 3 } {
            let head = self.worm[0];
            let ahead: Vec<Cell> = self.pressed.into_iter().chain([self.dir]).collect();
            // Onto the thing it is after: that cell was full before, too.
            // A step into a bare cell ahead comes first.
            // What came up beside the head in another colour is not the worm.
            let worms = |c: &Cell| self.things.get(c).is_some_and(|t| self.own.iter().any(|o| far(*o, *t) <= 150 && (self.alike || far(*o, *t) < far(self.target, *t))));
            let stepped = ahead.iter().any(|d| new.contains(&add(head, *d)) && worms(&add(head, *d)));
            let ate = ahead.iter().copied().filter(|_| !stepped).find(|d| {
                let n = add(head, *d);
                !self.worm.contains(&n) && was.get(&n).is_some_and(|t| far(*t, self.target) <= 90) && self.things.get(&n).is_some_and(|t| far(*t, was[&n]) > 60 || new.iter().any(|c| *c != n && self.is_target(&self.things, *c)))
            });
            let onto = |d: &Cell| {
                let n = add(head, *d);
                new.contains(&n) && !self.worm.contains(&n) && worms(&n)
            };
            let Some(d) = ate.or_else(|| ahead.iter().copied().find(onto)).or_else(|| DIRS.into_iter().find(onto)) else { break };
            if ate.is_some() {
                // A thing that lies over the edge of two cells is one meal.
                let n = add(head, d);
                let again = self.meal.0.contains(&n) && self.steps - self.meal.1 <= 4;
                self.eaten += !again as usize;
                let (mut all, mut todo) = (HashSet::from([n]), vec![n]);
                while let Some(c) = todo.pop() {
                    todo.extend(DIRS.map(|d| add(c, d)).into_iter().filter(|c| was.contains_key(c) && !self.worm.contains(c) && all.len() < 16 && all.insert(*c)));
                }
                self.meal = (all, self.steps);
                // All of a meal of several cells is gone with its first.
                let mut meal = vec![add(head, d)];
                while let Some(c) = meal.pop() {
                    was.remove(&c);
                    meal.extend(DIRS.map(|d| add(c, d)).iter().filter(|c| was.get(c).is_some_and(|t| far(*t, self.target) <= 90)));
                }
                new = self.things.keys().filter(|c| !was.contains_key(c)).copied().collect();
            }
            self.worm.push_front(add(head, d));
            self.dir = d;
            self.pressed = None;
            self.steps += 1;
            moved = true;
        }
        let (head, things) = (self.worm[0], &self.things);
        self.worm.retain(|c| *c == head || things.contains_key(c));
        self.old.retain(|c| things.contains_key(c));
        if moved {
            self.lost = 0;
            self.refine(f);
            return Seen::Step;
        }
        if gone {
            self.lost += 1;
            if self.lost >= 3 {
                return Seen::Lost;
            }
        }
        Seen::Same
    }

    /// When each cell of a worm falls free, in steps.
    fn frees<'a>(&self, worm: impl Iterator<Item = &'a Cell>, len: usize) -> HashMap<Cell, usize> {
        worm.enumerate().map(|(i, c)| (*c, if self.old.contains(c) { usize::MAX } else { len + 1 - i.min(len) })).collect()
    }
    /// Every cell that can be reached, with the cell before it, in order.
    fn reach(&self, from: Cell, heading: Cell, frees: &HashMap<Cell, usize>, shy: &HashSet<Cell>) -> (Vec<Cell>, HashMap<Cell, Cell>) {
        let (mut order, mut back) = (vec![from], HashMap::<Cell, Cell>::new());
        let mut steps = HashMap::from([(from, 0usize)]);
        let mut i = 0;
        while i < order.len() {
            let c = order[i];
            i += 1;
            let t = steps[&c] + 1;
            let first = if c == from { heading } else { (c.0 - back[&c].0, c.1 - back[&c].1) };
            for d in [first].into_iter().chain(DIRS.into_iter().filter(|d| *d != first)) {
                let n = add(c, d);
                if steps.contains_key(&n) || !self.grid.holds(n) || self.fence.contains(&(c, n)) || (c == from && d == (-heading.0, -heading.1)) || (t > 2 && shy.contains(&n)) {
                    continue;
                }
                let free = match frees.get(&n) {
                    Some(k) => t > *k,
                    None => !self.things.contains_key(&n) || self.worm.contains(&n) || self.is_target(&self.things, n),
                };
                if free {
                    steps.insert(n, t);
                    back.insert(n, c);
                    order.push(n);
                }
            }
        }
        (order, back)
    }
    fn open_ahead(&self) -> bool {
        let n = add(self.worm[0], self.dir);
        self.grid.holds(n) && !self.fence.contains(&(self.worm[0], n)) && (!self.things.contains_key(&n) || self.is_target(&self.things, n))
    }
    /// The cells beside something to keep away from, but for those around
    /// what it is after: a key that counts a step late ends the game there.
    fn beside(&self) -> HashSet<Cell> {
        let around = |c: Cell, n: i32| (-n..=n).flat_map(move |i| (-n..=n).map(move |j| (c.0 + i, c.1 + j)));
        let mut near: HashSet<Cell> = self.things.keys().filter(|c| !self.worm.contains(c) && !self.is_target(&self.things, **c)).flat_map(|c| around(*c, 1)).collect();
        near.extend(self.fence.iter().map(|f| f.0));
        for c in self.things.keys().filter(|c| self.is_target(&self.things, **c)) {
            around(*c, 2).for_each(|c| _ = near.remove(&c));
        }
        near
    }
    /// Whether a worm that lies like this can go on for two rounds of its own
    /// length: in a ring it comes out where it went in, though `reach`, which
    /// takes each cell once and as early as it can, finds the way shut.
    fn lives(&self, worm: &[Cell], heading: Cell, follow: bool) -> bool {
        let open = |a: Cell, b: Cell| self.grid.holds(b) && !self.fence.contains(&(a, b)) && (!self.things.contains_key(&b) || self.worm.contains(&b) || self.is_target(&self.things, b));
        lives(worm, heading, follow, &open)
    }
    /// Which way to go from here. None: nowhere is free.
    fn choose(&self) -> Option<Cell> {
        self.choose_by(&self.beside(), false).or_else(|| self.choose_by(&HashSet::new(), true))
    }
    fn choose_by(&self, shy: &HashSet<Cell>, any: bool) -> Option<Cell> {
        let (head, len) = (self.worm[0], self.worm.len());
        let frees = self.frees(self.worm.iter(), len);
        let (order, back) = self.reach(head, self.dir, &frees, shy);
        for goal in order.iter().filter(|c| self.is_target(&self.things, **c)) {
            let mut way = vec![*goal];
            while way[way.len() - 1] != head {
                way.push(back[&way[way.len() - 1]]);
            }
            // Gone there and grown by one: is there room to go on?
            let first = way[way.len() - 2];
            let worm: Vec<Cell> = way.iter().chain(self.worm.iter().skip(1)).take(len + 1).copied().collect();
            let on = (goal.0 - way[1].0, goal.1 - way[1].1);
            let room = self.reach(*goal, on, &self.frees(worm.iter(), len + 1), &HashSet::new()).0.len();
            // Long without a meal: also where it must follow its own tail closely.
            if room > len + 3 || (self.old.is_empty() && self.lives(&worm, on, self.steps > self.meal.1 + 60)) {
                return Some((first.0 - head.0, first.1 - head.1));
            }
        }
        if !any {
            return None;
        }
        // No safe way there now: where the most room is.
        [self.dir].into_iter().chain(DIRS.into_iter().filter(|d| *d != self.dir && *d != (-self.dir.0, -self.dir.1))).filter(|d| back.get(&add(head, *d)) == Some(&head)).max_by_key(|d| {
            let n = add(head, *d);
            let worm: Vec<Cell> = [n].iter().chain(self.worm.iter()).take(len).copied().collect();
            let room = self.reach(n, *d, &self.frees(worm.iter(), len), &HashSet::new()).0.len();
            (room > len + 3 || self.lives(&worm, *d, true), room, *d == self.dir)
        })
    }
}

/// Looks for a way of two rounds and a little for a worm, its head first.
/// `follow`: the head may enter the cell that the tail leaves with that step.
fn lives(worm: &[Cell], heading: Cell, follow: bool, open: &dyn Fn(Cell, Cell) -> bool) -> bool {
    let (len, far) = (worm.len(), 2 * worm.len() + 4);
    // The tail first, so that a step is a push at the end.
    let mut way: Vec<Cell> = worm.iter().rev().copied().collect();
    let mut left = 4000;
    fn go(way: &mut Vec<Cell>, d: Cell, more: usize, held: usize, left: &mut usize, open: &dyn Fn(Cell, Cell) -> bool) -> bool {
        if more == 0 {
            return true;
        }
        let head = way[way.len() - 1];
        for d in [d].into_iter().chain(DIRS.into_iter().filter(|o| *o != d && *o != (-d.0, -d.1))) {
            if *left == 0 {
                return false;
            }
            *left -= 1;
            let n = add(head, d);
            if !open(head, n) || way[way.len() - held..].contains(&n) {
                continue;
            }
            way.push(n);
            if go(way, d, more - 1, held, left, open) {
                return true;
            }
            way.pop();
        }
        false
    }
    len > 1 && go(&mut way, heading, far, len - follow as usize, &mut left, open)
}

const LOST: &str = "the worm was lost from sight";

/// Follows the worm, and looks for it again when it is suddenly elsewhere: past
/// the edge, at its start with a new life, or some steps on after a slow look.
/// Asking the planner then would leave it without a hand for seconds.
/// Whether a worm goes from cell to cell, from what is seen alone.
#[derive(Default)]
pub(crate) struct Steps {
    ground: Vec<Rgb>,
    last: Vec<Lit>,
    n: usize,
    /// It went to a side.
    pub sideways: bool,
}

impl Steps {
    pub(crate) fn see(&mut self, a: &Frame, b: &Frame) -> bool {
        let now = lit(a, b, &mut self.ground);
        if now.is_empty() {
            return false;
        }
        match now.iter().find_map(|b| self.last.iter().find_map(|a| step_of(a, b))) {
            Some((d, _)) => {
                self.n += 1;
                self.sideways |= d.0 != 0;
            }
            None => self.n = 0,
        }
        self.last = now;
        self.n >= if self.sideways { 2 } else { 4 }
    }
}

pub fn run(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool) -> Result<Stats> {
    let start = host.now();
    let mut s = Stats::default();
    let mut short = 0;
    follow(host, cfg, area, cancel, start, &mut s, false)?;
    while s.ended == LOST && short < 6 {
        let before = s.steps;
        if follow(host, cfg, area, cancel, start, &mut s, true).is_err() {
            s.ended = LOST.into();
            break;
        }
        short = if s.steps < before + 4 { short + 1 } else { 0 };
    }
    s.secs = host.now() - start;
    Ok(s)
}

fn follow(host: &mut dyn Host, cfg: &Config, area: Rect, cancel: &dyn Fn() -> bool, start: f64, s: &mut Stats, again: bool) -> Result<()> {
    let (begun, had) = (host.now(), (s.eaten, s.steps));
    let mut prev = host.grab(area)?;
    if prev.w < 40 || prev.h < 40 {
        bail!("the game's picture is too small");
    }
    if let Some(k) = cfg.start_key.as_ref().filter(|_| !again) {
        host.tap(k)?;
    }
    // 1. Two steps of the worm.
    let (mut ground, mut last, mut quiet, mut nudges, mut moves) = (Vec::new(), Vec::<Lit>::new(), host.now(), 0, 0);
    // Steps are told from look to look; a glide, too slight for that, from an
    // older picture.
    let (mut old, mut old_at, mut growing) = (prev.clone(), host.now(), 0);
    let (mut last_at, mut last_own) = (host.now(), Vec::<Rgb>::new());
    let (mut pilot, mut stepped, mut period) = loop {
        let t = host.now();
        if cancel() {
            s.ended = "stopped".into();
            return Ok(());
        }
        let f = host.grab(area)?;
        if f.w != prev.w || f.h != prev.h {
            bail!("the game's window changed its size");
        }
        let now = lit(&prev, &f, &mut ground);
        // What this change alone says of the ground: a button beside the
        // board changes too as the game starts.
        let mut own = Vec::new();
        if !now.is_empty() {
            lit(&prev, &f, &mut own);
        }
        // A step is there at once; what was partly there a look ago glides.
        let slid = lit(&old, &f, &mut ground);
        let grew = |l: &Lit| {
            let spots = (1..8).flat_map(|i| (1..8).map(move |j| (i, j))).map(|(i, j)| ((l.x + l.w * (i as f64 / 8.0 - 0.5)) as usize, (l.y + l.h * (j as f64 / 8.0 - 0.5)) as usize));
            spots.filter(|(x, y)| far(px(&old, *x, *y), px(&prev, *x, *y)) > 60).count() >= 8
        };
        if now.is_empty() && slid.iter().any(grew) {
            growing += 1;
            if growing >= 3 {
                bail!("what moves here glides and does not go from cell to cell: steer it with key presses");
            }
        }
        if !slid.is_empty() || host.now() - old_at > 1.0 {
            old = f.clone();
            old_at = host.now();
        }
        if !now.is_empty() {
            quiet = host.now();
            moves += 1;
            let found = now.iter().find_map(|b| last.iter().find_map(|a| step_of(a, b)).map(|(d, p)| (*b, d, p)));
            if let Some((mut head, dir, step)) = found {
                own.extend(last_own.into_iter().filter(|c| !own.iter().any(|g| far(*g, *c) <= 36)).collect::<Vec<_>>());
                if !own.is_empty() {
                    ground = own;
                }
                // A head in the colour of the page around the board passes for
                // ground, and the neck for the head: what lies ahead just
                // turned into a ground colour.
                let (x, y) = (head.x + dir.0 as f64 * step, head.y + dir.1 as f64 * step);
                if x >= 0.0 && y >= 0.0 && x < f.w as f64 && y < f.h as f64 {
                    let (was, is) = (px(&prev, x as usize, y as usize), px(&f, x as usize, y as usize));
                    if far(was, is) > 60 && ground.len() > 1 && ground.iter().any(|g| far(*g, is) <= 50) {
                        ground.retain(|g| far(*g, is) > 50);
                        (head.x, head.y) = (x, y);
                    }
                }
                break (Pilot::new(&f, ground, &head, dir, step, cfg.target)?, t, (t - last_at).max(0.05));
            }
            last = now;
            last_own = own;
            last_at = t;
        }
        prev = f;
        // Many games wait for the first key.
        if host.now() - quiet > 1.2 {
            // It has moved before: then it is over, or waits for its next turn.
            if again {
                if host.now() - quiet > 3.0 {
                    s.ended = "the worm stands still: the game is over, won or waiting".into();
                    return Ok(());
                }
                host.sleep(0.02);
                continue;
            }
            if nudges == 4 {
                bail!("nothing on the board moves, also after each of the four keys: start the game first");
            }
            host.tap(&cfg.keys[[3, 0, 2, 1][nudges]])?;
            nudges += 1;
            quiet = host.now();
        }
        if host.now() - begun > 12.0 || moves > 40 {
            bail!("no worm that moves cell by cell is found here ({moves} changes seen)");
        }
        let spent = host.now() - t;
        host.sleep((0.008 - spent).max(0.0));
    };
    // 2. Steer.
    let (began, mut looks) = (stepped, 0usize);
    let mut fresh = true;
    loop {
        if fresh {
            // Late in a step the key could count for the step after it: then
            // it waits for the next look, unless straight on is the end.
            let late = host.now() - stepped > 0.6 * period && pilot.open_ahead();
            if let Some(d) = pilot.choose().filter(|d| *d != pilot.dir && !late) {
                host.tap(&cfg.keys[DIRS.iter().position(|e| *e == d).unwrap_or(0)])?;
                pilot.pressed = Some(d);
                s.turns += 1;
            }
            fresh = false;
        }
        let t = host.now();
        (s.secs, s.eaten, s.steps) = (t - start, had.0 + pilot.eaten, had.1 + pilot.steps);
        s.step_ms = period * 1000.0;
        s.tick_ms = (t - began) * 1000.0 / looks.max(1) as f64;
        s.ended = if cancel() {
            "stopped"
        } else if cfg.count > 0 && s.eaten >= cfg.count {
            "the count is reached"
        } else if t - stepped > (5.0 * period).max(1.0) {
            "the worm stands still: the game is over, won or waiting"
        } else if t - start > cfg.max_secs {
            "time is up"
        } else {
            ""
        }
        .into();
        if !s.ended.is_empty() {
            return Ok(());
        }
        let f = host.grab(area)?;
        looks += 1;
        if f.w != prev.w || f.h != prev.h {
            bail!("the game's window changed its size");
        }
        match pilot.see(&f) {
            Seen::Step => {
                let now = host.now();
                period = 0.7 * period + 0.3 * (now - stepped);
                stepped = now;
                fresh = true;
            }
            Seen::Same => {}
            seen => {
                s.eaten = had.0 + pilot.eaten;
                s.steps = had.1 + pilot.steps;
                s.ended = if seen == Seen::Lost { LOST } else { "the picture changed: the game is over or another screen came" }.into();
                return Ok(());
            }
        }
        let spent = host.now() - t;
        host.sleep((0.008 - spent).max(0.0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Look {
        cell: usize,
        size: (i32, i32),
        ground: [Rgb; 2],
        line: Option<Rgb>,
        frame: Option<Rgb>,
        gap: usize,
        head: Rgb,
        body: Rgb,
        food: Rgb,
        wall: Rgb,
        maze: bool,
        wrap: bool,
        glides: bool,
        step: f64,
    }

    /// A worm game drawn in memory, with pictures and keys that take time.
    struct Game {
        l: Look,
        t: f64,
        next: f64,
        worm: VecDeque<Cell>,
        dir: Cell,
        keys: VecDeque<Cell>,
        food: Cell,
        walls: HashSet<Cell>,
        eaten: usize,
        over: bool,
        waits: bool,
        /// Words that change as the game starts.
        button: bool,
        words: bool,
        page: Option<Rgb>,
        /// A thing in this colour that ends the game, moved with every meal,
        /// often to beside the head.
        poison: Option<(Cell, Rgb)>,
        glow: bool,
        seed: u64,
        look: f64,
        /// The worm is a pixel less high than wide.
        flat: bool,
        /// So many times it is put back to its start, soon after a meal.
        lives: usize,
        since: usize,
        /// The food takes two cells each way.
        big: bool,
    }

    impl Game {
        fn new(l: Look, seed: u64) -> Self {
            let y = if l.maze { 1 } else { l.size.1 / 2 };
            let mut g = Self { t: 0.0, next: l.step, worm: VecDeque::from([(3, y), (2, y), (1, y)]), dir: (1, 0), keys: VecDeque::new(), food: (0, 0), walls: HashSet::new(), eaten: 0, over: false, waits: false, button: false, words: false, page: None, poison: None, glow: false, seed, look: 0.03, flat: false, lives: 0, since: 0, big: false, l };
            if g.l.maze {
                for (x, y) in (0..g.l.size.1).flat_map(|y| (0..g.l.size.0).map(move |x| (x, y))) {
                    if x == 0 || y == 0 || x == g.l.size.0 - 1 || y == g.l.size.1 - 1 || (x % 4 == 0 && y % 2 == 0) || (y % 4 == 2 && x % 4 != 1 && x % 2 == 0) {
                        g.walls.insert((x, y));
                    }
                }
            }
            g.feed();
            g
        }
        fn feed(&mut self) {
            loop {
                self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let r = (self.seed >> 33) as i32;
                self.food = (r % self.l.size.0, r / 1000 % self.l.size.1);
                let near = self.big && (-2..=2).any(|i| (-2..=2).any(|j| { let c = add(self.food, (i, j)); self.walls.contains(&c) || self.worm.contains(&c) || c.0 < 0 || c.1 < 0 || c.0 >= self.l.size.0 || c.1 >= self.l.size.1 }));
                if !near && !self.walls.contains(&self.food) && !self.worm.contains(&self.food) {
                    return;
                }
            }
        }
        fn pass(&mut self, secs: f64) {
            self.t += secs;
            while !self.over && !self.waits && self.t >= self.next {
                self.next += self.l.step;
                if let Some(d) = self.keys.pop_front().filter(|d| *d != (-self.dir.0, -self.dir.1)) {
                    self.dir = d;
                }
                let mut n = add(self.worm[0], self.dir);
                if self.l.wrap {
                    n = (n.0.rem_euclid(self.l.size.0), n.1.rem_euclid(self.l.size.1));
                }
                if n.0 < 0 || n.1 < 0 || n.0 >= self.l.size.0 || n.1 >= self.l.size.1 || self.walls.contains(&n) || self.worm.contains(&n) || self.poison.is_some_and(|p| p.0 == n) {
                    self.over = true;
                    return;
                }
                self.worm.push_front(n);
                self.since += 1;
                if self.since == 4 && self.lives > 0 {
                    self.lives -= 1;
                    (self.worm, self.dir, self.next) = (VecDeque::from([(3, 2), (2, 2), (1, 2)]), (1, 0), self.next + 0.8);
                    self.keys.clear();
                    return;
                }
                if n == self.food || self.big && (0..2).contains(&(n.0 - self.food.0)) && (0..2).contains(&(n.1 - self.food.1)) {
                    self.eaten += 1;
                    self.feed();
                    self.since = 0;
                    if let Some(p) = &mut self.poison {
                        let side = add(n, (self.dir.1, self.dir.0));
                        p.0 = if side == self.food || self.worm.contains(&side) { (-9, -9) } else { side };
                    }
                } else {
                    self.worm.pop_back();
                }
            }
        }
    }

    impl Host for Game {
        fn grab(&mut self, r: Rect) -> Result<Frame> {
            let (w, h, c) = (r.2 as usize, r.3 as usize, self.l.cell);
            let mut f = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
            let mut put = |x: usize, y: usize, p: Rgb| f.data[(y * w + x) * 4..][..3].copy_from_slice(&p);
            let glide = if self.l.glides { ((self.t - self.next) / self.l.step * c as f64) as i32 } else { 0 };
            for y in 0..h {
                for x in 0..w {
                    put(x, y, self.page.unwrap_or(self.l.ground[0]));
                    let (y, words) = if self.words { (y.wrapping_sub(80), y < 88 && y > 60 && x > 20 && (x / 7) % 2 == 0) } else { (y, false) };
                    if self.button && self.t > 0.05 && y > h - 20 && x < 60 && (x / 5) % 2 == 0 {
                        put(x, y, if self.page.is_some() { [60; 3] } else { [230; 3] });
                    }
                    if words {
                        put(x, y.wrapping_add(80), [160, 160, 160]);
                    }
                    let mut put = |x: usize, y: usize, p: Rgb| put(x, if self.words { y + 80 } else { y }, p);
                    if y > h {
                        continue;
                    }
                    let (Some(bx), Some(by)) = (x.checked_sub(12), y.checked_sub(12)) else { continue };
                    let at = ((bx / c) as i32, (by / c) as i32);
                    let (ix, iy) = (bx % c, by % c);
                    if at.0 > self.l.size.0 || at.1 > self.l.size.1 {
                        continue;
                    }
                    let inside = at.0 < self.l.size.0 && at.1 < self.l.size.1;
                    if inside {
                        put(x, y, self.l.ground[((at.0 + at.1) % 2) as usize]);
                    }
                    if self.l.line.is_some() && inside && (ix == 0 || iy == 0) {
                        put(x, y, self.l.line.unwrap());
                    }
                    let edge = (ix == 0 && (at.0 == 0 || at.0 == self.l.size.0)) || (iy == 0 && (at.1 == 0 || at.1 == self.l.size.1));
                    if let Some(p) = self.l.frame.filter(|_| edge) {
                        put(x, y, p);
                    }
                    if self.l.glides && self.worm.contains(&((bx as i32 - glide * self.dir.0).div_euclid(c as i32), (by as i32 - glide * self.dir.1).div_euclid(c as i32))) {
                        put(x, y, self.l.body);
                        continue;
                    }
                    if let Some((_, p)) = self.poison.filter(|p| p.0 == at && ix > 2 && iy > 2) {
                        put(x, y, p);
                        continue;
                    }
                    // And around the food, in a colour like the frame's.
                    if self.glow && at == self.food && (ix < 3 || iy < 3 || ix >= c - 3 || iy >= c - 3) {
                        put(x, y, [230, 215, 225]);
                    }
                    if self.glow && !self.worm.contains(&at) && ([(-6, 0), (6, 0), (0, -6), (0, 6)].iter().any(|d| self.worm.contains(&((bx as i32 + d.0).div_euclid(c as i32), (by as i32 + d.1).div_euclid(c as i32))))) {
                        put(x, y, [15, 70, 80]);
                    }
                    let g = self.l.gap;
                    let low = (self.flat && self.worm.contains(&at)) as usize;
                    if ix < g || iy < g || ix >= c - g || iy >= c - g - low {
                        continue;
                    }
                    if let Some(i) = self.worm.iter().position(|p| !self.l.glides && *p == at) {
                        put(x, y, if i == 0 { self.l.head } else { self.l.body });
                    } else if self.walls.contains(&at) {
                        put(x, y, self.l.wall);
                    } else if self.big && inside && (0..2).contains(&(at.0 - self.food.0)) && (0..2).contains(&(at.1 - self.food.1)) {
                        put(x, y, self.l.food);
                    } else if at == self.food && inside {
                        let (a, b) = (ix as f64 - c as f64 / 2.0, iy as f64 - c as f64 / 2.0);
                        if a * a + b * b < (0.32 * c as f64).powi(2) {
                            put(x, y, self.l.food);
                        }
                    }
                }
            }
            self.pass(self.look);
            Ok(f)
        }
        fn tap(&mut self, key: &str) -> Result<()> {
            self.waits = false;
            self.keys.push_back(match key { "up" => DIRS[0], "down" => DIRS[1], "left" => DIRS[2], _ => DIRS[3] });
            self.pass(0.01);
            Ok(())
        }
        fn key_down(&mut self, _: &str) -> Result<()> {
            Ok(())
        }
        fn key_up(&mut self, _: &str) -> Result<()> {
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
        Look { cell: 26, size: (22, 15), ground: [[18, 24, 30]; 2], line: None, frame: Some([240, 240, 240]), gap: 1, head: [240, 170, 80], body: [110, 195, 220], food: [220, 70, 80], wall: [120, 130, 140], maze: false, wrap: false, glides: false, step: 0.2 }
    }
    fn play(l: Look, seed: u64, count: usize, want: Rgb) -> (Game, Result<Stats>) {
        let area = (0.0, 0.0, (l.size.0 as usize * l.cell + 60) as f64, (l.size.1 as usize * l.cell + 50) as f64);
        let mut g = Game::new(l, seed);
        let s = run(&mut g, &Config { count, target: Some(want), max_secs: 200.0, ..Default::default() }, area, &|| false);
        (g, s)
    }

    fn looks() -> [(&'static str, Look, Rgb); 7] {
        let red = [210, 40, 40];
        [
            ("plain", look(), red),
            ("chequered, no frame", Look { ground: [[170, 215, 80], [162, 209, 73]], frame: None, head: [70, 115, 230], body: [70, 115, 230], gap: 0, cell: 31, ..look() }, red),
            ("chequered, strong", Look { ground: [[235, 235, 235], [205, 205, 205]], frame: Some([40, 40, 40]), head: [20, 90, 20], body: [40, 150, 60], cell: 24, ..look() }, red),
            ("drawn grid, one colour", Look { ground: [[250, 250, 250]; 2], line: Some([190, 190, 190]), frame: Some([0, 0, 0]), head: [30, 30, 30], body: [30, 30, 30], food: [30, 30, 30], cell: 20, size: (30, 20), ..look() }, [20, 20, 20]),
            ("small and fast", Look { cell: 14, size: (40, 26), step: 0.11, ..look() }, red),
            ("large and slow", Look { cell: 48, size: (12, 10), step: 0.4, gap: 3, ..look() }, red),
            ("wraps round", Look { wrap: true, frame: None, ..look() }, red),
        ]
    }

    #[test]
    fn is_known_by_what_is_seen_alone() {
        for (name, l, _) in looks() {
            for seed in [3, 8, 21, 34, 5, 13] {
                let area = (0.0, 0.0, (l.size.0 as usize * l.cell + 60) as f64, (l.size.1 as usize * l.cell + 50) as f64);
                let mut g = Game::new(l.clone(), seed);
                assert_eq!(crate::boards::recognise(&mut g, area, &|| false), Some(crate::boards::Board::Worm), "{name} {seed}");
            }
        }
    }

    #[test]
    fn eats_what_is_asked_on_boards_of_many_looks() {
        for (name, l, want) in looks() {
            for seed in [3, 8, 21] {
                let (g, s) = play(l.clone(), seed, 10, want);
                let s = s.unwrap_or_else(|e| panic!("{name} {seed}: {e}"));
                assert_eq!((g.eaten, s.eaten, s.ended.as_str()), (10, 10, "the count is reached"), "{name} {seed}: {s:?}");
            }
        }
    }

    #[test]
    fn goes_after_nothing_beside_the_board_or_in_the_worms_colour() {
        let l = Look { cell: 24, size: (18, 12), ..look() };
        // Rows of words above the board, in greys that lie nearer to a badly
        // named colour than the food does.
        for (want, ok) in [([210, 40, 40], true), ([110, 195, 220], false)] {
            let mut g = Game::new(l.clone(), 5);
            g.words = true;
            let s = run(&mut g, &Config { target: Some(want), count: 5, max_secs: 60.0, ..Default::default() }, (0.0, 0.0, 700.0, 440.0), &|| false);
            assert_eq!((s.is_ok(), g.eaten), (ok, if ok { 5 } else { 0 }), "{s:?}");
        }
    }

    #[test]
    fn a_ring_is_no_trap_for_a_worm_that_is_shorter() {
        // A ring of eight cells with one way in, at (3, 2).
        let map = ["#####", "#...#", "#.#..", "#...#", "#####"];
        let open = |_: Cell, b: Cell| map.get(b.1 as usize).and_then(|r| r.as_bytes().get(b.0 as usize)) == Some(&b'.');
        let ring = [(1, 1), (2, 1), (3, 1), (3, 2), (3, 3), (2, 3), (1, 3), (1, 2)];
        assert!(lives(&ring[..6], (-1, 0), false, &open));
        // As long as the ring: only close behind its own tail.
        assert!(!lives(&ring, (-1, 0), false, &open));
        assert!(lives(&ring, (-1, 0), true, &open));
        // A dead end is one.
        let end = |_: Cell, b: Cell| b.1 == 0 && (0..=6).contains(&b.0);
        assert!(!lives(&[(3, 0), (4, 0), (5, 0)], (-1, 0), true, &end));
    }
    #[test]
    fn finds_the_way_through_walls() {
        for (cell, step, seed) in [(28, 0.25, 3), (28, 0.25, 8), (22, 0.18, 21), (36, 0.3, 5)] {
            let l = Look { maze: true, size: (21, 13), cell, step, ..look() };
            let (g, s) = play(l, seed, 6, [210, 40, 40]);
            let s = s.unwrap();
            assert_eq!((g.eaten, s.eaten), (6, 6), "{cell} {seed}: {s:?}");
        }
    }

    #[test]
    fn keeps_to_small_cells_over_a_wide_board() {
        // A pixel more or less in a small worm says nothing about the cells.
        for cell in [7, 8, 9] {
            for seed in [3, 8, 21] {
                let mut g = Game::new(Look { cell, size: (80, 50), step: 0.09, food: [90, 230, 140], ..look() }, seed);
                (g.flat, g.look) = (true, 0.02);
                let area = (0.0, 0.0, (80 * cell + 40) as f64, (50 * cell + 40) as f64);
                let s = run(&mut g, &Config { count: 6, target: Some([90, 230, 140]), max_secs: 120.0, ..Default::default() }, area, &|| false).unwrap();
                assert_eq!((g.eaten, s.eaten), (6, 6), "{cell} {seed}: {s:?}");
            }
        }
    }

    /// The game as a page shows it that is drawn larger or smaller.
    struct Zoomed(Game, f64);
    impl Host for Zoomed {
        fn grab(&mut self, r: Rect) -> Result<Frame> {
            let z = self.1;
            let a = self.0.grab((0.0, 0.0, (r.2 / z).ceil() + 2.0, (r.3 / z).ceil() + 2.0))?;
            let mut f = Frame { w: r.2 as usize, h: r.3 as usize, data: Vec::new(), bgra: false };
            for (y, x) in (0..f.h).flat_map(|y| (0..f.w).map(move |x| (y, x))) {
                let (u, v) = (((x as f64 + 0.5) / z - 0.5).max(0.0), ((y as f64 + 0.5) / z - 0.5).max(0.0));
                let (i, j, s, t) = (u as usize, v as usize, u.fract(), v.fract());
                let p = [px(&a, i, j), px(&a, i + 1, j), px(&a, i, j + 1), px(&a, i + 1, j + 1)];
                f.data.extend([0, 1, 2].map(|k| ((p[0][k] as f64 * (1.0 - s) + p[1][k] as f64 * s) * (1.0 - t) + (p[2][k] as f64 * (1.0 - s) + p[3][k] as f64 * s) * t) as u8));
                f.data.push(0);
            }
            Ok(f)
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
            self.0.now()
        }
        fn sleep(&mut self, secs: f64) {
            self.0.sleep(secs)
        }
    }

    #[test]
    fn keeps_count_over_a_wide_board_whose_cells_are_no_whole_pixels() {
        let mut lost = Vec::new();
        for (cell, zoom) in [(9, 0.91), (9, 0.83), (8, 0.93), (7, 0.91), (7, 1.13), (14, 0.77)] {
            for (seed, big) in [(3, true), (8, false), (21, true), (34, false)] {
                let mut g = Game::new(Look { cell, size: (72, 46), step: 0.09, food: [90, 230, 140], ..look() }, seed);
                (g.big, g.look) = (big, 0.02);
                g.feed();
                let area = (0.0, 0.0, ((72 * cell + 40) as f64 * zoom).floor(), ((46 * cell + 40) as f64 * zoom).floor());
                let mut g = Zoomed(g, zoom);
                let s = run(&mut g, &Config { count: 5, target: Some([90, 230, 140]), max_secs: 60.0, ..Default::default() }, area, &|| false);
                if !s.as_ref().is_ok_and(|s| s.eaten == 5) || g.0.eaten != 5 {
                    lost.push((cell, zoom, seed, big, g.0.eaten, s.map(|s| (s.eaten, s.ended)).map_err(|e| e.to_string())));
                }
            }
        }
        assert!(lost.len() <= 1, "{} {lost:#?}", lost.len());
    }

    #[test]
    fn counts_a_large_meal_once_and_keeps_clear_of_walls_when_steps_are_fast() {
        for (look, step) in [(0.03, 0.09), (0.06, 0.07)] {
            for seed in [3, 8, 21, 34] {
                let mut g = Game::new(Look { cell: 8, size: (72, 44), step, food: [90, 230, 140], ..super::tests::look() }, seed);
                (g.big, g.look) = (true, look);
                g.walls = (1..6).flat_map(|k: i32| (0i32..44).map(move |y| (k * 12, y, k))).filter(|(_, y, k)| (y - 8 - k * 5).abs() > 4).map(|c| (c.0, c.1)).collect();
                g.feed();
                let s = run(&mut g, &Config { count: 5, target: Some([90, 230, 140]), max_secs: 120.0, ..Default::default() }, (0.0, 0.0, 620.0, 400.0), &|| false).unwrap();
                assert_eq!((g.eaten, s.eaten, g.over), (5, 5, false), "{look} {seed}: {s:?}");
            }
        }
    }

    #[test]
    fn finds_the_worm_again_when_it_is_put_elsewhere() {
        for seed in [3, 8, 21] {
            let mut g = Game::new(look(), seed);
            g.lives = 3;
            let s = run(&mut g, &Config { count: 6, target: Some([210, 40, 40]), max_secs: 100.0, ..Default::default() }, (0.0, 0.0, 640.0, 440.0), &|| false).unwrap();
            assert_eq!((g.eaten, g.lives, s.eaten, s.ended.as_str()), (6, 0, 6, "the count is reached"), "{seed}: {s:?}");
        }
    }

    #[test]
    fn starts_a_game_that_waits_for_the_first_key() {
        let mut g = Game::new(look(), 4);
        g.waits = true;
        let s = run(&mut g, &Config { count: 3, ..Default::default() }, (0.0, 0.0, 640.0, 440.0), &|| false).unwrap();
        assert_eq!((g.eaten, s.eaten), (3, 3), "{s:?}");
    }

    #[test]
    fn is_not_put_off_by_a_button_that_changes_as_the_game_starts() {
        let mut g = Game::new(look(), 4);
        g.button = true;
        let s = run(&mut g, &Config { count: 3, target: Some([210, 40, 40]), ..Default::default() }, (0.0, 0.0, 640.0, 440.0), &|| false).unwrap();
        assert_eq!((g.eaten, s.eaten), (3, 3), "{s:?}");
    }

    #[test]
    fn sees_a_head_in_the_colour_of_the_page() {
        // White around a dark board, and the head is nearly white.
        for seed in [3, 8, 21] {
            let mut g = Game::new(Look { head: [235, 250, 245], ground: [[29, 43, 42]; 2], maze: true, size: (17, 11), ..look() }, seed);
            g.page = Some([255; 3]);
            let s = run(&mut g, &Config { count: 4, target: Some([210, 40, 40]), max_secs: 100.0, ..Default::default() }, (0.0, 0.0, 640.0, 440.0), &|| false).unwrap();
            assert_eq!((g.eaten, s.eaten), (4, 4), "{seed}: {s:?}");
        }
    }

    #[test]
    fn keeps_apart_the_worm_its_glow_and_what_comes_up_beside_it() {
        for seed in [3, 8, 21] {
            for glow in [false, true] {
                let mut g = Game::new(look(), seed);
                g.glow = glow;
                g.poison = Some(((20, 1), [142, 45, 226]));
                let s = run(&mut g, &Config { count: 10, target: Some([210, 40, 40]), max_secs: 100.0, ..Default::default() }, (0.0, 0.0, 640.0, 440.0), &|| false).unwrap();
                assert_eq!((g.eaten, s.eaten), (10, 10), "{seed} {glow}: {s:?}");
            }
        }
    }

    #[test]
    fn a_button_that_changes_says_nothing_about_the_ground() {
        // White food, and a white button that changes as the game starts.
        for seed in [3, 8, 21] {
            let mut g = Game::new(Look { food: [250; 3], frame: None, ground: [[38, 50, 74], [45, 59, 87]], ..look() }, seed);
            (g.button, g.page) = (true, Some([255; 3]));
            let s = run(&mut g, &Config { count: 4, target: Some([250; 3]), max_secs: 100.0, ..Default::default() }, (0.0, 0.0, 640.0, 440.0), &|| false).unwrap();
            assert_eq!((g.eaten, s.eaten), (4, 4), "{seed}: {s:?}");
        }
    }

    #[test]
    fn says_when_the_game_is_over_and_when_it_cannot_read_it() {
        // Taken away in the middle: the worm stands still.
        let mut g = Game::new(look(), 4);
        g.walls = (0..15).flat_map(|y| (0..22).map(move |x| (x, y))).filter(|c| c.0 > 9).collect();
        g.food = (15, 7);
        let s = run(&mut g, &Config { target: Some([210, 40, 40]), max_secs: 30.0, ..Default::default() }, (0.0, 0.0, 640.0, 440.0), &|| false);
        assert!(s.is_err() || s.is_ok_and(|s| !s.ended.is_empty() && s.eaten == 0));
        // A still picture: every key is tried once, then it is handed back.
        let mut g = Game::new(look(), 4);
        g.over = true;
        let e = run(&mut g, &Config::default(), (0.0, 0.0, 640.0, 440.0), &|| false).unwrap_err().to_string();
        assert!(e.contains("start the game first") && g.keys.len() == 4, "{e}");
        // A gliding worm is not read as cells, and gets no key.
        let mut g = Game::new(Look { glides: true, step: 0.3, ..look() }, 4);
        let e = run(&mut g, &Config::default(), (0.0, 0.0, 640.0, 440.0), &|| false);
        assert!(e.is_err() && g.keys.is_empty(), "{e:?}");
        let e = run(&mut Game::new(look(), 4), &Config::default(), (0.0, 0.0, 640.0, 440.0), &|| true).unwrap();
        assert_eq!(e.ended, "stopped");
    }
}
