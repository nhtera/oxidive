//! A press on something that moves. The planner aims at a picture that is
//! seconds old by the time it presses: a small figure walks its own width in
//! a quarter of a second. Three quick looks say what moves near the aim, and
//! how fast; the press goes to where it is now.

use crate::vision::Frame;

/// Cells of this many pixels are compared.
const CELL: usize = 3;
/// Seconds a thing is traced back at the speed it has now, at most: after
/// that it may have turned.
const OLD: f64 = 5.0;

/// Cells that differ between two looks, inside `r` (pixels).
fn changed(a: &Frame, b: &Frame, r: [usize; 4]) -> Vec<(i32, i32)> {
    if (a.w, a.h) != (b.w, b.h) {
        return Vec::new();
    }
    let (x1, y1) = ((r[0] + r[2]).min(a.w), (r[1] + r[3]).min(a.h));
    let mut out = Vec::new();
    for y in (r[1]..y1).step_by(CELL) {
        for x in (r[0]..x1).step_by(CELL) {
            let i = (y * a.w + x) * 4;
            if (0..3).map(|k| (a.data[i + k] as i32 - b.data[i + k] as i32).abs()).sum::<i32>() > 60 {
                out.push((x as i32, y as i32));
            }
        }
    }
    out
}

/// Groups of cells no further apart than `gap` pixels, as boxes [x0, y0, x1, y1].
/// The front and the back of a moving thing change, its middle does not.
fn groups(cells: &[(i32, i32)], gap: i32) -> Vec<[i32; 4]> {
    let mut boxes: Vec<[i32; 4]> = Vec::new();
    for &(x, y) in cells {
        let mut own = [x, y, x + CELL as i32, y + CELL as i32];
        loop {
            let near = |b: &[i32; 4]| own[0] - b[2] <= gap && b[0] - own[2] <= gap && own[1] - b[3] <= gap && b[1] - own[3] <= gap;
            let Some(i) = boxes.iter().position(near) else { break };
            let b = boxes.swap_remove(i);
            own = [own[0].min(b[0]), own[1].min(b[1]), own[2].max(b[2]), own[3].max(b[3])];
        }
        boxes.push(own);
    }
    boxes
}

fn middle(b: &[i32; 4]) -> (f64, f64) {
    ((b[0] + b[2]) as f64 / 2.0, (b[1] + b[3]) as f64 / 2.0)
}

/// Where the moving thing the planner means will be `lead` seconds after the
/// last of three looks, taken at `at` (seconds). `aim` is where it was `age`
/// seconds before the first look: of a row that walks one behind the other,
/// the one that is there by now may be the next one, so each is traced back.
/// All in pixels; `scale` is pixels to a point. None: nothing that moves is
/// within 90 points of the aim, or what moves is not one small thing.
pub fn where_now(looks: [&Frame; 3], at: [f64; 3], area: [usize; 4], aim: (f64, f64), age: f64, lead: f64, scale: f64) -> Option<(f64, f64)> {
    let gap = (14.0 * scale) as i32;
    let far = |p: (f64, f64)| (p.0 - aim.0).hypot(p.1 - aim.1);
    let of = |a, b| {
        let mut g = groups(&changed(a, b, area), gap);
        g.retain(|b| ((b[2] - b[0]) as f64) < 120.0 * scale && ((b[3] - b[1]) as f64) < 120.0 * scale);
        g
    };
    let (first, second) = (of(looks[0], looks[1]), of(looks[1], looks[2]));
    // Each change stands for the time halfway between its two looks.
    let (t1, t2) = ((at[0] + at[1]) / 2.0, (at[1] + at[2]) / 2.0);
    let speed = |now: (f64, f64)| {
        let near = |p: &(f64, f64)| (p.0 - now.0).hypot(p.1 - now.1);
        let before = first.iter().map(middle).min_by(|a, b| near(a).total_cmp(&near(b))).filter(|p| near(p) < 30.0 * scale);
        before.filter(|_| t2 > t1).map_or((0.0, 0.0), |b| ((now.0 - b.0) / (t2 - t1), (now.1 - b.1) / (t2 - t1)))
    };
    // Aimed at a guess of where it is by now, nothing was there then: so
    // the nearest one now.
    let nearest = |back: f64| second.iter().map(middle).map(|p| (p, speed(p))).map(|(p, v)| (p, v, far((p.0 - v.0 * back, p.1 - v.1 * back)))).min_by(|a, b| a.2.total_cmp(&b.2));
    let (now, v, off) = nearest(age.min(OLD) + t2 - at[0]).filter(|n| n.2 <= 40.0 * scale).or_else(|| nearest(0.0))?;
    if off > 90.0 * scale {
        return None;
    }
    let ahead = at[2] - t2 + lead;
    // A thing that turns or swings is not thrown far off by one bad reading.
    let step = |v: f64| (v * ahead).clamp(-60.0 * scale, 60.0 * scale);
    Some((now.0 + step(v.0), now.1 + step(v.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Figures of 14 by 36 points at these places, on a plain ground.
    fn look(at: &[(f64, f64)], scale: usize) -> Frame {
        let (w, h) = (600 * scale, 300 * scale);
        let mut f = Frame { w, h, data: vec![230; w * h * 4], bgra: false };
        for (x, y) in at {
            let s = scale as f64;
            for row in ((y - 18.0) * s) as usize..((y + 18.0) * s) as usize {
                let l = (row * w + ((x - 7.0) * s) as usize) * 4;
                f.data[l..l + 14 * scale * 4].fill(40);
            }
        }
        f
    }

    #[test]
    fn the_press_goes_to_where_the_figure_is_now() {
        for scale in [1, 2] {
            // Two walk right at 50 points a second, one stands.
            let at = [0.0, 0.1, 0.2];
            let l: Vec<Frame> = at.iter().map(|t| look(&[(200.0 + 50.0 * t, 150.0), (310.0 + 50.0 * t, 150.0), (250.0, 150.0)], scale)).collect();
            let s = scale as f64;
            let go = |x: f64| where_now([&l[0], &l[1], &l[2]], at, [0, 0, 600 * scale, 300 * scale], (x * s, 150.0 * s), 0.0, 0.1, s);
            let (x, y) = go(165.0).unwrap();
            assert!((x / s - 215.0).abs() < 5.0 && (y / s - 150.0).abs() < 4.0, "{x} {y}");
            assert!((go(350.0).unwrap().0 / s - 325.0).abs() < 5.0);
            // Too far from anything that moves.
            assert_eq!(go(480.0), None);
            // Aimed two seconds ago at the first of the row, at 210: it is at
            // 310 now, and the one behind it is where it was.
            let then = |x: f64| where_now([&l[0], &l[1], &l[2]], at, [0, 0, 600 * scale, 300 * scale], (x * s, 150.0 * s), 2.0, 0.1, s);
            assert!((then(210.0).unwrap().0 / s - 325.0).abs() < 5.0, "{:?}", then(210.0));
        }
        // Nothing moves.
        let l = look(&[(200.0, 150.0)], 1);
        assert_eq!(where_now([&l, &l, &l], [0.0, 0.1, 0.2], [0, 0, 600, 300], (200.0, 150.0), 0.0, 0.1, 1.0), None);
    }
}
