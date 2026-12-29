//! Whether a thing laid over a film shows whole, by numbers: the preview shows
//! only what lies inside the film, so a thing cut at its edge looks whole and
//! only has another shape than its own.
use super::*;
use crate::vision::Frame;

/// How far a reading off the picture may be off its true shape.
const SHAPE: f64 = 0.12;
/// The same for a thing that lies on the film's edge, where a cut is likely.
const SHAPE_AT_EDGE: f64 = 0.05;
/// How near the film's edge counts as on it.
const ON_EDGE: f64 = 0.012;
/// How near may be on it all the same, when the shape is off as by a cut there:
/// an edge read off the picture is no surer than this.
const NEAR_EDGE: f64 = 0.031;
/// How far off the shape is then.
const SHAPE_NEAR: f64 = 0.03;
/// How far past an edge still counts as on it, as a part of the film's side.
const EDGE: f64 = 0.03;

/// Left, top, right, bottom.
fn sides(v: &Value) -> Option<[f64; 4]> {
    let n = |k: &str| v[k].as_f64().or_else(|| v[k].as_str().and_then(|s| s.trim().parse().ok())).filter(|n: &f64| n.is_finite());
    let s = [n("left")?, n("top")?, n("right")?, n("bottom")?];
    (s[2] - s[0] > 2.0 && s[3] - s[1] > 2.0).then_some(s)
}

/// What of the things over the film is cut at its edge, and how far to move
/// it. `unit`: how large one step of the planner's grid is, across and down.
pub(super) fn cut_off(film: &Value, over: &Value, unit: (f64, f64)) -> Vec<String> {
    let Some(f) = sides(film) else { return Vec::new() };
    let one = |v: &Value| -> Option<String> {
        let (s, name) = (sides(v)?, v["name"].as_str().unwrap_or("the thing").chars().take(60).collect::<String>());
        let own = v["own_width"].as_f64()? / v["own_height"].as_f64()?;
        if !own.is_finite() || !(0.02..=50.0).contains(&own) {
            return None;
        }
        // The side that shows whole gives the length of the other.
        let (w, h) = ((s[2] - s[0]) * unit.0, (s[3] - s[1]) * unit.1);
        let shown = w / h / own;
        // On one edge, and not from edge to edge like a band.
        let gaps = [(s[0] - f[0]) / (f[2] - f[0]), (f[2] - s[2]) / (f[2] - f[0]), (s[1] - f[1]) / (f[3] - f[1]), (f[3] - s[3]) / (f[3] - f[1])];
        let mut near = gaps.map(|g| g <= ON_EDGE);
        if near == [false; 4] {
            // A cut above or below leaves it too wide, one at a side too narrow.
            let cut = [shown < 1.0 - SHAPE_NEAR, shown < 1.0 - SHAPE_NEAR, shown > 1.0 + SHAPE_NEAR, shown > 1.0 + SHAPE_NEAR];
            near = std::array::from_fn(|i| cut[i] && gaps[i] <= NEAR_EDGE);
        }
        let on = if near[0] && near[1] || near[2] && near[3] { None } else { ["left", "right", "top", "bottom"].into_iter().zip(near).find(|n| n.1).map(|n| n.0) };
        // Its shape as given may have been taken from the part that shows.
        let taken = (own - 1.0).abs() > 0.1 && (shown - 1.0).abs() <= SHAPE_AT_EDGE;
        let touches = || on.map(|e| format!("“{name}” lies on the {e} edge of the film, where nothing tells whether a part of it is cut off{}", if taken {
            ". The shape you gave as its own is just that of the part that shows. Move it in by a quarter of the film's side and look at it again: if more of it shows than before, it was cut, and its own shape is the one it has then. Then place it near the edge again with a small gap and all of it showing"
        } else {
            ": move it in until a small gap shows between it and the edge"
        }));
        let off = if on.is_some() { SHAPE_AT_EDGE } else { SHAPE };
        let (down, whole, seen) = if shown > 1.0 + off { (true, w / own / unit.1, s[3] - s[1]) } else if shown < 1.0 - off { (false, h * own / unit.0, s[2] - s[0]) } else { return touches() };
        let (lo, hi, from, to) = if down { (f[1], f[3], s[1], s[3]) } else { (f[0], f[2], s[0], s[2]) };
        let (mid, side) = ((lo + hi) / 2.0, hi - lo);
        // Cut at the edge it lies closer to: its other end shows.
        let first = (from + to) / 2.0 < mid;
        let past = if first { lo - (to - whole) } else { from + whole - hi };
        if past <= EDGE * side {
            return touches();
        }
        let edge = match (down, first) {
            (true, true) => "top",
            (true, false) => "bottom",
            (false, true) => "left",
            (false, false) => "right",
        };
        let back = match edge {
            "top" => "down",
            "bottom" => "up",
            "left" => "to the right",
            _ => "to the left",
        };
        let long = if down { "high" } else { "wide" };
        let fits = if whole > side { ", which is more than the film has: make it smaller".to_string() } else { format!(": move it {back} by {:.0}% of the film's {}, so that a small gap stays, or make it smaller", (past / side * 100.0 + 3.0).ceil(), if down { "height" } else { "width" }) };
        Some(format!("“{name}” is cut at the {edge} edge of the film. By its own shape it would be {whole:.0} {long}, and only {seen:.0} show{fits}"))
    };
    over.as_array().into_iter().flatten().filter_map(one).collect()
}

/// How far apart two colours may be and still be one: pictures come as JPEG.
const SAME: i32 = 10;

/// The colour most of a line of the picture has, by the middle value of each
/// channel, if at least `share` of the line has it.
fn colour(f: &Frame, at: impl Iterator<Item = (f64, f64)>, share: f64) -> Option<[i32; 3]> {
    let mut p: Vec<[i32; 3]> = Vec::new();
    for (x, y) in at {
        if x < 0.0 || y < 0.0 || x as usize >= f.w || y as usize >= f.h {
            return None;
        }
        let i = (y as usize * f.w + x as usize) * 4;
        p.push([f.data[i] as i32, f.data[i + 1] as i32, f.data[i + 2] as i32]);
    }
    let mid: [i32; 3] = std::array::from_fn(|c| {
        let mut v: Vec<i32> = p.iter().map(|q| q[c]).collect();
        v.sort_unstable();
        v.get(v.len() / 2).copied().unwrap_or(0)
    });
    (!p.is_empty() && p.iter().filter(|q| like(**q, mid)).count() as f64 >= share * p.len() as f64).then_some(mid)
}

fn like(a: [i32; 3], b: [i32; 3]) -> bool {
    (0..3).all(|c| (a[c] - b[c]).abs() <= SAME)
}

/// Bands between the film and the frame it is shown in.
#[derive(Debug, PartialEq)]
pub(super) struct Bands {
    /// Above and below the film, or else at its left and right.
    pub upright: bool,
    /// The frame's width against its height, and the film's.
    pub frame: f64,
    pub film: f64,
}

/// Whether the film (left, top, right, bottom in pixels, as read off the
/// picture by eye) lies in a frame of another shape: bands of one colour on
/// two opposite sides of it, as deep as each other and just as long as the
/// film's side, on a ground of another colour. A tool bar is longer than the
/// film's side, and an empty page has the colour of the ground.
pub(super) fn bands(f: &Frame, film: [f64; 4]) -> Option<Bands> {
    // How far outside each edge as read a band is looked for. Read well off,
    // or around the bands, only black ones count, for the film itself may be
    // of one colour at both ends.
    const NEAR: [f64; 8] = [0.05, 0.02, 0.09, -0.04, 0.18, 0.28, 0.4, 0.55];
    [true, false].into_iter().find_map(|upright| {
        // Turned so that the bands lie above and below.
        let [l, t, r, b] = if upright { film } else { [film[1], film[0], film[3], film[2]] };
        let (w, h) = (r - l, b - t);
        if w < 40.0 || h < 40.0 {
            return None;
        }
        let line = |y: f64, x0: f64, x1: f64, share: f64| {
            colour(f, (0..=60).map(|i| x0 + (x1 - x0) * i as f64 / 60.0).map(|x| if upright { (x, y) } else { (y, x) }), share)
        };
        let (x0, x1) = (l + w * 0.1, r - w * 0.1);
        // From inside the film's edge as read outwards, so that an edge read
        // around the bands is seen through: how deep the band is, and where
        // the film ends.
        let band = |edge: f64, out: f64, d: f64| -> Option<([i32; 3], f64, f64)> {
            let start = edge + out * h * d;
            let c = line(start, x0, x1, 0.6).filter(|c| (0.0..0.1).contains(&d) || c.iter().all(|v| *v <= 16))?;
            // Words in the band do not end it; a dark part of the film is
            // not taken for it.
            let run = |dir: f64, most: f64, share: f64| {
                let same = |y: f64| {
                    let on = (0..=60).map(|i| x0 + (x1 - x0) * i as f64 / 60.0).map(|x| if upright { (x, y) } else { (y, x) });
                    let on: Vec<_> = on.filter(|p| p.0 >= 0.0 && p.1 >= 0.0 && (p.0 as usize) < f.w && (p.1 as usize) < f.h).collect();
                    on.iter().filter(|p| colour(f, std::iter::once(**p), 1.0).is_some_and(|o| like(o, c))).count() as f64 >= share * 61.0
                };
                let (mut last, mut y) = (start, start);
                while (y - start).abs() < most && (y - last).abs() < 4.0 {
                    if same(y) {
                        last = y;
                    }
                    y += dir;
                }
                last
            };
            Some((c, run(out, h * 6.0, 0.4), run(-out, h * 0.45, if d > 0.0 { 0.95 } else { 0.4 })))
        };
        let of = |edge: f64, out: f64| NEAR.iter().filter_map(|d| band(edge, out, *d)).collect::<Vec<_>>();
        let (ups, downs) = (of(t, -1.0), of(b, 1.0));
        ups.iter().flat_map(|u| downs.iter().map(move |d| (*u, *d))).find_map(|((up, top, a), (down, bottom, z))| {
            let (above, below, high) = (a - top, bottom - z, z - a);
            if !like(up, down) || above.min(below) < high * 0.03 || above.min(below) < above.max(below) * 0.8 || high < h * 0.3 {
                return None;
            }
            // They end with the film, where the ground begins: as long as its side
            // was read, a little off at most.
            let long = |y: f64| -> Option<(f64, f64)> {
                let run = |dir: f64| {
                    let (mid, step) = ((l + r) / 2.0, dir * 2.0);
                    let (mut last, mut x) = (mid, mid);
                    while (x - last).abs() < w * 0.08 {
                        let c = colour(f, std::iter::once(if upright { (x, y) } else { (y, x) }), 1.0)?;
                        if like(c, up) {
                            last = x;
                        }
                        x += step;
                    }
                    Some(last)
                };
                Some((run(-1.0)?, run(1.0)?))
            };
            let mut sides = Vec::new();
            for (from, to) in [(top, a), (z, bottom)] {
                sides.push(long(from + (to - from) * 0.15)?);
                sides.push(long(from + (to - from) * 0.85)?);
            }
            let (bl, br) = sides[0];
            if sides.iter().any(|s| (s.0 - bl).abs() > w * 0.02 || (s.1 - br).abs() > w * 0.02) || (bl - l).abs() > w * 0.08 || (br - r).abs() > w * 0.08 {
                return None;
            }
            // The film reaches as far as they do. Where a strip of their colour is
            // left beside it, they are the panel it is shown on.
            for x in [bl + w * 0.008 + 1.0, br - w * 0.008 - 1.0] {
                let beside = (0..=40).map(|i| a + (z - a) * i as f64 / 40.0).filter(|y| colour(f, std::iter::once(if upright { (x, *y) } else { (*y, x) }), 1.0).is_some_and(|c| like(c, up))).count();
                if beside > 36 {
                    return None;
                }
            }
            let w = br - bl;
            let (frame, film) = (w / (bottom - top), w / high);
            Some(if upright { Bands { upright, frame, film } } else { Bands { upright, frame: 1.0 / frame, film: 1.0 / film } })
        })
    })
}

/// A shape in the words of a ratio menu.
fn ratio(r: f64) -> String {
    const KNOWN: [(f64, f64, &str); 8] = [(16.0, 9.0, "16:9"), (9.0, 16.0, "9:16"), (1.0, 1.0, "1:1"), (4.0, 3.0, "4:3"), (3.0, 4.0, "3:4"), (4.0, 5.0, "4:5"), (2.0, 1.0, "2:1"), (2.35, 1.0, "2.35:1")];
    let best = KNOWN.iter().map(|k| (k.2, (k.0 / k.1 / r).ln().abs())).min_by(|a, b| a.1.total_cmp(&b.1));
    match best {
        Some((n, off)) if off < 0.05 => n.to_string(),
        _ => format!("{r:.2} to 1"),
    }
}

/// What kind of file a name is of: a film (true) or a picture (false).
fn film_or_picture(name: &str) -> Option<bool> {
    let end = name.trim().trim_end_matches(['"', '”']).rsplit_once('.')?.1.to_lowercase();
    match end.as_str() {
        "mp4" | "mov" | "m4v" | "mkv" | "avi" | "webm" => Some(true),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "tiff" => Some(false),
        _ => None,
    }
}

impl Run<'_> {
    /// A film chosen on top of a picture, for a film to be made: they go in in
    /// that order, and the picture would give the frame its shape. Said once.
    pub(super) fn film_first(&mut self, a: &Value) -> Option<String> {
        let label = a["label"].as_str().unwrap_or("").to_string();
        let film = film_or_picture(&label)?;
        let more = a["modifiers"].as_array().is_some_and(|m| m.iter().any(|m| matches!(m.as_str(), Some("cmd" | "shift"))));
        let picture = film && more && film_or_picture(&self.chosen) == Some(false);
        let made = self.cfg.task.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "video" | "film" | "movie" | "phim" | "clip" | "capcut" | "imovie"));
        if picture && made && !self.order_told {
            self.order_told = true;
            return Some(format!("not chosen yet: “{}” was chosen first, and files often go into an editor in the order they were chosen: the first one on the timeline gives the whole film its shape. Choose “{label}” first, alone, and bring it to the timeline before anything else; add the picture after it. If this is no editor, or the order does not matter here, choose it again as you did", self.chosen));
        }
        self.chosen = label;
        None
    }

    /// Told before an export: the film lies in a frame of another shape.
    pub(super) fn other_frame(&mut self, a: &Value) -> Option<Bands> {
        let s = sides(&a["film"])?;
        let look = self.look_points();
        let (ux, uy) = (look.0 / 1000.0 * self.scale, look.1 / 1000.0 * self.scale);
        let f = self.d.grab().ok()?;
        bands(&f, [s[0] * ux, s[1] * uy, s[2] * ux, s[3] * uy])
    }

    pub(super) fn frame_said(b: &Bands) -> String {
        format!(
            "the frame does not have the shape of the film. Measured in the preview: the film is {}, the frame around it {}, with empty bands {}. They will be in the exported file. The frame took its shape from something else, often from what was put in first. Set the project's ratio (a button or menu called Ratio, Aspect ratio, Canvas or Format, near the preview or in the project's settings) to {}, look whether the bands are gone, check the places and sizes of what lies over the film again, then press this again with film and seen read anew. Only if the user asked for a frame of this shape, or the bands are part of the film's own file, press again with bands: “asked” or “in the file”",
            ratio(b.film),
            ratio(b.frame),
            if b.upright { "above and below it" } else { "at its left and right" },
            ratio(b.film)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str, [l, t, r, b]: [f64; 4], (w, h): (f64, f64)) -> Value {
        json!({"name": name, "left": l, "top": t, "right": r, "bottom": b, "own_width": w, "own_height": h})
    }

    #[test]
    fn a_thing_whose_shape_is_not_its_own_is_cut_at_the_edge_it_lies_at() {
        let film = json!({"left": 124, "top": 42, "right": 372, "bottom": 181});
        let say = |v: Value| cut_off(&film, &json!([v]), (1.0, 1.0)).join("; ");
        // Its top is said to be below the film's, as the eye takes it: the
        // width tells that a part is missing.
        let t = say(at("logo", [197.0, 47.0, 298.0, 123.0], (1.0, 1.0)));
        assert!(t.contains("cut at the top edge") && t.contains("move it down by 18%"), "{t}");
        assert_eq!(say(at("logo", [197.0, 50.0, 298.0, 150.0], (1.0, 1.0))), "");
        assert!(say(at("logo", [197.0, 120.0, 298.0, 181.0], (1.0, 1.0))).contains("bottom edge"));
        assert!(say(at("logo", [124.0, 60.0, 154.0, 120.0], (45.0, 45.0))).contains("cut at the left edge"));
        assert!(say(at("logo", [340.0, 60.0, 372.0, 120.0], (45.0, 45.0))).contains("move it to the left"));
        // Cut a little, with its edge on the film's; and one whose shape was
        // taken from the part that shows.
        assert!(say(at("logo", [197.0, 42.0, 298.0, 134.0], (1.0, 1.0))).contains("cut at the top edge"));
        assert!(say(at("logo", [197.0, 42.0, 298.0, 105.0], (1.6, 1.0))).contains("if more of it shows than before"));
        assert!(say(at("logo", [197.0, 42.0, 298.0, 143.0], (1.0, 1.0))).contains("until a small gap shows"));
        // A band from edge to edge is meant to lie there.
        assert_eq!(say(at("band", [124.0, 160.0, 372.0, 181.0], (12.0, 1.0))), "");
        // Stretched on purpose in the middle, or read a little wrong: whole.
        assert_eq!(say(at("bar", [180.0, 100.0, 300.0, 120.0], (4.0, 1.0))), "");
        assert_eq!(say(at("logo", [197.0, 48.0, 298.0, 141.0], (1.0, 1.0))), "");
        // As wrong this near the edge, a real cut read the same: asked.
        assert!(say(at("logo", [197.0, 46.0, 298.0, 139.0], (1.0, 1.0))).contains("top edge"));
        // Read a little inside the film, and a little too wide for its height:
        // the reading of the edge is no finer than that, so it may be cut.
        assert!(say(at("logo", [197.0, 45.0, 298.0, 141.0], (1.0, 1.0))).contains("top edge"));
        assert!(say(at("logo", [127.0, 60.0, 184.0, 120.0], (1.0, 1.0))).contains("left edge"));
        // The same gap with its own shape, or too narrow for a cut there.
        assert_eq!(say(at("logo", [197.0, 45.0, 298.0, 145.0], (1.0, 1.0))), "");
        assert_eq!(say(at("logo", [197.0, 45.0, 293.0, 145.0], (1.0, 1.0))), "");
        // Too large to fit.
        assert!(say(at("logo", [150.0, 42.0, 346.0, 181.0], (1.0, 1.0))).contains("make it smaller"));
        // Nothing to go by.
        assert!(cut_off(&json!(null), &json!([]), (1.0, 1.0)).is_empty() && say(json!({"name": "logo", "left": 1})).is_empty());
    }

    #[test]
    fn a_grid_with_other_steps_down_than_across_is_measured_right() {
        // 0-1000 across 1280 points and down 800.
        let film = json!({"left": 100, "top": 100, "right": 600, "bottom": 550});
        assert!(cut_off(&film, &json!([at("logo", [300.0, 110.0, 400.0, 270.0], (1.0, 1.0))]), (1.28, 0.8)).is_empty());
        assert_eq!(cut_off(&film, &json!([at("logo", [300.0, 110.0, 400.0, 210.0], (1.0, 1.0))]), (1.28, 0.8)).len(), 1);
    }

    #[test]
    fn a_file_is_a_film_or_a_picture_by_its_name() {
        assert_eq!(["clip.mp4", "Logo.PNG", "notes.txt", "Export"].map(film_or_picture), [Some(true), Some(false), None, None]);
    }

    /// A picture of a ground with boxes on it.
    fn picture(boxes: &[([usize; 4], u8)]) -> Frame {
        let (w, h) = (1000, 700);
        let mut data = vec![38u8; w * h * 4];
        for ([l, t, r, b], c) in boxes {
            for y in *t..*b {
                for x in *l..*r {
                    data[(y * w + x) * 4..(y * w + x) * 4 + 3].fill(*c);
                }
            }
        }
        Frame { w, h, data, bgra: false }
    }

    #[test]
    fn a_film_in_a_frame_of_another_shape_is_measured() {
        // A wide film in a square, with a line of words in the lower band.
        let square = picture(&[([300, 100, 700, 500], 0), ([300, 188, 700, 412], 120), ([420, 440, 580, 456], 250)]);
        // Read well, a little off, and around the bands.
        for film in [[300.0, 188.0, 700.0, 412.0], [303.0, 192.0, 697.0, 409.0], [298.0, 184.0, 702.0, 417.0], [305.0, 194.0, 705.0, 418.0], [320.0, 188.0, 718.0, 412.0], [300.0, 188.0, 700.0, 340.0], [300.0, 250.0, 700.0, 410.0], [300.0, 100.0, 700.0, 500.0]] {
            let b = bands(&square, film).unwrap_or_else(|| panic!("{film:?}"));
            assert!(b.upright && ratio(b.film) == "16:9" && ratio(b.frame) == "1:1", "{b:?}");
        }
        // An upright film in a wide frame.
        let wide = picture(&[([100, 200, 900, 650], 0), ([373, 200, 627, 650], 120)]);
        let b = bands(&wide, [373.0, 200.0, 627.0, 650.0]).unwrap();
        assert!(!b.upright && ratio(b.film) == "9:16" && ratio(b.frame) == "16:9", "{b:?}");
        assert!(Run::frame_said(&b).contains("Format, near the preview or in the project's settings) to 9:16"));
        let film = [300.0, 188.0, 700.0, 412.0];
        // It fills its frame; bars of a player as long as the panel; bands on
        // one side only; a black page around it.
        assert_eq!(bands(&picture(&[([300, 188, 700, 412], 120)]), film), None);
        assert_eq!(bands(&picture(&[([200, 130, 800, 188], 0), ([200, 412, 800, 470], 0), ([300, 188, 700, 412], 120)]), film), None);
        assert_eq!(bands(&picture(&[([300, 188, 700, 500], 0), ([300, 188, 700, 412], 120)]), film), None);
        assert_eq!(bands(&picture(&[([0, 0, 1000, 700], 0), ([300, 188, 700, 412], 120)]), film), None);
        // A panel hardly wider than the film.
        assert_eq!(bands(&picture(&[([290, 120, 710, 480], 21), ([300, 188, 700, 412], 120)]), film), None);
        // White at both ends, as a page of a talk is.
        assert_eq!(bands(&picture(&[([300, 188, 700, 412], 250), ([300, 260, 700, 340], 120)]), film), None);
        assert_eq!(bands(&square, [900.0, 600.0, 1400.0, 900.0]), None);
    }
}
