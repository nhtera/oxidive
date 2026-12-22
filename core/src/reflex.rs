//! A fast local loop for real-time games. The planner is far too slow to
//! react frame by frame (a look takes 0.6 to 2.5 s; Gemini Live takes about
//! one video frame a second), so it sets a rule instead: "watch this box;
//! when something enters it, press this key". This loop applies the rule on
//! the Mac at screen-capture speed, then hands back to the planner.
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::desktop::Desktop;
use crate::vision::Frame;

#[derive(Clone, Debug)]
pub struct Rule {
    /// The box to watch, in screen points: x, y, w, h.
    pub area: (f64, f64, f64, f64),
    /// What to press when something is in the box.
    pub key: String,
    /// Hold the key this long (0 = a tap).
    pub hold_ms: u64,
    /// Share of the box (0 to 1) that must differ from its background.
    pub fill: f64,
    /// After a press, ignore the box this long.
    pub cooldown: Duration,
    /// Run this long at most.
    pub run_for: Duration,
    /// An area (points) that keeps moving while the game runs, such as the
    /// player and the ground; when it freezes, the game is over.
    pub alive: Option<(f64, f64, f64, f64)>,
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub presses: usize,
    pub ticks: usize,
    /// Mean time between two looks at the box.
    pub tick_ms: f64,
    /// The box's fullest moment (0 to 1), to tell the planner whether the
    /// box ever saw anything.
    pub max_fill: f64,
    /// Seconds after the start of each press.
    pub press_at: Vec<f64>,
    pub ended: &'static str,
}

/// Share of pixels in `f` that are far from its dominant colour. The
/// dominant colour is taken from the frame itself, so a game that turns
/// from day to night does not look full.
pub fn fill(f: &Frame) -> f64 {
    let px = f.w * f.h;
    if px == 0 {
        return 0.0;
    }
    // Most common colour, quantised to 4 bits per channel, from a sample.
    let mut counts = vec![0u32; 4096];
    let step = (px / 4000).max(1);
    let q = |p: &[u8]| ((p[0] as usize >> 4) << 8) | ((p[1] as usize >> 4) << 4) | (p[2] as usize >> 4);
    for i in (0..px).step_by(step) {
        counts[q(&f.data[i * 4..])] += 1;
    }
    let top = counts.iter().enumerate().max_by_key(|c| c.1).map(|c| c.0).unwrap_or(0);
    let bg = [((top >> 8) << 4) as i32 + 8, (((top >> 4) & 15) << 4) as i32 + 8, ((top & 15) << 4) as i32 + 8];
    let (mut n, mut far) = (0usize, 0usize);
    for i in (0..px).step_by(step) {
        let p = &f.data[i * 4..];
        let d = (p[0] as i32 - bg[0]).abs() + (p[1] as i32 - bg[1]).abs() + (p[2] as i32 - bg[2]).abs();
        n += 1;
        if d > 90 {
            far += 1;
        }
    }
    far as f64 / n.max(1) as f64
}

/// A colour by name or as #rrggbb.
pub fn parse_color(c: &str) -> Option<[u8; 3]> {
    let c = c.trim().to_lowercase();
    if let Some(h) = c.strip_prefix('#').filter(|h| h.len() == 6) {
        let v = u32::from_str_radix(h, 16).ok()?;
        return Some([(v >> 16) as u8, (v >> 8) as u8, v as u8]);
    }
    Some(match c.as_str() {
        "red" => [210, 40, 40],
        "green" => [40, 170, 60],
        "blue" => [40, 90, 220],
        "yellow" => [240, 210, 40],
        "orange" => [240, 140, 30],
        "purple" => [140, 60, 180],
        "pink" => [240, 110, 170],
        "white" => [250, 250, 250],
        "black" => [20, 20, 20],
        _ => return None,
    })
}

/// Bounding box (pixels) of the largest blob of pixels close to `rgb`,
/// looking only inside `within` (pixel rects; empty = whole frame). Pixels
/// are judged on a 4-pixel grid, blobs joined on that grid.
pub fn find_color(f: &Frame, rgb: [u8; 3], within: &[(usize, usize, usize, usize)]) -> Option<(usize, usize, usize, usize)> {
    const G: usize = 4;
    let (r, b) = if f.bgra { (2, 0) } else { (0, 2) };
    let (gw, gh) = (f.w / G, f.h / G);
    let inside = |x: usize, y: usize| within.is_empty() || within.iter().any(|w| x >= w.0 && x < w.0 + w.2 && y >= w.1 && y < w.1 + w.3);
    let mut hit = vec![false; gw * gh];
    for gy in 0..gh {
        for gx in 0..gw {
            let (x, y) = (gx * G, gy * G);
            if !inside(x, y) {
                continue;
            }
            let p = &f.data[(y * f.w + x) * 4..];
            let d = (p[r] as i32 - rgb[0] as i32).abs() + (p[1] as i32 - rgb[1] as i32).abs() + (p[b] as i32 - rgb[2] as i32).abs();
            hit[gy * gw + gx] = d < 80;
        }
    }
    let mut seen = vec![false; gw * gh];
    let mut best: Option<(usize, (usize, usize, usize, usize))> = None;
    for start in 0..gw * gh {
        if !hit[start] || seen[start] {
            continue;
        }
        let (mut n, mut x0, mut y0, mut x1, mut y1) = (0, usize::MAX, usize::MAX, 0, 0);
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            let (x, y) = (i % gw, i / gw);
            n += 1;
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            let mut push = |j: usize| {
                if hit[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 { push(i - 1); }
            if x + 1 < gw { push(i + 1); }
            if y > 0 { push(i - gw); }
            if y + 1 < gh { push(i + gw); }
        }
        if best.is_none_or(|b| n > b.0) {
            best = Some((n, (x0 * G, y0 * G, (x1 - x0 + 1) * G, (y1 - y0 + 1) * G)));
        }
    }
    best.filter(|b| b.0 >= 4).map(|b| b.1)
}

/// The box just ahead of a player found at `p` (points): `ahead` points past
/// its front edge, `reach` points wide, over the lower part of its height
/// where ground obstacles pass (the ground line itself left out).
pub fn box_ahead(p: (f64, f64, f64, f64), dir: &str, ahead: f64, reach: f64) -> (f64, f64, f64, f64) {
    let (x, y, w, h) = p;
    let (top, tall) = (y + h * 0.3, h * 0.6);
    match dir {
        "left" => (x - ahead - reach, top, reach, tall),
        "up" => (x, y - ahead - reach, w, reach),
        "down" => (x, y + h + ahead, w, reach),
        _ => (x + w + ahead, top, reach, tall),
    }
}

/// Cut `r` (pixels) out of `f`.
pub fn crop(f: &Frame, r: (usize, usize, usize, usize)) -> Frame {
    let (x0, y0) = (r.0.min(f.w), r.1.min(f.h));
    let (x1, y1) = ((r.0 + r.2).min(f.w), (r.1 + r.3).min(f.h));
    let mut data = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        data.extend_from_slice(&f.data[(y * f.w + x0) * 4..(y * f.w + x1) * 4]);
    }
    Frame { w: x1 - x0, h: y1 - y0, data, bgra: f.bgra }
}

/// Apply `rule` until its time is up, `cancel` says stop, or (with
/// `rule.alive`) the game stops moving: a game over freezes the picture.
/// `cancel` is asked at every look (false) and told of every press (true).
pub fn run(d: &mut dyn Desktop, rule: &Rule, cancel: &mut dyn FnMut(&mut dyn Desktop, bool) -> bool) -> Result<Stats> {
    let start = Instant::now();
    let mut s = Stats { ended: "time up", ..Default::default() };
    let mut quiet_until = start;
    // One grab covers the box and, if given, the area that shows the game is
    // alive; the box is cut out of it.
    let b = rule.area;
    let (x, y, w, h) = match rule.alive {
        Some(a) => {
            let (x0, y0) = (a.0.min(b.0), a.1.min(b.1));
            (x0, y0, (a.0 + a.2).max(b.0 + b.2) - x0, (a.1 + a.3).max(b.1 + b.3) - y0)
        }
        None => b,
    };
    let mut prev: Option<Frame> = None;
    let mut still_since = Instant::now();
    while start.elapsed() < rule.run_for {
        if cancel(d, false) {
            s.ended = "stopped";
            break;
        }
        let f = d.grab_region(x, y, w, h)?;
        s.ticks += 1;
        let k = f.w as f64 / w.max(1.0);
        let boxf = crop(&f, (((b.0 - x) * k) as usize, ((b.1 - y) * k) as usize, (b.2 * k) as usize, (b.3 * k) as usize));
        let v = fill(&boxf);
        s.max_fill = s.max_fill.max(v);
        let now = Instant::now();
        if v >= rule.fill && now >= quiet_until {
            if rule.hold_ms > 0 {
                d.key_hold(&rule.key, rule.hold_ms)?;
            } else {
                d.key(&rule.key)?;
            }
            cancel(d, true);
            s.presses += 1;
            s.press_at.push((now - start).as_secs_f64());
            quiet_until = Instant::now() + rule.cooldown;
        }
        if rule.alive.is_some() {
            if prev.as_ref().is_some_and(|p| p.w == f.w && p.h == f.h && p.data == f.data) {
                if still_since.elapsed() >= Duration::from_millis(700) {
                    s.ended = "the game stopped moving (game over or paused)";
                    break;
                }
            } else {
                still_since = Instant::now();
            }
            prev = Some(f);
        }
    }
    s.tick_ms = start.elapsed().as_secs_f64() * 1e3 / s.ticks.max(1) as f64;
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: usize, h: usize, dark_cols: usize) -> Frame {
        let mut data = vec![240u8; w * h * 4];
        for y in 0..h {
            for x in 0..dark_cols {
                let i = (y * w + x) * 4;
                data[i..i + 3].copy_from_slice(&[40, 40, 40]);
            }
        }
        Frame { w, h, data, bgra: false }
    }

    #[test]
    fn an_empty_box_is_empty_and_an_obstacle_fills_it() {
        assert!(fill(&frame(100, 40, 0)) < 0.01);
        let f = fill(&frame(100, 40, 20));
        assert!((0.15..0.25).contains(&f), "{f}");
    }

    #[test]
    fn a_dark_background_is_still_empty() {
        // Night: everything dark, nothing in the box.
        assert!(fill(&frame(100, 40, 100)) < 0.01);
    }
}

#[cfg(test)]
mod find_tests {
    use super::*;

    #[test]
    fn finds_the_red_player_and_watches_ahead_of_it() {
        let (w, h) = (200, 100);
        let mut data = vec![244u8; w * h * 4];
        for y in 60..80 {
            for x in 20..40 {
                let i = (y * w + x) * 4;
                data[i..i + 3].copy_from_slice(&[192, 57, 43]);
            }
        }
        let f = Frame { w, h, data, bgra: false };
        let p = find_color(&f, parse_color("red").unwrap(), &[]).unwrap();
        assert!(p.0 == 20 && p.1 == 60 && (19..=22).contains(&p.2), "{p:?}");
        assert!(find_color(&f, parse_color("blue").unwrap(), &[]).is_none());
        assert!(find_color(&f, parse_color("red").unwrap(), &[(100, 0, 100, 100)]).is_none());
        let b = box_ahead((20.0, 60.0, 20.0, 20.0), "right", 20.0, 100.0);
        assert_eq!(b, (60.0, 66.0, 100.0, 12.0));
    }
}
