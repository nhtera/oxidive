//! "Grid as text": short texts laid out on a regular lattice in the front
//! window (game tiles, a small table), read through Accessibility and given
//! to the planner as rows of text. The control list drops repeated names (three
//! "2" tiles become one), so a board never reached the model that way.
//!
//! Empty cells have no element, so the lattice is remembered for the window:
//! the column and row pitch, and the outermost centres seen so far, with the
//! cells in between filled in at the pitch.

use crate::target::Element;

/// One axis of the lattice: first centre, pitch, number of lines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub start: f64,
    pub pitch: f64,
    pub n: usize,
}

impl Axis {
    fn tol(&self) -> f64 {
        (self.pitch * 0.12).min(8.0)
    }
    /// The line a centre falls on, if it falls on one.
    fn index(&self, c: f64) -> Option<usize> {
        let k = ((c - self.start) / self.pitch).round();
        (k >= 0.0 && (k as usize) < self.n && (c - self.start - k * self.pitch).abs() <= self.tol()).then_some(k as usize)
    }
}

#[derive(Default, Debug)]
pub struct Lattice {
    window: String,
    /// Text height of the cells (the lattice's font), to tell them from labels.
    h: f64,
    x: Option<Axis>,
    y: Option<Axis>,
    /// Reads in a row that found the same number of rows and columns.
    same_dims: u32,
    /// Lattice points that held two texts at the last read (a board caught
    /// mid-change: an old and a new tile on one cell).
    pub collisions: usize,
}

const MAX_LINES: usize = 12;
const MIN_PITCH: f64 = 12.0;

/// Centres closer than `tol` are one line.
fn cluster(mut v: Vec<f64>, tol: f64) -> Vec<f64> {
    v.sort_by(f64::total_cmp);
    let mut out: Vec<(f64, usize)> = Vec::new();
    for c in v {
        match out.last_mut() {
            Some((m, n)) if (c - *m / *n as f64).abs() <= tol => {
                *m += c;
                *n += 1;
            }
            _ => out.push((c, 1)),
        }
    }
    out.into_iter().map(|(m, n)| m / n as f64).collect()
}

/// The regular axis that the most centres fall on (at least two), from
/// the centres seen now and the outermost lines known before.
pub fn fit_axis(centres: &[f64], prior: Option<Axis>) -> Option<Axis> {
    let mut v = centres.to_vec();
    if let Some(p) = prior {
        v.push(p.start);
        v.push(p.start + (p.n - 1) as f64 * p.pitch);
    }
    let c = cluster(v, 4.0);
    if c.len() < 2 {
        return None;
    }
    let mut pitches: Vec<f64> = Vec::new();
    if let Some(p) = prior {
        pitches.push(p.pitch);
    }
    for i in 0..c.len() {
        for j in i + 1..c.len() {
            for k in 1..=4 {
                let p = (c[j] - c[i]) / k as f64;
                if p >= MIN_PITCH {
                    pitches.push(p);
                }
            }
        }
    }
    let mut best: Option<(usize, Axis)> = None;
    for &p in &pitches {
        for &a in &c {
            let tol = (p * 0.12).min(8.0);
            let on: Vec<f64> = c.iter().copied().filter(|x| {
                let k = ((x - a) / p).round();
                (x - a - k * p).abs() <= tol
            }).collect();
            let (lo, hi) = (on.iter().copied().fold(f64::MAX, f64::min), on.iter().copied().fold(f64::MIN, f64::max));
            let n = ((hi - lo) / p).round() as usize + 1;
            if on.len() < 2 || n > MAX_LINES {
                continue;
            }
            let axis = Axis { start: lo, pitch: p, n };
            // More centres on it wins; then the pitch known before (tiles in
            // only the first and last row fit a pitch of three rows too); then
            // the coarser pitch (a finer one fits by chance).
            let near_prior = |q: f64| prior.map_or(0.0, |pr| -(q - pr.pitch).abs());
            let better = match &best {
                None => true,
                Some((m, b)) => {
                    on.len() > *m
                        || (on.len() == *m && prior.is_some() && near_prior(p) > near_prior(b.pitch) + 0.5)
                        || (on.len() == *m && prior.is_none() && p > b.pitch + 0.5)
                }
            };
            if better {
                best = Some((on.len(), axis));
            }
        }
    }
    best.map(|(_, a)| a)
}

fn short_texts(els: &[Element]) -> Vec<(String, f64, f64, f64, f64)> {
    els.iter()
        .filter(|e| e.role == "AXStaticText" && e.w >= 4.0 && e.h >= 4.0)
        .filter_map(|e| {
            let t = e.name.trim();
            (!t.is_empty() && t.chars().count() <= 6 && !t.contains(char::is_whitespace)).then(|| {
                let (cx, cy) = e.center();
                (t.to_string(), cx, cy, e.h, e.w)
            })
        })
        .collect()
}

/// Lay texts on the axes: rows top to bottom, cells left to right, '.' empty.
/// Returns the text, the texts placed and the cells that got a second text.
fn render(pts: &[(String, f64, f64, f64, f64)], x: Axis, y: Axis) -> (String, usize, usize) {
    let mut cells = vec![vec![String::from("."); x.n]; y.n];
    let (mut placed, mut collisions) = (0, 0);
    for (t, cx, cy, _, _) in pts {
        if let (Some(i), Some(j)) = (y.index(*cy), x.index(*cx)) {
            if cells[i][j] == "." {
                cells[i][j] = t.clone();
                placed += 1;
            } else {
                collisions += 1;
            }
        }
    }
    let w = cells.iter().flatten().map(|c| c.chars().count()).max().unwrap_or(1);
    let text = cells.iter().map(|r| r.iter().map(|c| format!("{c:>w$}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("\n");
    (text, placed, collisions)
}

impl Lattice {
    /// The grid in this window as text, or None when there is no lattice
    /// of at least 2 by 2 with two texts on it.
    pub fn read(&mut self, els: &[Element], window: &str) -> Option<String> {
        if self.window != window {
            *self = Lattice { window: window.to_string(), ..Default::default() };
        }
        let pts = short_texts(els);
        // Texts of one height (one font) make a lattice; labels around it differ.
        let mut heights = cluster(pts.iter().map(|p| p.3).collect(), 2.0);
        if self.h > 0.0 {
            heights.retain(|h| (h - self.h).abs() <= self.h * 0.1);
            if heights.is_empty() {
                heights.push(self.h);
            }
        }
        let mut best: Option<(usize, String, Axis, Axis, f64)> = None;
        for h in heights {
            let group: Vec<_> = pts.iter().filter(|p| (p.3 - h).abs() <= h.max(10.0) * 0.1).cloned().collect();
            let (px, py) = if self.h > 0.0 { (self.x, self.y) } else { (None, None) };
            let (Some(x), Some(y)) = (fit_axis(&group.iter().map(|p| p.1).collect::<Vec<_>>(), px), fit_axis(&group.iter().map(|p| p.2).collect::<Vec<_>>(), py)) else { continue };
            // Cells hold their texts: a pitch narrower than a text is labels in a line, not a grid.
            let widest = group.iter().map(|p| p.4).fold(0.0, f64::max);
            if x.n < 2 || y.n < 2 || x.pitch < widest * 0.9 || y.pitch < h * 0.9 {
                continue;
            }
            let (text, placed, _) = render(&group, x, y);
            if placed >= 2 && best.as_ref().is_none_or(|b| placed > b.0) {
                best = Some((placed, text, x, y, h));
            }
        }
        let (_, _, x, y, h) = best?;
        // The lattice is found from texts of one font; the cells are read from
        // every short text on its points, whatever its size (a page may set
        // larger numbers in a smaller font: 128 at 44 px against 2 at 52 px).
        let on: Vec<_> = pts.iter().filter(|p| p.3 >= h * 0.5 && p.3 <= h * 1.5 && p.4 <= x.pitch).cloned().collect();
        let (text, _, collisions) = render(&on, x, y);
        let dims = |a: Option<Axis>, b: Option<Axis>| a.zip(b).map(|(a, b)| (a.n, b.n));
        self.same_dims = if dims(self.x, self.y) == dims(Some(x), Some(y)) { self.same_dims + 1 } else { 0 };
        (self.x, self.y, self.h, self.collisions) = (Some(x), Some(y), h, collisions);
        Some(text)
    }

    /// The lattice kept its rows and columns over the last 3 reads: a
    /// board shown now is the whole board.
    pub fn stable(&self) -> bool {
        self.same_dims >= 3
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(name: &str, x: f64, y: f64, w: f64, h: f64) -> Element {
        Element { role: "AXStaticText".into(), name: name.into(), x, y, w, h, ..Default::default() }
    }

    /// The seeded 2048 test page as Chrome's Accessibility tree gave it
    /// (frames measured 2026-12-19), with the labels around the board.
    fn page(tiles: &[(&str, usize, usize)]) -> Vec<Element> {
        let xs = [560.0, 681.0, 802.0, 923.0];
        let ys = [342.0, 463.0, 584.0, 706.0];
        let mut v = vec![
            t("2048", 506.0, 166.0, 161.0, 86.0),
            t("SCORE", 818.0, 186.0, 46.0, 16.0),
            t("0", 834.0, 202.0, 14.0, 29.0),
            t("MOVES", 930.0, 186.0, 47.0, 16.0),
            t("0", 946.0, 202.0, 14.0, 29.0),
            t("Use your ", 506.0, 267.0, 73.0, 20.0),
            t("256", 954.0, 267.0, 29.0, 20.0),
            t("!", 982.0, 267.0, 5.0, 20.0),
        ];
        for &(n, r, c) in tiles {
            // Text frames are as wide as the digits, centred in the tile.
            let w = 15.0 * n.len() as f64;
            v.push(t(n, xs[c] + 15.0 - w / 2.0, ys[r], w, 62.0));
        }
        v
    }

    #[test]
    fn the_first_board_of_the_test_page_reads_as_rows() {
        let mut l = Lattice::default();
        let g = l.read(&page(&[("2", 0, 2), ("4", 1, 1), ("2", 2, 3), ("2", 3, 0)]), "2048").unwrap();
        assert_eq!(g, ". . 2 .\n. 4 . .\n. . . 2\n2 . . .");
    }

    #[test]
    fn the_lattice_is_remembered_when_columns_and_rows_are_empty() {
        let mut l = Lattice::default();
        l.read(&page(&[("2", 0, 2), ("4", 1, 1), ("2", 2, 3), ("2", 3, 0)]), "2048").unwrap();
        // Only the two left columns and two bottom rows hold tiles now.
        let g = l.read(&page(&[("128", 3, 0), ("16", 3, 1), ("4", 2, 0)]), "2048").unwrap();
        assert_eq!(g, "  .   .   .   .\n  .   .   .   .\n  4   .   .   .\n128  16   .   .");
        // Another window starts over.
        assert!(l.read(&page(&[("2", 3, 0)]), "Other").is_none());
    }

    #[test]
    fn numbers_in_a_smaller_font_still_read_and_a_double_text_is_a_collision() {
        let mut l = Lattice::default();
        let mut els = page(&[("2", 0, 2), ("4", 1, 1), ("2", 2, 3), ("2", 3, 0)]);
        l.read(&els, "2048").unwrap();
        // 128 at 44 px: its text is 53 high, not 62.
        els.push(t("128", 560.0 + 15.0 - 22.5, 342.0 + 4.5, 45.0, 53.0));
        assert_eq!(l.read(&els, "2048").unwrap(), "128   .   2   .\n  .   4   .   .\n  .   .   .   2\n  2   .   .   .");
        assert_eq!(l.collisions, 0);
        els.push(t("4", 560.0, 342.0, 15.0, 62.0));
        l.read(&els, "2048").unwrap();
        assert_eq!(l.collisions, 1);
        // Same rows and columns over 3 reads after the first.
        assert!(!l.stable());
        l.read(&els, "2048").unwrap();
        assert!(l.stable());
    }

    #[test]
    fn tiles_in_the_first_and_last_row_only_keep_the_known_rows() {
        let mut l = Lattice::default();
        l.read(&page(&[("2", 0, 2), ("4", 1, 1), ("2", 2, 3), ("2", 3, 0)]), "2048").unwrap();
        let g = l.read(&page(&[("2", 0, 2), ("16", 3, 0), ("8", 3, 1)]), "2048").unwrap();
        assert_eq!(g.lines().count(), 4, "{g}");
    }

    #[test]
    fn labels_alone_make_no_grid() {
        let mut l = Lattice::default();
        assert!(l.read(&page(&[]), "2048").is_none());
        // A single tile cannot show a lattice yet.
        assert!(l.read(&page(&[("2", 1, 1)]), "2048").is_none());
    }

    #[test]
    fn an_axis_fills_in_lines_with_no_text() {
        let a = fit_axis(&[574.5, 938.0, 817.0], None).unwrap();
        assert!(a.n == 4 && (a.pitch - 121.2).abs() < 0.5, "{a:?}");
        assert_eq!(a.index(695.5), Some(1));
        assert_eq!(a.index(640.0), None);
    }
}
