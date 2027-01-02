//! Things that show for a moment or move, of which some are to be pressed. A
//! planner's picture is seconds old by the time it presses. So the Mac first
//! looks on for a few seconds and lays out every kind of thing that came and
//! went, numbered; the planner says which; then the Mac presses those as they
//! come and leaves the others alone.
use crate::flash::{Coarse, differs, patches};
use crate::vision::Frame;

/// Cells of a thing's likeness, each way.
const CELLS: usize = 10;
/// Two that are closer than this are one kind.
const SAME: f64 = 20.0;
/// So different is a cell that shows something else, and with more of them than
/// this in a hundred it is another kind, however alike the rest: a word, a corner.
const CELL_OFF: f64 = 30.0;
const CELLS_OFF: usize = 4;
/// The part of what is written on two of them that may differ in one kind.
const MARK_OFF: f32 = 0.28;
/// Where two writings differ most is looked for in squares of so many points.
const MARK_SIDE: usize = 7;
/// Fainter than this part of the strongest is a shade of the thing itself.
const FAINT: f32 = 0.25;
/// A wanted one is pressed only when it is so much more like a wanted kind
/// than like one to leave alone.
const CLEAR: f64 = 0.15;
/// The part of the box in which two outlines of one shape may differ.
const SHAPE_OFF: f64 = 0.08;
/// Two whose colours are closer than this are of one colour.
const COLOUR_OFF: f64 = 14.0;
/// Seconds for which kinds that are new are gathered before they are told,
/// and after which they are when nothing wanted is there.
const GATHERED: f64 = 3.0;
const IDLE: f64 = 1.2;
/// Points: smaller is noise, larger is the page.
const SMALL: f64 = 12.0;
const LARGE: f64 = 260.0;
/// A line of text is no higher.
const LINE: f64 = 18.0;
/// Seconds a spot keeps a new colour until that is how the place looks.
const SETTLED: f64 = 7.0;
/// Seconds after a press before the same thing is pressed again.
const AGAIN: f64 = 0.7;
pub const MOST_KINDS: usize = 12;
/// With those that come later.
const EVER: usize = 32;
/// Looks in which a new kind is seen before it is told.
const SURE: usize = 3;

/// `f` at one pixel to a point.
pub fn to_points(f: &Frame, scale: f64) -> Frame {
    let (w, h) = ((f.w as f64 / scale) as usize, (f.h as f64 / scale) as usize);
    let mut data = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = ((y as f64 + 0.5) * scale) as usize * f.w;
        for x in 0..w {
            let i = (row + ((x as f64 + 0.5) * scale) as usize) * 4;
            data.extend_from_slice(&f.data[i..i + 4]);
        }
    }
    Frame { w, h, data, bgra: f.bgra }
}

/// What stands on the middle of a thing, such as a word or a figure: how far
/// each pixel is from the colour that most of it has, a little blurred, since
/// a thing that moves lies between two pixels.
#[derive(Clone, Debug, Default)]
struct Mark {
    w: usize,
    h: usize,
    px: Vec<f32>,
}

impl Mark {
    /// `px`: the pixels of a thing of `w` by `h`; None: not part of it.
    fn of(px: &[Option<[u8; 3]>], w: usize, h: usize) -> Self {
        let (x0, y0) = (w * 15 / 100, h * 15 / 100);
        let (iw, ih) = (w - 2 * x0, h - 2 * y0);
        let rim = rim(px, w, h);
        let inner: Vec<Option<[u8; 3]>> = (0..iw * ih).map(|i| px[(y0 + i / iw) * w + x0 + i % iw]).collect();
        let most: [f32; 3] = std::array::from_fn(|c| {
            let mut v: Vec<u8> = inner.iter().flatten().map(|p| p[c]).collect();
            v.sort_unstable();
            v.get(v.len() / 2).map_or(0.0, |m| *m as f32)
        });
        let off: Vec<[f32; 3]> = inner.iter().map(|p| p.map_or([0.0; 3], |p| std::array::from_fn(|c| p[c] as f32 - most[c]))).collect();
        let px = (0..iw * ih).map(|i| {
            let (x, y, mut sum) = (i % iw, i / iw, [0.0f32; 3]);
            // The edge of an arrow or a star is its shape, no writing: it
            // looks a little different wherever it lies between two pixels.
            if rim[(y0 + y) * w + x0 + x] {
                return 0.0;
            }
            for v in y.saturating_sub(1)..(y + 2).min(ih) {
                for u in x.saturating_sub(1)..(x + 2).min(iw) {
                    sum.iter_mut().zip(off[v * iw + u]).for_each(|(a, b)| *a += b);
                }
            }
            sum.iter().map(|s| (s / 9.0).abs()).sum()
        });
        Self { w: iw, h: ih, px: px.collect() }
    }

    /// The same with its strongest pixel at a fixed height: what is written in
    /// white stands out less on yellow than on blue.
    fn even(&self) -> Self {
        let top = self.px.iter().copied().fold(0.0, f32::max);
        // A plain thing has nothing written on it to make stronger.
        if top < 60.0 {
            return self.clone();
        }
        Self { px: self.px.iter().map(|p| p / top * 400.0).collect(), ..self.clone() }
    }

    /// 0: the same, 1: nothing in common, at the place where they fit best.
    fn far(&self, o: &Mark) -> f32 {
        let (w, h) = (self.w.min(o.w) as i32, self.h.min(o.h) as i32);
        let all = |m: &Mark| m.px.iter().sum::<f32>();
        // Next to nothing stands on either.
        if w < 8 || h < 8 || all(self).max(all(o)) < 4.0 * (w * h) as f32 {
            return 0.0;
        }
        let (a, b) = (self.ink(), o.ink());
        let mut best = (f32::MAX, (0, 0));
        for dy in -2i32..3 {
            for dx in -2i32..3 {
                let (mut off, mut most) = (0.0, 0.0);
                for y in dy.max(0)..h + dy.min(0) {
                    for x in dx.max(0)..w + dx.min(0) {
                        let (p, q) = (a[y as usize * self.w + x as usize], b[(y - dy) as usize * o.w + (x - dx) as usize]);
                        off += (p - q).abs();
                        most += p.max(q);
                    }
                }
                let v = if most > 0.0 { off / most } else { 0.0 };
                if v < best.0 {
                    best = (v, (dx, dy));
                }
            }
        }
        // Two numbers may share all but one stroke: the worst place counts,
        // not the whole.
        let (dx, dy) = best.1;
        let (x0, y0) = (dx.max(0), dy.max(0));
        let (cw, ch) = ((w + dx.min(0) - x0) as usize, (h + dy.min(0) - y0) as usize);
        let pair = |i: usize| {
            let (x, y) = (x0 + (i % cw) as i32, y0 + (i / cw) as i32);
            (a[y as usize * self.w + x as usize], b[(y - dy) as usize * o.w + (x - dx) as usize])
        };
        let top = |v: Vec<f32>| fullest(&v, cw);
        let (off, most) = (top((0..cw * ch).map(|i| pair(i)).map(|(p, q)| (p - q).abs()).collect()), top((0..cw * ch).map(|i| pair(i)).map(|(p, q)| p.max(q)).collect()));
        if most > 0.0 { off / most } else { 0.0 }
    }

    /// What is written without the shades of the thing itself: a glow or a
    /// run of colours is the same under every number.
    fn ink(&self) -> Vec<f32> {
        let mut v = self.px.clone();
        v.sort_unstable_by(|a, b| b.total_cmp(a));
        let top = v.get(20).copied().unwrap_or(0.0);
        if top < 60.0 {
            return self.px.clone();
        }
        self.px.iter().map(|p| (p / top * 400.0 - FAINT * 400.0).clamp(0.0, 400.0)).collect()
    }
}

/// What is around a thing, and its edge: all that is not part of it and can
/// be reached from outside, and two pixels more.
fn rim(px: &[Option<[u8; 3]>], w: usize, h: usize) -> Vec<bool> {
    let mut out = vec![false; w * h];
    let mut next: Vec<usize> = (0..w * h).filter(|i| (i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1) && px[*i].is_none()).collect();
    while let Some(i) = next.pop() {
        if std::mem::replace(&mut out[i], true) {
            continue;
        }
        let (x, y) = (i % w, i / w);
        next.extend([(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten().filter(|k| px[*k].is_none() && !out[*k]));
    }
    (0..w * h).map(|i| {
        let (x, y) = (i % w, i / w);
        (y.saturating_sub(2)..(y + 3).min(h)).any(|v| out[v * w + x.saturating_sub(2)..v * w + (x + 3).min(w)].contains(&true))
    }).collect()
}

/// The most that lies in one square of `v`, which is `w` wide.
fn fullest(v: &[f32], w: usize) -> f32 {
    let h = v.len() / w.max(1);
    let side = MARK_SIDE.min(w).min(h);
    // Sums of all that lies above and to the left.
    let mut s = vec![0.0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0.0;
        for x in 0..w {
            row += v[y * w + x] as f64;
            s[(y + 1) * (w + 1) + x + 1] = s[y * (w + 1) + x + 1] + row;
        }
    }
    let at = |x: usize, y: usize| s[y * (w + 1) + x];
    (0..=h - side).flat_map(|y| (0..=w - side).map(move |x| (x, y))).map(|(x, y)| at(x + side, y + side) - at(x, y + side) - at(x + side, y) + at(x, y)).fold(0.0, f64::max) as f32
}

/// How a thing looks: of each cell of its box, how much it fills and with
/// what colour.
#[derive(Clone, Debug, Default)]
pub struct Likeness {
    size: (f64, f64),
    cells: Vec<(f64, [f64; 3])>,
    mark: Mark,
}

impl Likeness {
    /// How many points it covers.
    fn covers(&self) -> f64 {
        self.size.0 * self.size.1 * self.cells.iter().map(|c| c.0).sum::<f64>() / self.cells.len() as f64
    }

    /// Its colour on the whole.
    fn colour(&self) -> [f64; 3] {
        let all = self.cells.iter().map(|c| c.0).sum::<f64>().max(1e-9);
        std::array::from_fn(|i| self.cells.iter().map(|c| c.0 * c.1[i]).sum::<f64>() / all)
    }

    pub fn far(&self, o: &Likeness) -> f64 {
        let cell = |(a, b): (&(f64, [f64; 3]), &(f64, [f64; 3]))| {
            let colour = a.1.iter().zip(b.1).map(|(a, b)| (a - b).abs()).sum::<f64>() / 3.0;
            (a.0 - b.0).abs() * 120.0 + a.0.min(b.0) * colour
        };
        let cells: Vec<f64> = self.cells.iter().zip(&o.cells).map(cell).collect();
        let looks = cells.iter().sum::<f64>() / cells.len() as f64;
        // What is written on it: two tags may differ in nothing but a word.
        let written = looks < SAME && self.mark.far(&o.mark) > MARK_OFF;
        // An outline that lies between two pixels fills a cell of a small thing
        // by up to one row more or less: that is no other shape.
        let side = self.size.0.min(self.size.1).min(o.size.0).min(o.size.1) / CELLS as f64;
        let row = 120.0 * (0.7 / side).min(0.2);
        let edge = |i: usize| ((self.cells[i].0 - o.cells[i].0).abs() * 120.0).min(row);
        let other = written || cells.iter().enumerate().filter(|(i, c)| **c - edge(*i) > CELL_OFF).count() > CELLS_OFF;
        looks + if other { SAME } else { 0.0 } + 20.0 * ((self.size.0 / o.size.0).ln().abs() + (self.size.1 / o.size.1).ln().abs())
    }
}

/// Hue in degrees, how strong the colour is and how light, both 0 to 1.
fn hue(p: [u8; 3]) -> (f64, f64, f64) {
    let [r, g, b] = p.map(|v| v as f64 / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let d = most - least;
    let h = if d == 0.0 { 0.0 } else if most == r { (g - b) / d } else if most == g { 2.0 + (b - r) / d } else { 4.0 + (r - g) / d };
    ((h * 60.0).rem_euclid(360.0), if most > 0.0 { d / most } else { 0.0 }, most)
}

/// A small sign on a thing, known by its colour.
#[derive(Clone, Copy, Debug)]
pub struct Sign {
    /// That of the wanted ones.
    pub has: [u8; 3],
    /// That of those to leave alone.
    pub never: Option<[u8; 3]>,
}

impl Sign {
    fn alike(p: [u8; 3], c: [u8; 3]) -> bool {
        let ((h, s, v), (ch, cs, cv)) = (hue(p), hue(c));
        if cs < 0.2 {
            return s < 0.2 && (v - cv).abs() < 0.2;
        }
        let off = (h - ch).abs();
        off.min(360.0 - off) < 22.0 && s > 0.45 * cs && s > 0.3 && (v - cv).abs() < 0.4
    }

    /// Whether a spot of this colour, some 8 points across, is in the box.
    fn shows(f: &Frame, at: [f64; 4], c: [u8; 3]) -> bool {
        const SIDE: usize = 12;
        let (x0, y0, w, h) = (at[0] as usize, at[1] as usize, at[2] as usize, at[3] as usize);
        let on: Vec<bool> = (0..w * h).map(|i| {
            let [a, g, b] = pixel(f, x0 + i % w, y0 + i / w);
            Self::alike(if f.bgra { [b, g, a] } else { [a, g, b] }, c)
        }).collect();
        (0..h.saturating_sub(SIDE - 1)).step_by(3).any(|y| {
            (0..w.saturating_sub(SIDE - 1)).step_by(3).any(|x| (y..y + SIDE).map(|v| on[v * w + x..v * w + x + SIDE].iter().filter(|o| **o).count()).sum::<usize>() >= 50)
        })
    }

    fn on(self, f: &Frame, at: [f64; 4]) -> bool {
        Self::shows(f, at, self.has) && !self.never.is_some_and(|c| Self::shows(f, at, c))
    }
}

/// What makes two things one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    /// All of how they look.
    Look,
    /// The outline alone, in any colour.
    Shape,
    /// The colour alone, turned or bent any way.
    Colour,
    /// What stands on them, such as a figure, in any colour.
    Writing,
}

impl By {
    pub fn named(name: &str) -> Self {
        match name {
            "shape" => Self::Shape,
            "colour" | "color" => Self::Colour,
            "writing" => Self::Writing,
            _ => Self::Look,
        }
    }

    /// Below 1 they are one kind.
    fn far(self, a: &Likeness, b: &Likeness) -> f64 {
        let about = |a: f64, b: f64, most: f64| a < b * most && b < a * most;
        let sized = |most| about(a.size.0, b.size.0, most) && about(a.size.1, b.size.1, most);
        match self {
            Self::Look => a.far(b) / SAME,
            Self::Shape if sized(1.3) => a.cells.iter().zip(&b.cells).map(|(a, b)| (a.0 - b.0).abs()).sum::<f64>() / a.cells.len() as f64 / SHAPE_OFF,
            Self::Colour if about(a.covers(), b.covers(), 1.6) => {
                let (a, b) = (a.colour(), b.colour());
                a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f64>() / 3.0 / COLOUR_OFF
            }
            Self::Writing if sized(1.15) => (a.mark.even().far(&b.mark.even()) / MARK_OFF) as f64,
            _ => f64::MAX,
        }
    }
}

/// One thing in one look: its box in points.
#[derive(Clone, Debug)]
pub struct Thing {
    pub at: [f64; 4],
    pub like: Likeness,
}

impl Thing {
    pub fn middle(&self) -> (f64, f64) {
        (self.at[0] + self.at[2] / 2.0, self.at[1] + self.at[3] / 2.0)
    }

    /// Whether this is a part of `o`, seen a moment before or after: as high
    /// or as wide as that, close by, and clearly smaller the other way.
    fn part_of(&self, o: &Thing) -> bool {
        let gap = |k: usize| (self.at[k].max(o.at[k]) - (self.at[k] + self.at[k + 2]).min(o.at[k] + o.at[k + 2])).max(0.0);
        (0..2).any(|k| {
            let c = 1 - k;
            self.at[k + 2] < o.at[k + 2] * 0.9 && (self.at[c + 2] - o.at[c + 2]).abs() <= 3.0 && (self.at[c] - o.at[c]).abs() <= 3.0 && gap(k) < o.at[k + 2]
        })
    }

    fn holds(&self, (x, y): (f64, f64)) -> bool {
        x >= self.at[0] && y >= self.at[1] && x <= self.at[0] + self.at[2] && y <= self.at[1] + self.at[3]
    }
}

fn pixel(f: &Frame, x: usize, y: usize) -> [u8; 3] {
    let i = (y * f.w + x) * 4;
    [f.data[i], f.data[i + 1], f.data[i + 2]]
}

/// The place without the things on it.
#[derive(Clone)]
struct Ground {
    is: Coarse,
    /// The same, every pixel.
    whole: Frame,
    /// What a spot shows instead, and since when.
    other: Vec<([u8; 3], f64)>,
}

impl Ground {
    /// Of several looks, what each spot showed most of the time.
    fn of(frames: &[&Frame], looks: &[Coarse]) -> Self {
        let mut is = looks[0].clone();
        // What is around a spot that changes: the first one that never does, to
        // each side. A thing that lay there nearly all the time is not the
        // ground, though it was seen more often than that.
        let (w, h) = (is.w, is.h);
        let still: Vec<bool> = (0..w * h).map(|i| looks.iter().all(|l| !differs(l.px[i], looks[0].px[i]))).collect();
        let around = |i: usize| -> Vec<[u8; 3]> {
            let (x, y) = (i % w, i / w);
            let to = |mut at: Box<dyn Iterator<Item = usize>>| at.find(|k| still[*k]).map(|k| looks[0].px[k]);
            [to(Box::new((0..x).rev().map(move |u| y * w + u))), to(Box::new((x + 1..w).map(move |u| y * w + u))), to(Box::new((0..y).rev().map(move |v| v * w + x))), to(Box::new((y + 1..h).map(move |v| v * w + x)))].into_iter().flatten().collect()
        };
        for i in 0..is.px.len() {
            if still[i] {
                continue;
            }
            let near = around(i);
            let fits = |c: [u8; 3]| near.iter().filter(|n| !differs(**n, c)).count();
            let votes = |c: [u8; 3]| looks.iter().filter(|l| !differs(l.px[i], c)).count();
            if let Some(best) = looks.iter().map(|l| l.px[i]).max_by_key(|c| votes(*c)) {
                let like = looks.iter().map(|l| l.px[i]).max_by_key(|c| (fits(*c), votes(*c))).unwrap_or(best);
                is.px[i] = if fits(like) >= fits(best) + 2 { like } else { best };
            }
        }
        let other = is.px.iter().map(|p| (*p, 0.0)).collect();
        let mut me = Self { whole: frames[0].clone(), is, other };
        // Each spot from a look in which nothing lay on it or beside it.
        let (w, h) = (me.is.w, me.is.h);
        let bare: Vec<Vec<bool>> = looks.iter().map(|l| l.px.iter().zip(&me.is.px).map(|(a, b)| !differs(*a, *b)).collect()).collect();
        for i in 0..w * h {
            let (x, y) = (i % w, i / w);
            let free = |b: &Vec<bool>| (y.saturating_sub(1)..(y + 2).min(h)).all(|v| (x.saturating_sub(1)..(x + 2).min(w)).all(|u| b[v * w + u]));
            if let Some(k) = bare.iter().position(free).filter(|k| *k > 0) {
                me.take(frames[k], i);
            }
        }
        me
    }

    /// Spot `i` of `f` is how the place looks.
    fn take(&mut self, f: &Frame, i: usize) {
        let (x, y) = (i % self.is.w * 4, i / self.is.w * 4);
        for row in y..y + 4 {
            let a = (row * f.w + x) * 4;
            self.whole.data[a..a + 16].copy_from_slice(&f.data[a..a + 16]);
        }
    }

    fn goes_on(&mut self, f: &Frame, now: &Coarse, t: f64) {
        for (i, c) in now.px.iter().enumerate() {
            if !differs(*c, self.is.px[i]) || differs(*c, self.other[i].0) {
                self.other[i] = (*c, t);
            } else if t - self.other[i].1 > SETTLED {
                self.is.px[i] = *c;
                self.take(f, i);
            }
        }
    }

    /// Whether this is another place altogether.
    fn is_gone(&self, now: &Coarse) -> bool {
        now.px.len() != self.is.px.len() || now.px.iter().zip(&self.is.px).filter(|(a, b)| differs(**a, **b)).count() * 5 > now.px.len() * 2
    }

    /// What is in `f` that the ground is not.
    fn things(&self, f: &Frame, now: &Coarse) -> Vec<Thing> {
        let on: Vec<bool> = now.px.iter().zip(&self.is.px).map(|(a, b)| differs(*a, *b)).collect();
        patches(&on, now.w, now.h).into_iter().filter_map(|b| self.thing(f, b)).collect()
    }

    fn thing(&self, f: &Frame, b: [usize; 4]) -> Option<Thing> {
        let (x0, y0, x1, y1) = ((b[0] * 4).saturating_sub(4), (b[1] * 4).saturating_sub(4), (b[2] * 4 + 8).min(f.w), (b[3] * 4 + 8).min(f.h));
        let large = |v: usize| v as f64 > LARGE + 12.0;
        if large(x1 - x0) || large(y1 - y0) {
            return None;
        }
        let (w, h) = (x1 - x0, y1 - y0);
        let mut on = vec![false; w * h];
        let mut t = [usize::MAX, usize::MAX, 0, 0];
        for y in 0..h {
            for x in 0..w {
                if differs(pixel(f, x0 + x, y0 + y), pixel(&self.whole, x0 + x, y0 + y)) {
                    on[y * w + x] = true;
                    t = [t[0].min(x), t[1].min(y), t[2].max(x), t[3].max(y)];
                }
            }
        }
        if t[0] == usize::MAX {
            return None;
        }
        let (tw, th) = (t[2] + 1 - t[0], t[3] + 1 - t[1]);
        if (tw as f64) < SMALL || (th as f64) < SMALL {
            return None;
        }
        let shown = (0..tw * th).map(|i| (t[0] + i % tw, t[1] + i / tw)).map(|(x, y)| on[y * w + x].then(|| pixel(f, x0 + x, y0 + y))).collect::<Vec<_>>();
        let mark = Mark::of(&shown, tw, th);
        let mut sums = vec![(0.0, 0.0, [0.0; 3]); CELLS * CELLS];
        for y in 0..th {
            for x in 0..tw {
                let s = &mut sums[y * CELLS / th * CELLS + x * CELLS / tw];
                s.0 += 1.0;
                if on[(t[1] + y) * w + t[0] + x] {
                    s.1 += 1.0;
                    let p = pixel(f, x0 + t[0] + x, y0 + t[1] + y);
                    s.2.iter_mut().zip(p).for_each(|(a, v)| *a += v as f64);
                }
            }
        }
        let cells = sums.into_iter().map(|(n, k, c): (f64, f64, [f64; 3])| (if n > 0.0 { k / n } else { 0.0 }, c.map(|v| if k > 0.0 { v / k } else { 0.0 }))).collect();
        Some(Thing { at: [(x0 + t[0]) as f64, (y0 + t[1]) as f64, tw as f64, th as f64], like: Likeness { size: (tw as f64, th as f64), cells, mark } })
    }
}

/// One kind of thing that came and went.
#[derive(Clone)]
pub struct Kind {
    pub like: Likeness,
    /// In how many looks one was seen.
    pub seen: usize,
    pub size: (f64, f64),
    /// Its picture, with a little of what is around it.
    crop: Frame,
}

/// What was seen of the place, kept between two calls.
pub struct Sight {
    ground: Ground,
    pub kinds: Vec<Kind>,
}

fn cut(f: &Frame, at: [f64; 4]) -> Frame {
    let (x, y) = ((at[0] - 6.0).max(0.0) as usize, (at[1] - 6.0).max(0.0) as usize);
    let (w, h) = ((at[2] as usize + 12).min(f.w - x), (at[3] as usize + 12).min(f.h - y));
    let data = (y..y + h).flat_map(|r| f.data[(r * f.w + x) * 4..(r * f.w + x + w) * 4].iter().copied()).collect();
    Frame { w, h, data, bgra: f.bgra }
}

impl Sight {
    /// From pictures of the same place (one pixel to a point), some time apart.
    pub fn of(looks: &[Frame]) -> Option<Self> {
        let first = looks.first()?;
        let same: Vec<&Frame> = looks.iter().filter(|f| (f.w, f.h) == (first.w, first.h)).collect();
        let coarse: Vec<Coarse> = same.iter().map(|f| Coarse::of(f, 1.0)).collect();
        let ground = Ground::of(&same, &coarse);
        let mut kinds: Vec<Kind> = Vec::new();
        let seen: Vec<Vec<Thing>> = same.iter().zip(&coarse).map(|(f, c)| ground.things(f, c)).collect();
        for (i, f) in same.iter().enumerate() {
            // Half behind an edge, on its way in or out, it is no kind: what
            // it is can't be told yet.
            let beside = [i.checked_sub(1), Some(i + 1)];
            let near = || beside.iter().flatten().filter_map(|k| seen.get(*k)).flatten();
            for t in seen[i].iter().filter(|t| !near().any(|o| t.part_of(o))).cloned() {
                match kinds.iter_mut().map(|k| (k.like.far(&t.like), k)).min_by(|a, b| a.0.total_cmp(&b.0)) {
                    Some((d, k)) if d < SAME => {
                        k.seen += 1;
                        // The whole of it, not one that is still coming in.
                        if t.at[2] * t.at[3] > k.size.0 * k.size.1 {
                            (k.size, k.crop, k.like) = ((t.at[2], t.at[3]), cut(f, t.at), t.like);
                        }
                    }
                    _ => kinds.push(Kind { size: (t.at[2], t.at[3]), crop: cut(f, t.at), like: t.like, seen: 1 }),
                }
            }
        }
        // One seen in a single look is mostly a thing on its way in or out.
        if kinds.iter().filter(|k| k.seen > 1).count() > 1 {
            kinds.retain(|k| k.seen > 1);
        }
        // Lines of text that change, such as a clock, come after the things.
        kinds.sort_by_key(|k| (k.size.0.min(k.size.1) < LINE, std::cmp::Reverse(k.seen)));
        kinds.truncate(MOST_KINDS);
        Some(Self { ground, kinds })
    }

    /// Every kind in a numbered box, four to a row.
    pub fn sheet(&self) -> Frame {
        sheet_of(&self.kinds)
    }

    /// Which kind it is; None: none of them, however alike. One that was not on
    /// the sheet may be the very thing to leave alone.
    fn kind(&self, like: &Likeness, by: By) -> Option<usize> {
        self.kinds.iter().enumerate().map(|(i, k)| (i, by.far(&k.like, like))).min_by(|a, b| a.1.total_cmp(&b.1)).filter(|k| k.1 < 1.0).map(|k| k.0)
    }
}

fn sheet_of(kinds: &[Kind]) -> Frame {
    const BOX: usize = 180;
    let n = kinds.len().max(1);
    let (w, h) = (BOX * n.min(4), BOX * n.div_ceil(4));
    let bgra = kinds.first().is_some_and(|k| k.crop.bgra);
    let mut f = Frame { w, h, data: vec![255; w * h * 4], bgra };
    // All things at one scale, so that large and small ones can be told.
    let line = |k: &Kind| k.size.0.min(k.size.1) < LINE;
    let scale = |k: &Kind| (130.0 / k.crop.w as f64).min(130.0 / k.crop.h as f64).min(3.0);
    let one = kinds.iter().filter(|k| !line(k)).map(scale).fold(3.0, f64::min);
    for (i, k) in kinds.iter().enumerate() {
        let (x0, y0) = (i % 4 * BOX, i / 4 * BOX);
        crate::vision::draw_box(&mut f, (x0, y0, BOX, BOX), 2);
        number(&mut f, i + 1, x0 + 8, y0 + 8);
        let fit = if line(k) { scale(k) } else { one };
        let (cw, ch) = ((k.crop.w as f64 * fit) as usize, (k.crop.h as f64 * fit) as usize);
        let (x1, y1) = (x0 + 42 + (132 - cw.min(132)) / 2, y0 + 42 + (132 - ch.min(132)) / 2);
        for y in 0..ch {
            for x in 0..cw {
                let from = ((y as f64 / fit) as usize).min(k.crop.h - 1) * k.crop.w + ((x as f64 / fit) as usize).min(k.crop.w - 1);
                let to = ((y1 + y) * w + x1 + x) * 4;
                f.data[to..to + 4].copy_from_slice(&k.crop.data[from * 4..from * 4 + 4]);
            }
        }
    }
    f
}

/// Pictures side by side in numbered boxes, in their order.
pub fn strip(pictures: Vec<Frame>) -> Frame {
    let kinds: Vec<Kind> = pictures.into_iter().map(|p| Kind { like: Likeness::default(), seen: 1, size: (p.w as f64, p.h as f64), crop: p }).collect();
    sheet_of(&kinds)
}

/// A number of up to two digits, 14 by 24 points each, drawn with bars.
fn number(f: &mut Frame, n: usize, x: usize, y: usize) {
    // Top, upper left, upper right, middle, lower left, lower right, bottom.
    const BARS: [u8; 10] = [0b1110111, 0b0010010, 0b1011101, 0b1011011, 0b0111010, 0b1101011, 0b1101111, 0b1010010, 0b1111111, 0b1111011];
    const AT: [[usize; 4]; 7] = [[0, 0, 14, 4], [0, 0, 4, 14], [10, 0, 4, 14], [0, 10, 14, 4], [0, 10, 4, 14], [10, 10, 4, 14], [0, 20, 14, 4]];
    for (i, d) in n.to_string().bytes().map(|b| (b - b'0') as usize).enumerate() {
        for (j, [bx, by, bw, bh]) in AT.iter().enumerate().filter(|(j, _)| BARS[d] >> (6 - j) & 1 == 1) {
            let _ = j;
            for row in y + by..y + by + bh {
                let a = (row * f.w + x + i * 18 + bx) * 4;
                for p in f.data[a..a + bw * 4].chunks_exact_mut(4) {
                    p[..3].fill(0);
                }
            }
        }
    }
}

/// One of the wanted things on its way through the looks.
struct Track {
    /// When and where, the newest last.
    path: Vec<(f64, (f64, f64))>,
    pressed: Option<f64>,
    presses: u32,
    /// Which kind it was taken for last.
    kind: Option<usize>,
}

impl Track {
    fn last(&self) -> (f64, (f64, f64)) {
        self.path[self.path.len() - 1]
    }

    /// Points a second.
    fn speed(&self) -> (f64, f64) {
        let p = &self.path[self.path.len().saturating_sub(5)..];
        let n = p.len() as f64;
        let (t, x, y) = (p.iter().map(|p| p.0).sum::<f64>() / n, p.iter().map(|p| p.1.0).sum::<f64>() / n, p.iter().map(|p| p.1.1).sum::<f64>() / n);
        let over = p.iter().map(|p| (p.0 - t).powi(2)).sum::<f64>();
        if over <= 0.0 {
            return (0.0, 0.0);
        }
        (p.iter().map(|p| (p.0 - t) * (p.1.0 - x)).sum::<f64>() / over, p.iter().map(|p| (p.0 - t) * (p.1.1 - y)).sum::<f64>() / over)
    }
}

/// Presses the wanted kinds as they come.
pub struct Player<'a> {
    sight: &'a mut Sight,
    want: Vec<usize>,
    by: By,
    sign: Option<Sign>,
    tracks: Vec<Track>,
    /// Things that were not on the sheet, and when each was last seen.
    fresh: Vec<(Kind, f64)>,
    /// What was there at the last look.
    before: Vec<Thing>,
    /// When one of the wanted was last there.
    pub last_seen: f64,
    /// Kinds that came since the sheet was shown, now at its end.
    pub new_kinds: usize,
    /// When the first of them came.
    since: f64,
    /// The kind that was pressed last.
    pub last_kind: Option<usize>,
}

impl<'a> Player<'a> {
    /// `want`: which of the kinds, counted from 0.
    pub fn new(sight: &'a mut Sight, want: Vec<usize>) -> Self {
        Self { sight, want, by: By::Look, sign: None, tracks: Vec::new(), fresh: Vec::new(), before: Vec::new(), last_seen: 0.0, new_kinds: 0, since: 0.0, last_kind: None }
    }

    /// What makes one wanted: all on the sheet that are like a wanted one in
    /// that are wanted, too.
    pub fn by(mut self, by: By) -> Self {
        self.by = by;
        if by != By::Look {
            let like = |i: usize| &self.sight.kinds[i].like;
            let more: Vec<usize> = (0..self.sight.kinds.len()).filter(|i| !self.want.contains(i) && self.want.iter().any(|k| by.far(like(*k), like(*i)) < 1.0)).collect();
            self.want.extend(more);
        }
        self
    }

    /// A small sign tells the wanted ones from others of about their size.
    pub fn with_sign(mut self, sign: Sign) -> Self {
        self.sign = Some(sign);
        self
    }

    /// Leaves a kind alone from now on. Whether any wanted one is left.
    pub fn leave(&mut self, kind: usize) -> bool {
        self.want.retain(|k| *k != kind);
        self.tracks.retain(|t| t.kind != Some(kind));
        !self.want.is_empty()
    }

    /// Whether it is as like something to leave alone as it is like `k`: then
    /// it is let pass.
    fn in_doubt(&self, x: &Thing, k: usize) -> bool {
        let far = |i: usize| self.by.far(&self.sight.kinds[i].like, &x.like);
        let d = far(k);
        (0..self.sight.kinds.len()).any(|i| !self.want.contains(&i) && far(i) < d + CLEAR)
    }

    fn wanted(&self, f: &Frame, x: &Thing) -> bool {
        if let Some(sign) = self.sign {
            let about = |a: f64, b: f64| a < b * 1.3 && b < a * 1.3;
            return self.want.iter().map(|k| self.sight.kinds[*k].size).any(|s| about(s.0, x.at[2]) && about(s.1, x.at[3])) && sign.on(f, x.at);
        }
        // Not before the whole of it is there.
        let whole = |k: &Kind| x.at[2] >= k.size.0 * 0.93 && x.at[3] >= k.size.1 * 0.93;
        self.sight.kind(&x.like, self.by).is_some_and(|k| self.want.contains(&k) && (self.by == By::Colour || whole(&self.sight.kinds[k])) && !self.in_doubt(x, k))
    }

    /// Whether to show the kinds that are new now. Those that are known are
    /// pressed on meanwhile: each question costs seconds.
    pub fn asks(&self, t: f64) -> bool {
        self.new_kinds > 0 && (t - self.since > GATHERED || t - self.last_seen > IDLE && t - self.since > IDLE)
    }

    /// Whether the place is no longer the one that was looked at.
    pub fn elsewhere(&self, f: &Frame) -> bool {
        self.sight.ground.is_gone(&Coarse::of(f, 1.0))
    }

    /// Something that is not on the sheet, about as large as what is wanted.
    fn unknown(&mut self, f: &Frame, x: &Thing, t: f64) {
        let about = |a: f64, b: f64| a < b * 1.7 && b < a * 1.7;
        if self.sight.kinds.len() >= EVER || !self.want.iter().any(|k| about(self.sight.kinds[*k].size.0, x.at[2]) && about(self.sight.kinds[*k].size.1, x.at[3])) {
            return;
        }
        match self.fresh.iter().position(|k| k.0.like.far(&x.like) < SAME) {
            Some(i) if self.fresh[i].1 < t => {
                (self.fresh[i].0.seen, self.fresh[i].1) = (self.fresh[i].0.seen + 1, t);
                if self.fresh[i].0.seen >= SURE {
                    self.sight.kinds.push(self.fresh.swap_remove(i).0);
                    if self.new_kinds == 0 {
                        self.since = t;
                    }
                    self.new_kinds += 1;
                }
            }
            Some(_) => {}
            None => self.fresh.push((Kind { size: (x.at[2], x.at[3]), crop: cut(f, x.at), like: x.like.clone(), seen: 1 }, t)),
        }
    }

    /// One look at `t`: where to press now, if the press lands `lead` seconds
    /// after it.
    pub fn look(&mut self, f: &Frame, t: f64, lead: f64, may_press: bool) -> Option<(f64, f64)> {
        let now = Coarse::of(f, 1.0);
        if (now.w, now.h) != (self.sight.ground.is.w, self.sight.ground.is.h) {
            return None;
        }
        self.sight.ground.goes_on(f, &now, t);
        let things = self.sight.ground.things(f, &now);
        for x in &things {
            // One that grows or shrinks at an edge comes in or goes out.
            let passes = self.before.iter().any(|o| o.part_of(x) || x.part_of(o));
            if !passes && self.sign.is_none() && self.sight.kind(&x.like, self.by).is_none() {
                self.unknown(f, x, t);
            }
        }
        self.before = things.clone();
        let (wanted, others): (Vec<&Thing>, Vec<&Thing>) = things.iter().partition(|x| self.wanted(f, x));
        let mut free: Vec<((f64, f64), Option<usize>)> = wanted.iter().map(|x| (x.middle(), self.sight.kind(&x.like, self.by))).collect();
        for k in &mut self.tracks {
            let (at, p) = k.last();
            let v = k.speed();
            let due = (p.0 + v.0 * (t - at), p.1 + v.1 * (t - at));
            let off = |q: &(f64, f64)| (q.0 - due.0).hypot(q.1 - due.1);
            if let Some(i) = (0..free.len()).min_by(|a, b| off(&free[*a].0).total_cmp(&off(&free[*b].0))).filter(|i| off(&free[*i].0) < 40.0) {
                let (p, kind) = free.swap_remove(i);
                k.path.push((t, p));
                k.kind = kind;
            }
        }
        self.tracks.retain(|k| t - k.last().0 < 0.25);
        self.tracks.extend(free.into_iter().map(|(p, kind)| Track { path: vec![(t, p)], pressed: None, presses: 0, kind }));
        if !wanted.is_empty() {
            self.last_seen = t;
        }
        if !may_press {
            return None;
        }
        // The one that has been there longest goes first. Its second look
        // tells whether it moves.
        for k in self.tracks.iter_mut().filter(|k| k.last().0 == t && k.path.len() > 1 && k.presses < 3 && k.pressed.is_none_or(|p| t - p > AGAIN)) {
            let (_, p) = k.last();
            let v = k.speed();
            let aim = (p.0 + v.0 * lead, p.1 + v.1 * lead);
            if aim.0 < 0.0 || aim.1 < 0.0 || aim.0 >= f.w as f64 || aim.1 >= f.h as f64 || others.iter().any(|o| o.holds(aim)) {
                continue;
            }
            (k.pressed, k.presses) = (Some(t), k.presses + 1);
            self.last_kind = k.kind;
            return Some(aim);
        }
        None
    }
}

/// Whether the request may hold things that are there for a moment only.
pub fn asked(task: &str) -> bool {
    let task = task.to_lowercase();
    task.split(|c: char| !c.is_alphanumeric()).any(|w| {
        matches!(w, "play" | "game" | "catch" | "whack" | "hit" | "tap" | "pop" | "shoot" | "target" | "targets" | "appear" | "appears" | "vanish" | "vanishes" | "disappear" | "disappears" | "moving" | "chơi" | "đập")
    }) || ["biến mất", "hiện ra", "trò chơi"].iter().any(|w| task.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 800;
    const H: usize = 500;

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Shape {
        Disc,
        Ring,
        Block,
        /// A tag with one of two words on it.
        Word(u8),
        /// A balloon on a string, round or square.
        Round,
        Square,
    }

    /// One thing: shape, colour, when it comes and goes, where, its speed.
    type Actor = (Shape, [u8; 3], f64, f64, (f64, f64), (f64, f64));

    fn place(a: &Actor, t: f64) -> (f64, f64) {
        (a.4.0 + a.5.0 * (t - a.2), a.4.1 + a.5.1 * (t - a.2))
    }

    fn draw(all: &[Actor], t: f64) -> Frame {
        let mut f = Frame { w: W, h: H, data: vec![200; W * H * 4], bgra: false };
        // A place with holes of its own, and a clock.
        for y in 0..H {
            for x in 0..W {
                if x % 160 < 90 && y % 160 < 90 || y < 12 && (x as f64) < 30.0 + 9.0 * t.floor() {
                    f.data[(y * W + x) * 4..(y * W + x) * 4 + 3].copy_from_slice(&[120, 90, 60]);
                }
            }
        }
        for a in all.iter().filter(|a| a.2 <= t && t < a.3) {
            let (cx, cy) = place(a, t);
            for y in -20i32..20 {
                for x in -20i32..20 {
                    let r = ((x * x + y * y) as f64).sqrt();
                    let on = match a.0 {
                        Shape::Disc => r < 20.0,
                        Shape::Ring => r < 20.0 && r > 11.0,
                        Shape::Block | Shape::Word(_) => true,
                        Shape::Round => x.abs() < 1 || ((x as f64 / 11.0).powi(2) + ((y + 7) as f64 / 13.0).powi(2)) < 1.0,
                        Shape::Square => x.abs() < 1 || x.abs() < 11 && (y + 7).abs() < 12,
                    };
                    // Five letters in white; only two of them differ.
                    let letter = matches!(a.0, Shape::Word(w) if (-15..15).contains(&x) && (-8..8).contains(&y) && match (x + 15) / 6 {
                        n @ (0 | 2 | 4) => (x + 15) % 6 < 2 || (y + n).rem_euclid(5) == 0,
                        _ if w == 0 => (x + 15) % 6 < 3,
                        _ => y.abs() < 2 && (x + 15) % 6 < 5,
                    });
                    let (px, py) = (cx as i32 + x, cy as i32 + y);
                    if on && px >= 0 && py >= 0 && (px as usize) < W && (py as usize) < H {
                        let i = (py as usize * W + px as usize) * 4;
                        f.data[i..i + 3].copy_from_slice(if letter { &[255, 255, 255] } else { &a.1 });
                    }
                }
            }
        }
        f
    }

    const RED: [u8; 3] = [220, 30, 40];
    const BLUE: [u8; 3] = [30, 60, 220];

    /// Every second one comes, `good` and `bad` by turns, for `live` seconds.
    fn actors(good: (Shape, [u8; 3]), bad: (Shape, [u8; 3]), live: f64, speed: (f64, f64)) -> Vec<Actor> {
        (0..40).map(|i| {
            let (s, c) = if i % 2 == 0 { good } else { bad };
            let t = 0.3 + 0.55 * i as f64;
            (s, c, t, t + live, (100.0 + (i * 7 % 5) as f64 * 130.0, 80.0 + (i * 3 % 4) as f64 * 100.0), speed)
        }).collect()
    }

    /// Watches, chooses the kinds that are like `good`, plays: how many good
    /// ones were hit, how many bad ones, and how many presses hit nothing.
    fn play(good: (Shape, [u8; 3]), bad: (Shape, [u8; 3]), live: f64, speed: (f64, f64)) -> (usize, usize, usize, usize) {
        let mut all = actors(good, bad, live, speed);
        let looks: Vec<Frame> = (0..17).map(|i| draw(&all, i as f64 * 0.18)).collect();
        let mut sight = Sight::of(&looks).unwrap();
        let like = |g: (Shape, [u8; 3])| {
            let bare = draw(&[], 0.0);
            let one = draw(&[(g.0, g.1, 0.0, 1.0, (130.0, 130.0), (0.0, 0.0))], 0.0);
            let ground = Ground::of(&[&bare], &[Coarse::of(&bare, 1.0)]);
            ground.things(&one, &Coarse::of(&one, 1.0)).remove(0).like
        };
        let (g, b) = (like(good), like(bad));
        let want: Vec<usize> = (0..sight.kinds.len()).filter(|i| sight.kinds[*i].like.far(&g) < sight.kinds[*i].like.far(&b) && sight.kinds[*i].like.far(&g) < 27.0).collect();
        assert!(!want.is_empty() && want.len() < sight.kinds.len(), "{} kinds", sight.kinds.len());
        let kinds = sight.kinds.len();
        let mut p = Player::new(&mut sight, want);
        let (mut hit, mut wrong, mut air) = (0, 0, 0);
        let mut t = 6.0;
        while t < 20.0 {
            let aim = p.look(&draw(&all, t), t, 0.15, true);
            if let Some((x, y)) = aim {
                let then = t + 0.15;
                let on = all.iter().position(|a| a.2 <= then && then < a.3 && (place(a, then).0 - x).hypot(place(a, then).1 - y) < 20.0);
                match on {
                    Some(i) if all[i].0 == good.0 && all[i].1 == good.1 => {
                        hit += 1;
                        all[i].3 = then;
                    }
                    Some(_) => wrong += 1,
                    None => air += 1,
                }
            }
            t += 0.12;
        }
        (hit, wrong, air, kinds)
    }

    #[test]
    fn the_wanted_ones_are_pressed_and_no_others() {
        for (good, bad) in [((Shape::Disc, RED), (Shape::Disc, BLUE)), ((Shape::Ring, RED), (Shape::Block, RED)), ((Shape::Disc, BLUE), (Shape::Ring, BLUE))] {
            for (live, speed) in [(0.9, (0.0, 0.0)), (2.0, (0.0, 0.0)), (2.5, (45.0, 0.0)), (2.5, (-30.0, 25.0))] {
                let (hit, wrong, air, kinds) = play(good, bad, live, speed);
                // Some 12 good ones come in the 14 seconds.
                assert!(hit >= 9 && wrong == 0 && air <= 2, "{good:?} {bad:?} {live} {speed:?}: {hit} hit, {wrong} wrong, {air} missed, {kinds} kinds");
            }
        }
    }

    #[test]
    fn two_that_differ_in_a_word_or_a_corner_are_two_kinds() {
        for (good, bad) in [(Shape::Word(0), Shape::Word(1)), (Shape::Round, Shape::Square)] {
            let all: Vec<Actor> = (0..40).map(|i| {
                let t = 0.1 + 0.6 * i as f64;
                (if i % 2 == 0 { good } else { bad }, RED, t, t + 1.0, (100.0 + (i * 7 % 5) as f64 * 130.0, 80.0 + (i * 3 % 4) as f64 * 100.0), (0.0, 0.0))
            }).collect();
            let looks: Vec<Frame> = (0..17).map(|i| draw(&all, i as f64 * 0.18)).collect();
            let mut sight = Sight::of(&looks).unwrap();
            let big = |k: &Kind| k.size.0 > 18.0 && k.size.1 > 30.0;
            assert_eq!(sight.kinds.iter().filter(|k| big(k)).count(), 2, "{good:?}");
            // The kind of the first thing that came.
            let first = sight.ground.things(&looks[1], &Coarse::of(&looks[1], 1.0));
            let want = first.iter().find_map(|x| sight.kind(&x.like, By::Look).filter(|k| big(&sight.kinds[*k]))).unwrap();
            let mut p = Player::new(&mut sight, vec![want]);
            let (mut t, mut wrong, mut right) = (4.0, 0, 0);
            while t < 16.0 {
                if let Some((x, y)) = p.look(&draw(&all, t), t, 0.1, true) {
                    let on = |s: Shape| all.iter().any(|a| a.0 == s && a.2 <= t && t < a.3 && (a.4.0 - x).hypot(a.4.1 - y) < 20.0);
                    wrong += on(bad) as u32;
                    right += on(good) as u32;
                }
                t += 0.12;
            }
            assert!(wrong == 0 && right >= 8, "{good:?}: {right} right, {wrong} wrong");
        }
    }

    /// Boxes with one of two words, written small, come in from behind the
    /// left edge of a belt and go over it.
    fn belt(t: f64) -> Frame {
        const WORDS: [[&str; 7]; 2] = [
            ["#   #  ###   ### ", "#   # #   # #    ", "#   # #   # #    ", "##### #   #  ### ", "#   # #   #     #", "#   # #   #     #", "#   #  ###  #### "],
            ["####   ###  #### ", "#   # #   # #   #", "#   # #   # #   #", "####  #   # #   #", "#     #   # #   #", "#     #   # #   #", "#      ###  #### "],
        ];
        let mut f = Frame { w: W, h: H, data: vec![200; W * H * 4], bgra: false };
        let mut fill = |x: f64, y: f64, w: f64, h: f64, c: [u8; 3]| {
            for row in y as usize..(y + h) as usize {
                for col in x.max(60.0) as usize..(x + w).clamp(60.0, 700.0) as usize {
                    f.data[(row * W + col) * 4..(row * W + col) * 4 + 3].copy_from_slice(&c);
                }
            }
        };
        fill(60.0, 100.0, 640.0, 150.0, [80, 78, 74]);
        for i in 0..40 {
            let x = 60.0 - 104.0 + 400.0 * (t - 0.2 - 1.2 * i as f64);
            if x < -50.0 || x > 700.0 {
                continue;
            }
            fill(x, 144.0, 104.0, 62.0, [217, 163, 90]);
            for (r, line) in WORDS[usize::from(i % 3 == 1)].iter().enumerate() {
                for (c, _) in line.bytes().enumerate().filter(|(_, b)| *b == b'#') {
                    fill(x + 35.0 + 2.0 * c as f64, 168.0 + 2.0 * r as f64, 2.0, 2.0, [51, 48, 43]);
                }
            }
        }
        f
    }

    #[test]
    fn boxes_that_differ_in_a_small_word_only_are_two_kinds() {
        let looks: Vec<Frame> = (0..17).map(|i| belt(i as f64 * 0.18)).collect();
        let mut sight = Sight::of(&looks).unwrap();
        // Both, whole; none of those that were half behind the edge.
        let sizes: Vec<(f64, f64)> = sight.kinds.iter().map(|k| k.size).collect();
        assert!(sizes.len() == 2 && sizes.iter().all(|s| s.0 > 100.0), "{sizes:?}");
        let f = belt(1.0);
        let want = sight.ground.things(&f, &Coarse::of(&f, 1.0)).iter().find_map(|x| sight.kind(&x.like, By::Look)).unwrap();
        let mut p = Player::new(&mut sight, vec![want]);
        let (mut t, mut right, mut wrong) = (4.0, 0, 0);
        while t < 24.0 {
            if let Some((x, _)) = p.look(&belt(t), t, 0.1, true) {
                let on = (0..40).find(|i| { let l = 60.0 - 104.0 + 400.0 * (t + 0.1 - 0.2 - 1.2 * *i as f64); x >= l && x <= l + 104.0 });
                match on { Some(i) if i % 3 == 1 => wrong += 1, Some(_) => right += 1, None => {} }
            }
            t += 0.07;
        }
        assert!(wrong == 0 && right >= 9 && p.new_kinds == 0, "{right} right, {wrong} wrong, {} new", p.new_kinds);
    }

    #[test]
    fn one_figure_is_pressed_in_any_colour() {
        // Blocks with one of two words, each time in another colour.
        let colours = [RED, BLUE, [30, 120, 60], [190, 110, 20], [110, 60, 190]];
        let all: Vec<Actor> = (0..50).map(|i| {
            let t = 0.1 + 0.6 * i as f64;
            (Shape::Word((i % 2) as u8), colours[i * 3 % 5], t, t + 1.0, (100.0 + (i * 7 % 5) as f64 * 130.0, 80.0 + (i * 3 % 4) as f64 * 100.0), (0.0, 0.0))
        }).collect();
        let looks: Vec<Frame> = (0..17).map(|i| draw(&all, i as f64 * 0.18)).collect();
        let mut sight = Sight::of(&looks).unwrap();
        let first = sight.ground.things(&looks[1], &Coarse::of(&looks[1], 1.0));
        let want = first.iter().find_map(|x| sight.kind(&x.like, By::Look).filter(|k| sight.kinds[*k].size.1 > 30.0)).unwrap();
        let mut p = Player::new(&mut sight, vec![want]).by(By::Writing);
        let (mut t, mut wrong, mut right) = (4.0, 0, 0);
        while t < 28.0 {
            if let Some((x, y)) = p.look(&draw(&all, t), t, 0.1, true) {
                let on = |s: Shape| all.iter().any(|a| a.0 == s && a.2 <= t && t < a.3 && (a.4.0 - x).hypot(a.4.1 - y) < 20.0);
                wrong += on(Shape::Word(1)) as u32;
                right += on(Shape::Word(0)) as u32;
            }
            t += 0.12;
        }
        assert!(wrong == 0 && right >= 16 && p.new_kinds == 0, "{right} right, {wrong} wrong, {} new", p.new_kinds);
    }

    /// Plays with what is `first` on the sheet wanted, by `by`: how many that
    /// `good` says are right were pressed, and how many others.
    fn plays(all: &[Actor], by: By, good: impl Fn(&Actor) -> bool) -> (usize, usize, usize) {
        let looks: Vec<Frame> = (0..17).map(|i| draw(all, i as f64 * 0.18)).collect();
        let mut sight = Sight::of(&looks).unwrap();
        let first = sight.ground.things(&looks[1], &Coarse::of(&looks[1], 1.0));
        let want = first.iter().find_map(|x| sight.kind(&x.like, By::Look).filter(|k| sight.kinds[*k].size.1 > 24.0)).unwrap();
        let mut p = Player::new(&mut sight, vec![want]).by(by);
        let (mut t, mut right, mut wrong) = (4.0, 0, 0);
        while t < 28.0 {
            if let Some((x, y)) = p.look(&draw(all, t), t, 0.1, true) {
                for a in all.iter().filter(|a| a.2 <= t && t < a.3 && (place(a, t + 0.1).0 - x).hypot(place(a, t + 0.1).1 - y) < 20.0) {
                    if good(a) { right += 1 } else { wrong += 1 }
                }
            }
            t += 0.12;
        }
        (right, wrong, p.new_kinds)
    }

    #[test]
    fn one_shape_is_pressed_in_any_colour_and_one_colour_in_any_shape() {
        let colours = [RED, BLUE, [30, 120, 60], [190, 110, 20], [110, 60, 190]];
        let at = |i: usize| (100.0 + (i * 7 % 5) as f64 * 120.0, 80.0 + (i * 3 % 4) as f64 * 100.0);
        let all = |kind: &dyn Fn(usize) -> (Shape, [u8; 3])| -> Vec<Actor> {
            (0..50).map(|i| { let (s, c) = kind(i); let t = 0.1 + 0.6 * i as f64; (s, c, t, t + 1.3, at(i), (40.0, 0.0)) }).collect()
        };
        let shapes = all(&|i| (if i % 2 == 0 { Shape::Disc } else { Shape::Block }, colours[i * 3 % 5]));
        let (right, wrong, new) = plays(&shapes, By::Shape, |a| a.0 == Shape::Disc);
        assert!(wrong == 0 && right >= 16 && new == 0, "shape: {right} right, {wrong} wrong, {new} new");
        // By all of how they look it is far fewer.
        assert!(plays(&shapes, By::Look, |a| a.0 == Shape::Disc).0 < 10);
        let hues = all(&|i| (if i % 3 == 0 { Shape::Disc } else { Shape::Block }, if i % 2 == 0 { RED } else { [150, 90, 40] }));
        let (right, wrong, new) = plays(&hues, By::Colour, |a| a.1 == RED);
        assert!(wrong == 0 && right >= 16 && new == 0, "colour: {right} right, {wrong} wrong, {new} new");
    }

    #[test]
    fn a_sign_is_found_in_either_order_of_the_colours() {
        let red = |bgra: bool| Frame { w: 40, h: 40, data: (0..1600).flat_map(|_| if bgra { [40, 40, 210, 255] } else { [210, 40, 40, 255] }).collect(), bgra };
        for bgra in [false, true] {
            assert!(Sign::shows(&red(bgra), [0.0, 0.0, 40.0, 40.0], [210, 40, 40]));
            assert!(!Sign::shows(&red(bgra), [0.0, 0.0, 40.0, 40.0], [40, 90, 220]));
        }
    }

    #[test]
    fn a_small_sign_tells_things_of_any_colour_apart() {
        let tones = [[243, 227, 195], [223, 120, 90], [90, 130, 220], [227, 240, 220], [250, 170, 40]];
        // One every 0.6 seconds for 1.4: green or grey signs on the corner.
        let spot = |i: usize| (40 + (i * 7 % 5) * 150, 40 + (i * 3 % 3) * 150);
        let good = |i: usize| i * 5 % 7 < 4;
        let there = |i: usize, t: f64| (0.2 + 0.6 * i as f64..1.6 + 0.6 * i as f64).contains(&t);
        let show = |t: f64| {
            let mut f = draw(&[], 0.0);
            for i in (0..50).filter(|i| there(*i, t)) {
                let (x, y) = spot(i);
                for (u, v) in (0..90usize).flat_map(|v| (0..110usize).map(move |u| (u, v))) {
                    let sign = (u as f64 - 97.0).hypot(v as f64 - 13.0) < 10.0;
                    let c = if !sign { tones[i * 3 % 5] } else if good(i) { [47, 158, 68] } else { [125, 125, 130] };
                    let a = ((y + v) * W + x + u) * 4;
                    f.data[a..a + 3].copy_from_slice(&c);
                }
            }
            f
        };
        let mut sight = Sight::of(&(0..17).map(|i| show(i as f64 * 0.18)).collect::<Vec<_>>()).unwrap();
        // The planner's guess of the colours is a rough one.
        let sign = Sign { has: [40, 170, 60], never: Some([128, 128, 128]) };
        let mut p = Player::new(&mut sight, vec![0]).with_sign(sign);
        let (mut t, mut right, mut wrong) = (4.0, 0, 0);
        while t < 28.0 {
            if let Some((x, y)) = p.look(&show(t), t, 0.1, true) {
                for i in (0..50).filter(|i| there(*i, t) && (spot(*i).0 as f64 + 55.0 - x).abs() < 50.0 && (spot(*i).1 as f64 + 45.0 - y).abs() < 40.0) {
                    if good(i) { right += 1 } else { wrong += 1 }
                }
            }
            t += 0.12;
        }
        assert!(wrong == 0 && right >= 16 && p.new_kinds == 0, "{right} right, {wrong} wrong, {} new", p.new_kinds);
    }

    #[test]
    fn the_known_ones_are_pressed_on_while_new_kinds_are_gathered() {
        // Discs all the time; from 5 seconds on blocks in between.
        let all: Vec<Actor> = (0..40).map(|i| {
            let t = 0.3 + 0.5 * i as f64;
            (if t > 5.0 && i % 2 == 1 { Shape::Block } else { Shape::Disc }, RED, t, t + 1.0, (100.0 + (i * 7 % 5) as f64 * 130.0, 80.0 + (i * 3 % 4) as f64 * 100.0), (0.0, 0.0))
        }).collect();
        let mut sight = Sight::of(&(0..17).map(|i| draw(&all, i as f64 * 0.18)).collect::<Vec<_>>()).unwrap();
        let mut p = Player::new(&mut sight, vec![0]);
        let (mut t, mut presses, mut came) = (4.5, 0, None);
        while t < 14.0 && !p.asks(t) {
            let pressed = p.look(&draw(&all, t), t, 0.1, true).is_some();
            if p.new_kinds > 0 {
                came.get_or_insert(t);
                presses += usize::from(pressed);
            }
            t += 0.12;
        }
        let waited = t - came.unwrap();
        assert!(presses >= 2 && (1.0..3.5).contains(&waited), "{presses} presses in {waited} s");
    }

    #[test]
    fn a_likeness_that_comes_later_is_told_and_not_pressed() {
        // Only discs come while it is looked at; from 5 seconds on, rings and
        // blocks of the same colour come too.
        for late in [Shape::Ring, Shape::Block] {
            let all: Vec<Actor> = (0..30).map(|i| {
                let t = 0.3 + 0.7 * i as f64;
                (if t > 5.0 && i % 2 == 1 { late } else { Shape::Disc }, RED, t, t + 1.0, (100.0 + (i * 7 % 5) as f64 * 130.0, 80.0 + (i * 3 % 4) as f64 * 100.0), (0.0, 0.0))
            }).collect();
            let mut sight = Sight::of(&(0..17).map(|i| draw(&all, i as f64 * 0.18)).collect::<Vec<_>>()).unwrap();
            assert_eq!(sight.kinds.len(), 1);
            let mut p = Player::new(&mut sight, vec![0]);
            let (mut t, mut wrong, mut told) = (4.0, 0, false);
            while t < 12.0 && !told {
                if let Some((x, y)) = p.look(&draw(&all, t), t, 0.1, true) {
                    wrong += all.iter().any(|a| a.0 == late && a.2 <= t && t < a.3 && (a.4.0 - x).hypot(a.4.1 - y) < 20.0) as u32;
                }
                told = p.new_kinds > 0;
                t += 0.12;
            }
            assert!(wrong == 0 && told, "{late:?}: {wrong} wrong, told {told}");
            assert_eq!(sight.kinds.len(), 2);
        }
    }

    #[test]
    fn numbers_on_things_that_glow_are_told_apart() {
        // A round thing, lighter in its middle, with a dark number on it.
        let mark = |n: usize, off: usize| {
            let (w, h) = (86, 100);
            let mut f = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
            for (i, p) in f.data.chunks_exact_mut(4).enumerate() {
                let r = ((i % w) as f64 - 43.0).hypot((i / w) as f64 - 50.0) / 50.0;
                p.copy_from_slice(&[255, (190.0 - 90.0 * r.min(1.0)) as u8, (110.0 - 90.0 * r.min(1.0)) as u8, 255]);
            }
            number(&mut f, n, 27 + off, 38);
            let px: Vec<Option<[u8; 3]>> = f.data.chunks_exact(4).map(|p| Some([p[0], p[1], p[2]])).collect();
            Mark::of(&px, w, h)
        };
        assert!(mark(45, 0).far(&mark(45, 1)) < MARK_OFF);
        for (a, b) in [(45, 46), (25, 26), (20, 28), (40, 48), (15, 16)] {
            let d = mark(a, 0).far(&mark(b, 1));
            assert!(d > MARK_OFF, "{a} {b} {d}");
        }
    }

    #[test]
    fn the_sheet_keeps_large_and_small_apart() {
        let kind = |w: usize, h: usize| {
            let crop = Frame { w, h, data: [200, 30, 30, 255].repeat(w * h), bgra: false };
            Kind { size: (w as f64, h as f64), like: Likeness { size: (w as f64, h as f64), cells: vec![(1.0, [200.0, 30.0, 30.0]); CELLS * CELLS], mark: Mark::default() }, crop, seen: 3 }
        };
        let f = Frame { w: 400, h: 300, data: vec![255; 400 * 300 * 4], bgra: false };
        let sight = Sight { ground: Ground::of(&[&f], &[Coarse::of(&f, 1.0)]), kinds: vec![kind(154, 70), kind(77, 35)] };
        let sheet = sight.sheet();
        let wide = |x0: usize| (x0..x0 + 180).filter(|x| (0..sheet.h).any(|y| sheet.data[(y * sheet.w + x) * 4..][..3] == [200, 30, 30])).count() as f64;
        assert!((wide(0) / wide(180) - 2.0).abs() < 0.1, "{} {}", wide(0), wide(180));
    }

    #[test]
    fn the_sheet_shows_each_kind_with_its_number() {
        let all = actors((Shape::Disc, RED), (Shape::Block, BLUE), 1.0, (0.0, 0.0));
        let s = Sight::of(&(0..17).map(|i| draw(&all, i as f64 * 0.18)).collect::<Vec<_>>()).unwrap();
        assert!((2..=6).contains(&s.kinds.len()), "{}", s.kinds.len());
        let f = s.sheet();
        assert_eq!(f.w, 180 * s.kinds.len().min(4));
        for c in [RED, BLUE] {
            assert!(f.data.chunks_exact(4).filter(|p| p[..3] == c).count() > 500);
        }
        assert!(Sight::of(&[]).is_none());
    }

    /// An arrow with soft edges, pointing left or up, its middle anywhere
    /// between two pixels.
    fn arrow(f: &mut Frame, (cx, cy): (f64, f64), up: bool) {
        for y in cy as usize - 30..cy as usize + 30 {
            for x in cx as usize - 30..cx as usize + 30 {
                let hits = (0..16).filter(|k| {
                    let (u, v) = (x as f64 + (k % 4) as f64 / 4.0 - cx, y as f64 + (k / 4) as f64 / 4.0 - cy);
                    let (u, v) = if up { (v, u) } else { (u, v) };
                    u > -25.0 && u < -5.0 && v.abs() < (u + 25.0) * 0.85 || (-5.0..25.0).contains(&u) && v.abs() < 7.0
                }).count() as u32;
                let i = (y * W + x) * 4;
                for (c, on) in [244u32, 234, 208].into_iter().enumerate() {
                    f.data[i + c] = ((f.data[i + c] as u32 * (16 - hits) + on * hits) / 16) as u8;
                }
            }
        }
    }

    #[test]
    fn one_that_lies_there_nearly_all_the_time_is_seen_and_hardly_split() {
        // Gone in the first and the last looks only, and drifting slowly.
        let all = [(90.0, 80.0, false), (230.0, 90.0, true), (90.0, 200.0, false), (230.0, 210.0, false)];
        let looks: Vec<Frame> = (0..18).map(|i| {
            let mut f = Frame { w: W, h: H, data: [16, 52, 58, 255].repeat(W * H), bgra: false };
            for (k, (x, y, up)) in all.iter().enumerate().filter(|_| (2..16).contains(&i)) {
                arrow(&mut f, (x + i as f64 * 0.37 * k as f64, y + i as f64 * 0.23), *up);
            }
            f
        }).collect();
        let s = Sight::of(&looks).unwrap();
        let of = |up: bool| s.kinds.iter().filter(|k| (k.size.1 > k.size.0) == up).map(|k| k.seen).collect::<Vec<_>>();
// One arrow may have two numbers, not one for every place it was in.
        assert!(of(false).len() <= 2 && of(true).len() <= 2, "{:?}", s.kinds.iter().map(|k| (k.size, k.seen)).collect::<Vec<_>>());
        assert!(of(false).iter().sum::<usize>() >= 40 && of(true).iter().sum::<usize>() >= 13, "{:?} {:?}", of(false), of(true));
    }

    #[test]
    fn another_place_is_told() {
        let looks: Vec<Frame> = (0..5).map(|i| draw(&[], i as f64)).collect();
        let mut s = Sight::of(&looks).unwrap();
        let p = Player::new(&mut s, vec![]);
        assert!(!p.elsewhere(&looks[3]));
        assert!(p.elsewhere(&Frame { w: W, h: H, data: vec![10; W * H * 4], bgra: false }));
    }

    #[test]
    fn only_requests_about_such_things_get_it() {
        assert!(asked("Play the game") && asked("Catch ten mice before they vanish") && asked("Chơi trò đập chuột"));
        assert!(!asked("Bắt đầu cuộc họp") && !asked("Order two teas and pay"));
    }
}
