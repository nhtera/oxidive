//! Pictures that show one after another in the same place: what stood there,
//! each once and in its order. `flash.rs` tells places that light up.
use crate::flash::{differs, patches, Coarse};
use crate::vision::Frame;

/// How long the look from before the press counts as what stands there.
const BEFORE: f64 = 1.5;
/// The shortest and the longest time of one picture.
const SHORT: f64 = 0.15;
const LONG: f64 = 3.2;
/// What changed this soon after the press is the page's answer to it: a
/// button that turned grey, a line of words.
const ANSWER: f64 = 0.3;
/// The least side of one, in points.
const SIDE: f64 = 20.0;
/// How far the middles of pictures in one place lie apart, in points.
const PLACE: f64 = 40.0;
/// Points to a spot of a coarse picture.
const STEP: f64 = 4.0;

pub struct Slide {
    pub from: f64,
    pub to: f64,
    pub picture: Frame,
    at: [f64; 4],
}

struct Open {
    at: [usize; 4],
    from: f64,
    most: usize,
    widest: usize,
    picture: Option<Frame>,
    calm: bool,
    /// Looks at it, and those in which it stood still.
    looks: (usize, usize),
}

#[derive(Default)]
pub struct Slides {
    /// The colours a spot has had, and for how long each.
    had: Vec<[([u8; 3], f64); 3]>,
    was: Vec<[u8; 3]>,
    w: usize,
    h: usize,
    wide: f64,
    last: f64,
    open: Vec<Open>,
    done: Vec<Slide>,
}

fn area(b: &[usize; 4]) -> usize {
    (b[2] + 1 - b[0]) * (b[3] + 1 - b[1])
}

fn near(a: &[usize; 4], b: &[usize; 4]) -> bool {
    a[0] <= b[2] + 3 && b[0] <= a[2] + 3 && a[1] <= b[3] + 3 && b[1] <= a[3] + 3
}

fn join(a: &mut [usize; 4], b: &[usize; 4]) {
    *a = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
}

fn cut(f: &Frame, scale: f64, b: &[usize; 4]) -> Frame {
    let side = |v: f64, most: usize| ((v / STEP).max(0.0) * STEP) as usize % (most + 1);
    let (pw, ph) = ((f.w as f64 / scale) as usize, (f.h as f64 / scale) as usize);
    let (x, y) = (side(b[0] as f64 * STEP - 6.0, pw), side(b[1] as f64 * STEP - 6.0, ph));
    let (w, h) = ((((b[2] + 1) as f64 * STEP) as usize + 6).min(pw) - x, (((b[3] + 1) as f64 * STEP) as usize + 6).min(ph) - y);
    let mut data = Vec::with_capacity(w * h * 4);
    for r in y..y + h {
        let row = ((r as f64 + 0.5) * scale) as usize * f.w;
        for c in x..x + w {
            let i = (row + ((c as f64 + 0.5) * scale) as usize) * 4;
            data.extend_from_slice(&f.data[i..i + 4]);
        }
    }
    Frame { w, h, data, bgra: f.bgra }
}

impl Slides {
    pub fn new(before: &Frame, scale: f64) -> Self {
        let c = Coarse::of(before, scale);
        let had = c.px.iter().map(|p| [(*p, BEFORE), ([0; 3], 0.0), ([0; 3], 0.0)]).collect();
        Self { had, was: c.px, w: c.w, h: c.h, wide: before.w as f64 / scale, ..Self::default() }
    }

    pub fn look(&mut self, f: &Frame, t: f64) {
        let scale = f.w as f64 / self.wide;
        let now = Coarse::of(f, scale);
        let dt = (t - std::mem::replace(&mut self.last, t)).clamp(0.0, 0.5);
        if (now.w, now.h) != (self.w, self.h) {
            return;
        }
        let mut on = vec![false; now.px.len()];
        for ((had, c), on) in self.had.iter_mut().zip(&now.px).zip(&mut on) {
            let i = (0..3).find(|i| had[*i].1 > 0.0 && !differs(had[*i].0, *c)).unwrap_or_else(|| {
                let i = if had[1].1 <= had[2].1 { 1 } else { 2 };
                had[i] = (*c, 0.0);
                i
            });
            had[i].1 += dt.max(0.001);
            if i > 0 && had[i].1 > had[0].1 {
                had.swap(0, i);
            }
            *on = differs(had[0].0, *c);
        }
        let mut boxes: Vec<[usize; 4]> = Vec::new();
        for b in patches(&on, self.w, self.h) {
            let mut b = b;
            while let Some(i) = boxes.iter().position(|o| near(o, &b)) {
                join(&mut b, &boxes.swap_remove(i));
            }
            boxes.push(b);
        }
        // Not the page drawn anew.
        boxes.retain(|b| area(b) * 4 < self.w * self.h);
        let count = |b: &[usize; 4], of: &dyn Fn(usize) -> bool| (b[1]..=b[3]).flat_map(|y| (b[0]..=b[2]).map(move |x| (x, y))).filter(|(x, y)| of(y * self.w + x)).count();
        let mut open: Vec<Open> = Vec::new();
        for mut o in std::mem::take(&mut self.open) {
            let Some(i) = boxes.iter().position(|b| near(b, &o.at)) else {
                Self::close(&mut self.done, o, t);
                continue;
            };
            let b = boxes.swap_remove(i);
            let (full, turned) = (count(&b, &|i| on[i]), count(&b, &|i| differs(now.px[i], self.was[i])));
            // Another picture right after this one, without a pause.
            if o.calm && t - o.from > 0.3 && turned * 2 >= full.max(1) {
                Self::close(&mut self.done, o, t);
                open.push(Open { at: b, from: t, most: full, widest: area(&b), picture: Some(cut(f, scale, &b)), calm: false, looks: (1, 0) });
                continue;
            }
            join(&mut o.at, &b);
            o.calm = turned * 8 < full;
            o.looks = (o.looks.0 + 1, o.looks.1 + usize::from(o.calm));
            o.widest = o.widest.max(area(&b));
            if full * 20 >= o.most * 19 {
                o.picture = Some(cut(f, scale, &b));
            }
            o.most = o.most.max(full);
            open.push(o);
        }
        open.extend(boxes.into_iter().map(|b| Open { at: b, from: t, most: count(&b, &|i| on[i]), widest: area(&b), picture: Some(cut(f, scale, &b)), calm: false, looks: (1, 0) }));
        self.open = open;
        self.was = now.px;
    }

    fn close(done: &mut Vec<Slide>, o: Open, t: f64) {
        let at = [o.at[0], o.at[1], o.at[2] + 1 - o.at[0], o.at[3] + 1 - o.at[1]].map(|v| v as f64 * STEP);
        // One that leaves a trail or never stands still moves.
        if (SHORT..LONG).contains(&(t - o.from)) && at[2].min(at[3]) >= SIDE && area(&o.at) <= o.widest * 3 && o.looks.1 * 5 >= o.looks.0 && done.len() < 200
            && let Some(picture) = o.picture
        {
            done.push(Slide { from: o.from, to: t, picture, at });
        }
    }

    /// Those that showed in one place, when that is what was shown.
    fn group(&self) -> Vec<usize> {
        let mid = |s: &Slide| (s.at[0] + s.at[2] / 2.0, s.at[1] + s.at[3] / 2.0);
        let size = |s: &Slide| s.at[2] * s.at[3];
        let beside = |a: &Slide, b: &Slide| (mid(a).0 - mid(b).0).hypot(mid(a).1 - mid(b).1) < PLACE;
        let mut best: (f64, Vec<usize>) = (0.0, Vec::new());
        for s in &self.done {
            let all: Vec<usize> = (0..self.done.len()).filter(|i| beside(s, &self.done[*i])).collect();
            let mean = all.iter().map(|i| size(&self.done[*i])).sum::<f64>() / all.len() as f64;
            if all.len() > 1 && mean > best.0 {
                best = (mean, all);
            }
        }
        let (mean, all) = best;
        let others = self.done.iter().enumerate().filter(|(i, s)| !all.contains(i) && s.from > ANSWER && size(s) * 3.0 >= mean).count();
        if all.len() > others * 2 { all } else { Vec::new() }
    }

    pub fn count(&self) -> usize {
        self.group().len()
    }

    pub fn end(&self) -> f64 {
        self.group().last().map_or(0.0, |i| self.done[*i].to)
    }

    /// Whether a picture far larger than `least` square points showed just
    /// now, or stands there: another one may follow.
    pub fn just_now(&self, least: f64) -> bool {
        let large = |w: f64, h: f64| w.min(h) >= SIDE * 2.0 && w * h > least * 3.0;
        self.done.iter().any(|s| s.from > ANSWER && self.last - s.to < 2.0 && large(s.at[2], s.at[3]))
            || self.open.iter().any(|o| o.from > ANSWER && self.last - o.from < LONG && o.looks.1 > 0 && large((o.at[2] + 1 - o.at[0]) as f64 * STEP, (o.at[3] + 1 - o.at[1]) as f64 * STEP))
    }

    pub fn goes_on(&self) -> bool {
        let g = self.group();
        let Some(end) = g.last().map(|i| self.done[*i].to) else { return false };
        let gap = g.windows(2).map(|w| self.done[w[1]].from - self.done[w[0]].from).fold(0.0, f64::max);
        self.last - end < (gap * 1.5).max(1.2)
    }

    pub fn take(&mut self) -> Vec<Slide> {
        let g = self.group();
        std::mem::take(&mut self.done).into_iter().enumerate().filter(|(i, _)| g.contains(i)).map(|(_, s)| s).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board with a picture in the middle, a clock, a thing that sweeps
    /// over the page and four small tiles.
    fn scene(t: f64, shown: &[(u8, f64, f64)], tiles: &[(usize, f64, f64)], sweep: bool) -> Frame {
        let (w, h) = (600, 400);
        let mut f = Frame { w, h, data: vec![240; w * h * 4], bgra: false };
        let mut fill = |x: usize, y: usize, bw: usize, bh: usize, c: u8| (y..y + bh).for_each(|r| f.data[(r * w + x) * 4..(r * w + x + bw) * 4].fill(c));
        for (kind, from, to) in shown.iter().filter(|s| s.1 <= t && t < s.2) {
            let _ = (from, to);
            match kind {
                0 => fill(260, 100, 80, 80, 20),
                1 => (0..8).for_each(|i| fill(260 + i * 10, 170 - i * 10, 12, 12 + i * 10, 60)),
                _ => (fill(260, 130, 80, 20, 20), fill(290, 100, 20, 80, 20)).0,
            }
        }
        for (i, ..) in tiles.iter().filter(|s| s.1 <= t && t < s.2) {
            fill(40 + i * 130, 280, 90, 80, 30);
        }
        fill(540, 10, 8 + 6 * (t as usize % 3), 12, 30);
        if sweep {
            fill((t * 200.0) as usize % 560, 200, 30, 180, 120);
        }
        f
    }

    fn run(shown: &[(u8, f64, f64)], tiles: &[(usize, f64, f64)], sweep: bool) -> (Slides, f64) {
        let mut s = Slides::new(&scene(0.0, &[], &[], sweep), 1.0);
        let mut ended = 0.0;
        for i in 1..120 {
            let t = i as f64 * 0.07;
            s.look(&scene(t, shown, tiles, sweep), t);
            if ended == 0.0 && s.count() > 1 && !s.goes_on() {
                ended = t;
            }
        }
        (s, ended)
    }

    #[test]
    fn pictures_in_one_place_are_kept_in_their_order() {
        // With pauses, twice the same, and without any pause.
        for (shown, n) in [
            (&[(0, 1.0, 1.85), (1, 2.25, 3.1), (0, 3.5, 4.35), (2, 4.75, 5.6)][..], 4),
            (&[(1, 1.0, 1.6), (1, 1.9, 2.5), (0, 2.8, 3.4)], 3),
            (&[(0, 1.0, 1.9), (2, 1.9, 2.8), (1, 2.8, 3.7)], 3),
        ] {
            for sweep in [false, true] {
                let (mut s, ended) = run(shown, &[], sweep);
                assert_eq!(s.count(), n, "{shown:?} {sweep}");
                let last = shown.last().unwrap().2;
                assert!(ended > last && ended < last + 2.5, "{ended} {shown:?}");
                let got = s.take();
                assert!(got.iter().zip(shown).all(|(g, s)| (g.from - s.1).abs() < 0.2 && (g.to - s.2).abs() < 0.2), "{shown:?}");
                assert!(got.iter().all(|g| g.picture.w >= 80 && g.picture.w < 130 && g.picture.data.len() == g.picture.w * g.picture.h * 4));
            }
        }
    }

    #[test]
    fn a_picture_that_showed_just_now_may_be_followed() {
        let at = |end: f64| {
            let mut s = Slides::new(&scene(0.0, &[], &[], false), 1.0);
            (1..).map(|i| i as f64 * 0.07).take_while(|t| *t < end).for_each(|t| s.look(&scene(t, &[(0, 1.0, 1.9)], &[], false), t));
            s
        };
        assert!(!at(0.9).just_now(0.0), "nothing yet");
        assert!(at(1.6).just_now(600.0) && at(3.0).just_now(600.0), "next to a small clock");
        assert!(!at(4.5).just_now(600.0), "long over");
        assert!(!at(3.0).just_now(6400.0), "a place as large lit up itself");
    }

    #[test]
    fn places_that_light_up_are_none() {
        for tiles in [&[(0, 1.0, 1.6), (2, 1.9, 2.5), (1, 2.8, 3.4)][..], &[(0, 1.0, 1.6), (0, 1.9, 2.5), (1, 2.8, 3.4), (3, 3.7, 4.3)], &[]] {
            assert_eq!(run(&[], tiles, false).0.count(), 0, "{tiles:?}");
        }
        assert_eq!(run(&[], &[], true).0.count(), 0);
    }
}
