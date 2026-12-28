//! Cheap, model-free looks at a frame: which tiles changed, and how big the
//! picture is once it is shrunk and encoded for a model.
use anyhow::Result;
use fast_image_resize as fir;
use image::codecs::jpeg::JpegEncoder;

/// One screen picture, 4 bytes per pixel.
#[derive(Clone)]
pub struct Frame {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
    /// Byte order is B, G, R, x; otherwise R, G, B, A.
    pub bgra: bool,
}

pub const TILE: usize = 64;

/// Result of comparing two frames tile by tile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Diff {
    pub changed_tiles: usize,
    pub total_tiles: usize,
    /// Bounding box of everything that changed, in pixels: x, y, w, h.
    pub bbox: Option<(usize, usize, usize, usize)>,
}

impl Diff {
    pub fn fraction(&self) -> f64 {
        self.changed_tiles as f64 / self.total_tiles.max(1) as f64
    }
}

/// Exact tile diff: a tile changed if any of its row segments differs. The
/// comparison is a memcmp per segment, so it stops at the first difference.
pub fn tile_diff(a: &Frame, b: &Frame) -> Diff {
    tile_diff_masked(a, b, None)
}

/// Which tiles differ between two frames, one flag per tile, row by row.
pub fn changed_tiles(a: &Frame, b: &Frame) -> Vec<bool> {
    changed_tiles_masked(a, b, None)
}

/// As `changed_tiles`, without the tiles flagged in `ignore`.
pub fn changed_tiles_masked(a: &Frame, b: &Frame, ignore: Option<&[bool]>) -> Vec<bool> {
    let (tx, ty) = (a.w.div_ceil(TILE), a.h.div_ceil(TILE));
    if a.w != b.w || a.h != b.h {
        return vec![true; tx * ty];
    }
    tile_diff_inner(a, b, ignore).1
}

/// As `tile_diff`, but tiles flagged in `ignore` (things that move on their
/// own: a game's background, a playing video) never count as changed.
pub fn tile_diff_masked(a: &Frame, b: &Frame, ignore: Option<&[bool]>) -> Diff {
    tile_diff_inner(a, b, ignore).0
}

fn tile_diff_inner(a: &Frame, b: &Frame, ignore: Option<&[bool]>) -> (Diff, Vec<bool>) {
    let (w, h) = (a.w, a.h);
    let (tx, ty) = (w.div_ceil(TILE), h.div_ceil(TILE));
    if a.w != b.w || a.h != b.h {
        return (Diff { changed_tiles: tx * ty, total_tiles: tx * ty, bbox: Some((0, 0, w, h)) }, vec![true; tx * ty]);
    }
    let ignore = ignore.filter(|m| m.len() == tx * ty);
    let mut changed = vec![false; tx * ty];
    if let Some(m) = ignore {
        // Ignored tiles start "changed" so they are skipped, then cleared.
        changed.copy_from_slice(m);
    }
    for y in 0..h {
        let row = y * w * 4;
        // Fast path: most rows of a mostly static screen are identical.
        if a.data[row..row + w * 4] == b.data[row..row + w * 4] {
            continue;
        }
        let trow = (y / TILE) * tx;
        for t in 0..tx {
            if changed[trow + t] {
                continue;
            }
            let (x0, x1) = (t * TILE, ((t + 1) * TILE).min(w));
            if a.data[row + x0 * 4..row + x1 * 4] != b.data[row + x0 * 4..row + x1 * 4] {
                changed[trow + t] = true;
            }
        }
    }
    if let Some(m) = ignore {
        for (c, i) in changed.iter_mut().zip(m) {
            if *i {
                *c = false;
            }
        }
    }
    let (mut n, mut minx, mut miny, mut maxx, mut maxy) = (0, usize::MAX, usize::MAX, 0, 0);
    for (i, c) in changed.iter().enumerate() {
        if *c {
            n += 1;
            let (cx, cy) = (i % tx, i / tx);
            minx = minx.min(cx);
            miny = miny.min(cy);
            maxx = maxx.max(cx);
            maxy = maxy.max(cy);
        }
    }
    let bbox = (n > 0).then(|| {
        let (x, y) = (minx * TILE, miny * TILE);
        (x, y, ((maxx + 1) * TILE).min(w) - x, ((maxy + 1) * TILE).min(h) - y)
    });
    (Diff { changed_tiles: n, total_tiles: tx * ty, bbox }, changed)
}

/// Paint a magenta outline `t` pixels thick around `r` (x, y, w, h).
pub fn draw_box(f: &mut Frame, r: (usize, usize, usize, usize), t: usize) {
    let (x0, y0) = (r.0.min(f.w), r.1.min(f.h));
    let (x1, y1) = ((r.0 + r.2).min(f.w), (r.1 + r.3).min(f.h));
    let px = if f.bgra { [255u8, 0, 255, 255] } else { [255, 0, 255, 255] };
    for y in y0..y1 {
        for x in x0..x1 {
            if x < x0 + t || x + t >= x1 || y < y0 + t || y + t >= y1 {
                let i = (y * f.w + x) * 4;
                f.data[i..i + 4].copy_from_slice(&px);
            }
        }
    }
}

/// A 48x30 grey thumbnail compared (mean absolute difference),
/// here by point-sampling a 4x4 grid inside each cell.
pub fn fingerprint(f: &Frame) -> Vec<u8> {
    const FW: usize = 48;
    const FH: usize = 30;
    let (r, b) = if f.bgra { (2, 0) } else { (0, 2) };
    let mut out = Vec::with_capacity(FW * FH);
    for cy in 0..FH {
        for cx in 0..FW {
            let mut sum = 0u32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let x = (cx * 4 + sx) * f.w / (FW * 4);
                    let y = (cy * 4 + sy) * f.h / (FH * 4);
                    let p = &f.data[(y * f.w + x) * 4..];
                    sum += (p[r] as u32 * 3 + p[1] as u32 * 6 + p[b] as u32) / 10;
                }
            }
            out.push((sum / 16) as u8);
        }
    }
    out
}

pub fn fingerprint_mad(a: &[u8], b: &[u8]) -> f32 {
    let s: u32 = a.iter().zip(b).map(|(x, y)| x.abs_diff(*y) as u32).sum();
    s as f32 / a.len().max(1) as f32
}

/// Fraction (0 to 1) of sampled pixels that differ between two frames of
/// the same size inside `r` (x, y, w, h in pixels). Samples every 4th pixel.
pub fn changed_in(a: &Frame, b: &Frame, r: (usize, usize, usize, usize)) -> f64 {
    if a.w != b.w || a.h != b.h {
        return 1.0;
    }
    let (x0, y0) = (r.0.min(a.w), r.1.min(a.h));
    let (x1, y1) = ((r.0 + r.2).min(a.w), (r.1 + r.3).min(a.h));
    let (mut n, mut diff) = (0usize, 0usize);
    for y in (y0..y1).step_by(4) {
        for x in (x0..x1).step_by(4) {
            let i = (y * a.w + x) * 4;
            n += 1;
            let d: i32 = (0..3).map(|k| (a.data[i + k] as i32 - b.data[i + k] as i32).abs()).sum();
            if d > 24 {
                diff += 1;
            }
        }
    }
    if n == 0 { 0.0 } else { diff as f64 / n as f64 }
}

/// Which cells of `cell` by `cell` pixels inside `r` have a pixel that
/// differs, row by row, and how many there are in a row.
pub fn changed_cells(a: &Frame, b: &Frame, r: (usize, usize, usize, usize), cell: usize) -> (Vec<bool>, usize) {
    let (x0, y0) = (r.0.min(a.w), r.1.min(a.h));
    let (x1, y1) = ((r.0 + r.2).min(a.w), (r.1 + r.3).min(a.h));
    let across = (x1 - x0).div_ceil(cell);
    let mut cells = vec![a.w != b.w || a.h != b.h; across * (y1 - y0).div_ceil(cell)];
    if a.w != b.w || a.h != b.h {
        return (cells, across);
    }
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * a.w + x) * 4;
            if (0..3).map(|k| (a.data[i + k] as i32 - b.data[i + k] as i32).abs()).sum::<i32>() > 24 {
                cells[(y - y0) / cell * across + (x - x0) / cell] = true;
            }
        }
    }
    (cells, across)
}

/// Every 4th pixel each way inside `r`, three bytes each: a copy small enough
/// to keep, for `samples_differ`.
pub fn sampled(f: &Frame, r: (usize, usize, usize, usize)) -> Vec<u8> {
    let (x1, y1) = ((r.0 + r.2).min(f.w), (r.1 + r.3).min(f.h));
    (r.1..y1).step_by(4).flat_map(|y| (r.0..x1).step_by(4).map(move |x| (y * f.w + x) * 4)).flat_map(|i| [f.data[i], f.data[i + 1], f.data[i + 2]]).collect()
}

/// Fraction (0 to 1) of the pixels that differ between two such copies.
pub fn samples_differ(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() {
        return 1.0;
    }
    let diff = a.chunks_exact(3).zip(b.chunks_exact(3)).filter(|(p, q)| p.iter().zip(*q).map(|(m, n)| (*m as i32 - *n as i32).abs()).sum::<i32>() > 24).count();
    diff as f64 / (a.len() / 3).max(1) as f64
}

/// `changed_in`, without the parts in `skip` (pixels) and the tiles in
/// `moving`, which changed by themselves before.
pub fn changed_outside(a: &Frame, b: &Frame, r: (usize, usize, usize, usize), skip: &[(usize, usize, usize, usize)], moving: &[bool]) -> f64 {
    if a.w != b.w || a.h != b.h {
        return 1.0;
    }
    let tx = a.w.div_ceil(TILE);
    let (mut n, mut diff) = (0usize, 0usize);
    for y in (r.1.min(a.h)..(r.1 + r.3).min(a.h)).step_by(4) {
        for x in (r.0.min(a.w)..(r.0 + r.2).min(a.w)).step_by(4) {
            n += 1;
            if moving.get(y / TILE * tx + x / TILE) == Some(&true) || skip.iter().any(|s| x >= s.0 && y >= s.1 && x < s.0 + s.2 && y < s.1 + s.3) {
                continue;
            }
            let i = (y * a.w + x) * 4;
            diff += usize::from((0..3).map(|k| (a.data[i + k] as i32 - b.data[i + k] as i32).abs()).sum::<i32>() > 24);
        }
    }
    if n == 0 { 0.0 } else { diff as f64 / n as f64 }
}

/// The box of the one-coloured shape around a point (a button nothing can
/// name), within `r`, all in pixels. `None` where the colour runs over half
/// of `r`: that is the page itself.
pub fn shape_at(f: &Frame, at: (usize, usize), r: (usize, usize, usize, usize)) -> Option<(usize, usize, usize, usize)> {
    const STEP: usize = 4;
    let (x1, y1) = ((r.0 + r.2).min(f.w), (r.1 + r.3).min(f.h));
    if at.0 < r.0 || at.1 < r.1 || at.0 >= x1 || at.1 >= y1 {
        return None;
    }
    let (gw, gh) = ((x1 - r.0).div_ceil(STEP), (y1 - r.1).div_ceil(STEP));
    let rgb = |g: (usize, usize)| {
        let i = ((r.1 + g.1 * STEP) * f.w + r.0 + g.0 * STEP) * 4;
        [f.data[i] as i32, f.data[i + 1] as i32, f.data[i + 2] as i32]
    };
    let (cx, cy) = ((at.0 - r.0) / STEP, (at.1 - r.1) / STEP);
    // The point may be on a letter: the commonest colour near it is the button.
    let near: Vec<_> = (cy.saturating_sub(6)..(cy + 7).min(gh)).flat_map(|y| (cx.saturating_sub(6)..(cx + 7).min(gw)).map(move |x| (x, y))).collect();
    let mut count = std::collections::HashMap::new();
    for g in &near {
        *count.entry(rgb(*g)).or_insert(0) += 1;
    }
    let colour = *count.iter().max_by_key(|(c, n)| (**n, **c))?.0;
    let same = |g: (usize, usize)| (0..3).map(|k| (rgb(g)[k] - colour[k]).abs()).sum::<i32>() <= 24;
    let mut seen = vec![false; gw * gh];
    let mut todo: Vec<_> = near.into_iter().filter(|g| same(*g)).collect();
    let (mut lo, mut hi, mut n) = ((gw, gh), (0, 0), 0);
    while let Some((x, y)) = todo.pop() {
        if std::mem::replace(&mut seen[y * gw + x], true) {
            continue;
        }
        n += 1;
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
        let next = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
        todo.extend(next.into_iter().filter(|g| g.0 < gw && g.1 < gh && !seen[g.1 * gw + g.0] && same(*g)));
    }
    (n > 0 && n * 2 <= gw * gh).then_some((r.0 + lo.0 * STEP, r.1 + lo.1 * STEP, (hi.0 - lo.0 + 1) * STEP, (hi.1 - lo.1 + 1) * STEP))
}

/// The box drawn around a short text, by its edges: from the text on, each way,
/// up to where the colour behind it ends, however thin that line is. All in
/// pixels (x, y, w, h). `None` where no edge comes within `far`.
pub fn box_around(f: &Frame, text: (usize, usize, usize, usize), far: (usize, usize)) -> Option<(usize, usize, usize, usize)> {
    let (l, t, r, b) = (text.0, text.1, text.0 + text.2, text.1 + text.3);
    if text.2 == 0 || text.3 == 0 || r >= f.w || b >= f.h {
        return None;
    }
    let rgb = |x: usize, y: usize| {
        let i = (y * f.w + x) * 4;
        [f.data[i] as i32, f.data[i + 1] as i32, f.data[i + 2] as i32]
    };
    let mut count = std::collections::HashMap::new();
    for y in t..b {
        for x in l..r {
            *count.entry(rgb(x, y)).or_insert(0) += 1;
        }
    }
    let colour = *count.iter().max_by_key(|(c, n)| (**n, **c))?.0;
    let ends = |(x, y): &(usize, usize)| (0..3).map(|k| (rgb(*x, *y)[k] - colour[k]).abs()).sum::<i32>() > 24;
    let cx = (l + r) / 2;
    let up = (t.saturating_sub(far.1)..t).rev().map(|y| (cx, y)).find(ends)?.1;
    let down = (b..(b + far.1).min(f.h)).map(|y| (cx, y)).find(ends)?.1;
    // Along the upper edge, over whatever else is written in the box.
    let row = up + ((down - up) / 10).max(2);
    let left = (l.saturating_sub(far.0)..l).rev().map(|x| (x, row)).find(ends)?.0;
    let right = (r..(r + far.0).min(f.w)).map(|x| (x, row)).find(ends)?.0;
    Some((left, up, right - left, down - up))
}

/// What is drawn in a box of one colour, left to right: each piece with a gap
/// of `gap` pixels to the next.
pub fn pieces(f: &Frame, b: (usize, usize, usize, usize), gap: usize) -> Vec<(usize, usize, usize, usize)> {
    let (x1, y1) = ((b.0 + b.2).min(f.w), (b.1 + b.3).min(f.h));
    let rgb = |x: usize, y: usize| {
        let i = (y * f.w + x) * 4;
        [f.data[i] as i32, f.data[i + 1] as i32, f.data[i + 2] as i32]
    };
    let mut count = std::collections::HashMap::new();
    for (x, y) in (b.1..y1).flat_map(|y| (b.0..x1).map(move |x| (x, y))) {
        *count.entry(rgb(x, y)).or_insert(0) += 1;
    }
    let Some(colour) = count.iter().max_by_key(|(c, n)| (**n, **c)).map(|(c, _)| *c) else { return Vec::new() };
    let mut out: Vec<(usize, usize, usize, usize)> = Vec::new();
    for x in b.0..x1 {
        let ink: Vec<usize> = (b.1..y1).filter(|y| (0..3).map(|k| (rgb(x, *y)[k] - colour[k]).abs()).sum::<i32>() > 90).collect();
        let (Some(top), Some(low)) = (ink.first(), ink.last()) else { continue };
        match out.last_mut().filter(|l| x <= l.0 + l.2 + gap) {
            Some(l) => {
                let (t, b) = (l.1.min(*top), (l.1 + l.3).max(low + 1));
                *l = (l.0, t, x + 1 - l.0, b - t);
            }
            None => out.push((x, *top, 1, low + 1 - top)),
        }
    }
    out
}

/// A part of the picture three times side by side: the reader passes over a
/// digit that stands alone.
pub fn thrice(f: &Frame, part: (usize, usize, usize, usize)) -> Frame {
    let (w, h) = (part.2.min(f.w.saturating_sub(part.0)), part.3.min(f.h.saturating_sub(part.1)));
    let mut data = Vec::with_capacity(w * 3 * h * 4);
    for y in part.1..part.1 + h {
        let i = (y * f.w + part.0) * 4;
        for _ in 0..3 {
            data.extend_from_slice(&f.data[i..i + w * 4]);
        }
    }
    Frame { w: w * 3, h, data, bgra: f.bgra }
}

/// Private mode: paint everything outside `keep` (x, y, w, h in pixels)
/// a flat dark grey, so only the chosen app's windows are ever sent.
pub fn mask_outside(f: &mut Frame, keep: &[(usize, usize, usize, usize)]) {
    let grey = 24u8;
    for y in 0..f.h {
        let spans: Vec<(usize, usize)> = keep.iter().filter(|r| y >= r.1 && y < r.1 + r.3).map(|r| (r.0.min(f.w), (r.0 + r.2).min(f.w))).collect();
        let row = y * f.w * 4;
        for x in 0..f.w {
            if !spans.iter().any(|&(a, b)| x >= a && x < b) {
                let p = row + x * 4;
                f.data[p] = grey;
                f.data[p + 1] = grey;
                f.data[p + 2] = grey;
            }
        }
    }
}

/// Paint over these rectangles (a password manager's windows).
pub fn mask_inside(f: &mut Frame, hide: &[(usize, usize, usize, usize)]) {
    for &(x0, y0, w, h) in hide {
        for y in y0.min(f.h)..(y0 + h).min(f.h) {
            let row = y * f.w * 4;
            for x in x0.min(f.w)..(x0 + w).min(f.w) {
                let p = row + x * 4;
                f.data[p] = 24;
                f.data[p + 1] = 24;
                f.data[p + 2] = 24;
            }
        }
    }
}

/// Crop (x, y, w, h), shrink to at most `max_w` wide, encode as JPEG.
pub fn encode_jpeg(f: &Frame, crop: Option<(usize, usize, usize, usize)>, max_w: usize, quality: u8) -> Result<Vec<u8>> {
    encode(f, crop, max_w, quality, false)
}

/// The whole frame, as encode_jpeg makes it, in the top left corner of a
/// black square as long as its longer side.
pub fn encode_square(f: &Frame, max_w: usize, quality: u8) -> Result<Vec<u8>> {
    encode(f, None, max_w, quality, true)
}

fn encode(f: &Frame, crop: Option<(usize, usize, usize, usize)>, max_w: usize, quality: u8, square: bool) -> Result<Vec<u8>> {
    // A crop is kept inside the frame: one reaching past its edge (a zoom
    // near the bottom right) once panicked here.
    let (x0, y0, cw, ch) = match crop {
        Some((x, y, w, h)) => {
            let x = x.min(f.w.saturating_sub(1));
            let y = y.min(f.h.saturating_sub(1));
            (x, y, w.min(f.w - x).max(1), h.min(f.h - y).max(1))
        }
        None => (0, 0, f.w, f.h),
    };
    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for y in y0..y0 + ch {
        let row = &f.data[(y * f.w + x0) * 4..(y * f.w + x0 + cw) * 4];
        if f.bgra {
            for p in row.chunks_exact(4) {
                rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
            }
        } else {
            rgba.extend_from_slice(row);
        }
    }
    let (dw, dh) = if cw > max_w { (max_w, (ch * max_w / cw).max(1)) } else { (cw, ch) };
    let src = fir::images::Image::from_vec_u8(cw as u32, ch as u32, rgba, fir::PixelType::U8x4)?;
    let small = if (dw, dh) == (cw, ch) {
        src
    } else {
        let mut dst = fir::images::Image::new(dw as u32, dh as u32, fir::PixelType::U8x4);
        let opts = fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Bilinear));
        fir::Resizer::new().resize(&src, &mut dst, &opts)?;
        dst
    };
    let mut rgb: Vec<u8> = small.buffer().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    let (mut dw, mut dh) = (dw, dh);
    if square && dw != dh {
        let side = dw.max(dh);
        let mut all = vec![0; side * side * 3];
        for (to, from) in all.chunks_exact_mut(side * 3).zip(rgb.chunks_exact(dw * 3)) {
            to[..dw * 3].copy_from_slice(from);
        }
        (rgb, dw, dh) = (all, side, side);
    }
    let mut out = Vec::with_capacity(64 * 1024);
    JpegEncoder::new_with_quality(&mut out, quality).encode(&rgb, dw as u32, dh as u32, image::ExtendedColorType::Rgb8)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: usize, h: usize, v: u8) -> Frame {
        Frame { w, h, data: vec![v; w * h * 4], bgra: true }
    }

    #[test]
    fn a_square_look_keeps_the_picture_and_adds_black() {
        // Wide, tall, square, and a Retina frame that is scaled down.
        for (w, h, max_w, side, pw, ph) in [(300, 200, 512, 300, 300, 200), (200, 300, 512, 300, 200, 300), (200, 200, 512, 200, 200, 200), (3024, 1964, 512, 512, 512, 332)] {
            let i = image::load_from_memory(&encode_square(&frame(w, h, 200), max_w, 90).unwrap()).unwrap().to_rgb8();
            assert_eq!(i.dimensions(), (side, side), "{w}x{h}");
            assert!(i.get_pixel(pw - 12, ph - 12).0[0] > 180, "{w}x{h}");
            if pw < side {
                assert!(i.get_pixel(pw + 12, 10).0[0] < 20, "{w}x{h}");
            }
            if ph < side {
                assert!(i.get_pixel(10, ph + 12).0[0] < 20, "{w}x{h}");
            }
        }
    }

    #[test]
    fn a_wide_button_that_lights_up_is_not_a_changed_page() {
        let paint = |f: &mut Frame, (x0, y0, w, h): (usize, usize, usize, usize), v: u8| {
            for y in y0..y0 + h {
                f.data[(y * f.w + x0) * 4..(y * f.w + x0 + w) * 4].fill(v);
            }
        };
        let (page, button) = ((0, 0, 1000, 800), (200, 500, 600, 60));
        let mut a = frame(1000, 800, 255);
        paint(&mut a, button, 120);
        paint(&mut a, (480, 520, 40, 20), 250); // its letters
        let mut lit = Frame { data: a.data.clone(), ..a };
        paint(&mut lit, button, 90);
        for at in [(500, 530), (230, 510)] {
            let s = shape_at(&a, at, page).expect("the button");
            assert!(s.0 <= 200 && s.1 <= 500 && s.0 + s.2 >= 797 && s.1 + s.3 >= 557 && s.2 < 620 && s.3 < 80, "{at:?} {s:?}");
            assert_eq!(changed_outside(&a, &lit, page, &[s], &[]), 0.0);
            assert!(changed_outside(&a, &frame(1000, 800, 40), page, &[s], &[]) > 0.5, "a new page still counts");
        }
        assert_eq!(shape_at(&a, (100, 100), page), None, "a miss on the page itself hides nothing");
    }

    #[test]
    fn identical_frames_have_no_diff() {
        let d = tile_diff(&frame(200, 130, 7), &frame(200, 130, 7));
        assert_eq!((d.changed_tiles, d.bbox), (0, None));
        assert_eq!(d.total_tiles, 4 * 3);
    }

    #[test]
    fn one_pixel_marks_one_tile_and_its_box() {
        let a = frame(200, 130, 7);
        let mut b = frame(200, 130, 7);
        b.data[(70 * 200 + 130) * 4] = 9; // x 130, y 70: tile (2, 1)
        let d = tile_diff(&a, &b);
        assert_eq!(d.changed_tiles, 1);
        assert_eq!(d.bbox, Some((128, 64, 64, 64)));
    }

    #[test]
    fn edge_tiles_are_clipped_to_the_frame() {
        let a = frame(200, 130, 7);
        let mut b = frame(200, 130, 7);
        b.data[(129 * 200 + 199) * 4 + 1] = 0; // last pixel
        assert_eq!(tile_diff(&a, &b).bbox, Some((192, 128, 8, 2)));
    }

    #[test]
    fn fingerprint_sees_a_large_change_only() {
        let a = frame(960, 600, 10);
        let mut b = frame(960, 600, 10);
        assert_eq!(fingerprint_mad(&fingerprint(&a), &fingerprint(&b)), 0.0);
        for p in b.data[..960 * 300 * 4].iter_mut() {
            *p = 200;
        }
        assert!(fingerprint_mad(&fingerprint(&a), &fingerprint(&b)) > 50.0);
    }

    #[test]
    fn masking_keeps_only_the_given_rectangles() {
        let mut f = frame(100, 50, 200);
        mask_outside(&mut f, &[(10, 10, 20, 10)]);
        assert_eq!(f.data[(15 * 100 + 15) * 4], 200, "inside is kept");
        assert_eq!(f.data[(5 * 100 + 5) * 4], 24, "outside is painted over");
        assert_eq!(f.data[(15 * 100 + 40) * 4], 24);
    }

    #[test]
    fn jpeg_of_a_crop_is_smaller_than_the_frame() {
        let mut f = frame(640, 400, 0);
        for (i, p) in f.data.iter_mut().enumerate() {
            *p = (i * 31 % 251) as u8;
        }
        let full = encode_jpeg(&f, None, 320, 60).unwrap();
        let crop = encode_jpeg(&f, Some((64, 64, 128, 64)), 320, 60).unwrap();
        assert!(crop.len() < full.len());
        assert_eq!(&full[..2], &[0xFF, 0xD8]);
    }
}

#[cfg(test)]
mod mask_tests {
    use super::*;

    #[test]
    fn masked_tiles_never_count() {
        let w = 256;
        let h = 128;
        let a = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
        let mut b = Frame { w, h, data: vec![0; w * h * 4], bgra: false };
        // Change tile (0,0) (the moving game world) and tile (3,1) (the answer).
        b.data[0] = 9;
        b.data[((70 * w) + 200) * 4] = 9;
        let all = tile_diff(&a, &b);
        assert_eq!(all.changed_tiles, 2);
        let ambient = changed_tiles(&a, &Frame { w, h, data: { let mut d = vec![0; w * h * 4]; d[0] = 1; d }, bgra: false });
        let d = tile_diff_masked(&a, &b, Some(&ambient));
        assert_eq!(d.changed_tiles, 1);
        assert_eq!(d.bbox, Some((192, 64, 64, 64)));
    }
}

#[cfg(test)]
mod crop_tests {
    use super::*;

    #[test]
    fn a_crop_past_the_edge_is_kept_inside_the_frame() {
        let f = Frame { w: 100, h: 80, data: vec![0; 100 * 80 * 4], bgra: true };
        assert!(encode_jpeg(&f, Some((90, 70, 50, 50)), 1600, 80).is_ok());
        assert!(encode_jpeg(&f, Some((500, 500, 10, 10)), 1600, 80).is_ok());
    }
}
