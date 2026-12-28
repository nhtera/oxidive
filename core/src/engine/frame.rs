//! Whether a thing laid over a film shows whole, by numbers: the preview shows
//! only what lies inside the film, so a thing cut at its edge looks whole and
//! only has another shape than its own.
use super::*;

/// How far a reading off the picture may be off its true shape.
const SHAPE: f64 = 0.12;
/// The same for a thing that lies on the film's edge, where a cut is likely.
const SHAPE_AT_EDGE: f64 = 0.05;
/// How near the film's edge counts as on it.
const ON_EDGE: f64 = 0.012;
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
        let near = [(s[0] - f[0]) / (f[2] - f[0]), (f[2] - s[2]) / (f[2] - f[0]), (s[1] - f[1]) / (f[3] - f[1]), (f[3] - s[3]) / (f[3] - f[1])].map(|g| g <= ON_EDGE);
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
        assert_eq!(say(at("logo", [197.0, 46.0, 298.0, 139.0], (1.0, 1.0))), "");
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
}
