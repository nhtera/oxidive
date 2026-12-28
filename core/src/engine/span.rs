//! How long a thing is after it was pulled along marks: a meeting in a day
//! plan, a clip on a timeline. Its end was read off the picture by eye and
//! told as right when it was half an hour late. The marks give the scale, the
//! control its size, so the length and the way it went are worked out here.
use super::*;

/// A mark's value, and whether it is written with a colon (parts of sixty).
fn mark(t: &str) -> Option<(f64, bool)> {
    let t = t.trim().to_lowercase();
    let (t, half) = ["am", "pm"].iter().find_map(|h| t.strip_suffix(h).map(|r| (r.trim().to_string(), Some(*h)))).unwrap_or((t, None));
    let hours = half.is_some() || t.ends_with('h');
    let t = t.trim_end_matches(['s', 'h']).trim();
    let parts: Vec<f64> = t.split(':').map(|p| if !p.is_empty() && p.len() <= 4 && p.chars().all(|c| c.is_ascii_digit()) { p.parse().ok() } else { None }).collect::<Option<_>>()?;
    let first = match half {
        Some(h) if (1.0..=12.0).contains(&parts[0]) => parts[0] % 12.0 + if h == "pm" { 12.0 } else { 0.0 },
        Some(_) => return None,
        None => parts[0],
    };
    match parts.len() {
        1 if hours => Some((first * 60.0, true)),
        1 => Some((first, false)),
        2 | 3 if parts[1..].iter().all(|p| *p < 60.0) => Some((parts[1..].iter().fold(first, |a, p| a * 60.0 + p), true)),
        _ => None,
    }
}

/// The values a mark may stand for: as read, and without a first "1" or "|",
/// for the little line drawn before a mark is often read as one.
fn marks_of(t: &str) -> Vec<(f64, bool)> {
    let t = t.trim().trim_start_matches(['|', 'I', 'l']);
    let mut all: Vec<_> = mark(t).into_iter().collect();
    if let Some(rest) = t.strip_prefix('1')
        && rest.starts_with(|c: char| c.is_ascii_digit())
    {
        all.extend(mark(rest));
    }
    all
}

/// How much one point is worth along the axis, by marks that stand in one line
/// at even steps: three of them, or four where one was read with its line, and
/// more than half of those in the line. Nothing when they do not agree.
fn scale(lines: &[([f64; 4], String)], down: bool) -> Option<(f64, bool)> {
    let i = usize::from(down);
    let marks: Vec<(f64, f64, Vec<(f64, bool)>)> = lines.iter().map(|(r, t)| (r[i], r[1 - i], marks_of(t))).filter(|m| !m.2.is_empty()).collect();
    let mut best: Option<(usize, f64, bool)> = None;
    for a in &marks {
        let row: Vec<_> = marks.iter().filter(|o| (o.1 - a.1).abs() <= 6.0).collect();
        for b in row.iter().filter(|b| b.0 - a.0 >= 60.0) {
            for (va, vb) in a.2.iter().flat_map(|x| b.2.iter().map(move |y| (x, y))) {
                if va.1 != vb.1 || vb.0 <= va.0 {
                    continue;
                }
                let per = (vb.0 - va.0) / (b.0 - a.0);
                let mut fits: Vec<(f64, bool, f64)> = row
                    .iter()
                    .filter_map(|o| {
                        let k = o.2.iter().position(|v| v.1 == va.1 && (a.0 + (v.0 - va.0) / per - o.0).abs() <= 8.0)?;
                        Some((o.0, k > 0, o.2[k].0))
                    })
                    .collect();
                fits.sort_by(|x, y| x.0.total_cmp(&y.0));
                let n = fits.len();
                if n < 3 || n < 4 && fits.iter().any(|f| f.1) || n * 2 <= row.len() {
                    continue;
                }
                // Text starts a little unevenly, but the steps are even: no
                // step between two marks is far from a whole number of the least.
                let steps: Vec<f64> = fits.windows(2).map(|w| w[1].0 - w[0].0).collect();
                let least = steps.iter().copied().fold(f64::MAX, f64::min);
                if least < 16.0 || steps.iter().any(|s| ((s / least) - (s / least).round()).abs() > 0.25) {
                    continue;
                }
                if best.is_none_or(|(m, ..)| n > m) {
                    // The line that lies closest to all of them.
                    let (mx, mv) = (fits.iter().map(|f| f.0).sum::<f64>() / n as f64, fits.iter().map(|f| f.2).sum::<f64>() / n as f64);
                    let (over, under) = fits.iter().fold((0.0, 0.0), |s, f| (s.0 + (f.0 - mx) * (f.2 - mv), s.1 + (f.0 - mx).powi(2)));
                    best = Some((n, over / under, va.1));
                }
            }
        }
    }
    best.map(|(_, per, colon)| (per, colon))
}

/// As fine as a few points can show, not finer: "1:29" for a meeting of an
/// hour and a half only led to more pulling.
fn told(v: f64, per: f64, colon: bool) -> String {
    let step = [0.1, 0.5, 1.0, 5.0, 15.0, 30.0].into_iter().find(|s| *s >= per * 4.0 && (!colon || *s >= 1.0)).unwrap_or(60.0);
    let v = (v.abs() / step).round() * step;
    if colon {
        let v = v.round() as i64;
        format!("{}:{:02}", v / 60, v % 60)
    } else {
        format!("{}", (v * 10.0).round() / 10.0)
    }
}

impl Run<'_> {
    /// After a pull of `was` from one point to another: its length and way in
    /// the unit of the marks beside it.
    pub(super) fn span_after(&mut self, was: &Element, from: (f64, f64), to: (f64, f64)) -> Option<String> {
        let plain = matches!(was.role.as_str(), "AXStaticText" | "AXGroup" | "AXImage" | "AXLayoutItem" | "AXCell" | "AXUnknown" | "");
        if !plain || was.name.trim().is_empty() || was.w < 4.0 || was.h < 4.0 {
            return None;
        }
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let down = dy.abs() > dx.abs();
        let side = |e: &Element| if down { (e.y, e.h) } else { (e.x, e.w) };
        let (cx, cy) = was.center();
        let same = |e: &Element| e.name == was.name && e.role == was.role;
        let mut now = None;
        for p in [(cx + dx, cy + dy), (cx, cy), to] {
            now = now.or_else(|| self.d.element_at(p.0, p.1).filter(same));
        }
        let now = match now {
            Some(e) => e,
            None => {
                let all: Vec<Element> = self.d.elements_near(to.0, to.1).into_iter().filter(same).collect();
                let [one] = all.as_slice() else { return None };
                one.clone()
            }
        };
        let ((a, l), (a2, l2)) = (side(was), side(&now));
        let lines = {
            let whole = [0.0, 0.0, self.points.0, self.points.1];
            let w = self.d.front_window().unwrap_or(whole);
            let picture = self.last_after.clone()?;
            self.d.picture_lines(&picture, w)
        };
        let (per, colon) = scale(&lines, down)?;
        let name = safety::short(&was.name);
        let long = told(l2 * per, per, colon);
        let kept = (l2 - l).abs() <= 2.0;
        let length = if kept { format!("“{name}” is about {long} long, as before") } else { format!("“{name}” is about {long} long now; before this drag it was {} long", told(l * per, per, colon)) };
        // Pulled by its middle, a thing only moves. Longer or shorter after
        // that is the page's doing, and was passed over when only told.
        let hold = if down { from.1 } else { from.0 };
        let near = (l / 4.0).min(12.0);
        let by_edge = hold <= a + near || hold >= a + l - near;
        let first = self.resized.take().filter(|r| r.0 == was.name).map(|r| r.1);
        let meant = first.unwrap_or(l);
        if !by_edge && (l2 - meant).abs() > 2.0 {
            self.resized = Some((was.name.clone(), meant, format!("“{name}” was about {} long before you moved it and is about {long} long now", told(meant * per, per, colon))));
        }
        let way = |d: f64, what: &str| if d.abs() <= 2.0 { format!("{what} where it did") } else { format!("{what} {} {}", told(d * per, per, colon), if d > 0.0 { "later" } else { "earlier" }) };
        Some(format!("{length}. It {} and {}. Worked out from the marks, more exact than the eye, rounded. Keep the length it had when the task began unless the request asks for another.", way(a2 - a, "starts"), way(a2 + l2 - a - l, "ends")))
    }
}

impl Run<'_> {
    /// A thing that was only to move has another length since, and nobody has
    /// put it right. Said once, before the next press or the end.
    pub(super) fn other_length(&mut self, pressed: &str) -> Option<String> {
        if self.resized.as_ref().is_some_and(|r| !pressed.is_empty() && (r.0.contains(pressed) || pressed.contains(&r.0))) {
            return None;
        }
        let (_, _, said) = self.resized.take()?;
        Some(format!("{said}, worked out from the marks. If the request did not ask for another length, first pull its end back to the length it had, then go on. If the request asked for it, do the same step again; if you cannot put it right, say so plainly in your answer."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(texts: &[&str], from: f64, step: f64, down: bool) -> Vec<([f64; 4], String)> {
        texts.iter().enumerate().map(|(i, t)| { let p = from + step * i as f64; (if down { [40.0, p, 30.0, 10.0] } else { [p, 312.0, 30.0, 10.0] }, t.to_string()) }).collect()
    }

    #[test]
    fn marks_give_the_scale() {
        assert_eq!(scale(&row(&["8:00", "9:00", "10:00", "11:00"], 123.0, 80.0, false), false), Some((0.75, true)));
        assert_eq!(scale(&row(&["8 AM", "9 AM", "10 AM", "11 AM", "12 PM", "1 PM"], 100.0, 60.0, true), true), Some((1.0, true)));
        assert_eq!(scale(&row(&["8h", "10h", "12h"], 100.0, 60.0, true), true), Some((2.0, true)));
        assert_eq!(scale(&row(&["0", "5", "10", "15"], 123.0, 105.0, false), false), Some((5.0 / 105.0, false)));
        assert_eq!(scale(&row(&["00:00:00", "00:00:05", "00:00:10"], 123.0, 100.0, false), false), Some((0.05, true)));
        // As really read: the line before a mark taken for a "1" or a "|".
        let (per, colon) = scale(&row(&["18:00", "19:00", "110:00", "111:00", "|12:00", "113:00", "114:00", "15:00", "116:00", "117:00", "118:00"], 114.0, 80.0, false), false).unwrap();
        assert!((per - 0.75).abs() < 0.02 && colon, "{per}");
        // Uneven, too few, in the other direction, or no marks.
        assert_eq!(scale(&row(&["1", "2", "7", "9"], 100.0, 80.0, false), false), None);
        assert_eq!(scale(&row(&["8:00", "9:00"], 100.0, 80.0, false), false), None);
        assert_eq!(scale(&row(&["8:00", "9:00", "10:00"], 100.0, 80.0, false), true), None);
        assert_eq!(scale(&row(&["Mon", "Tue 9", "3 items"], 100.0, 80.0, false), false), None);
        assert_eq!((told(90.4, 0.75, true), told(5.98, 0.0476, false), told(23.4, 0.0476, false)), ("1:30".into(), "6".into(), "23.5".into()));
    }
}
