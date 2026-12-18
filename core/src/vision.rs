//! Cheap, model-free looks at a frame: which tiles changed, and how big the
//! picture is once it is shrunk and encoded for a model.
use anyhow::Result;
use fast_image_resize as fir;
use image::codecs::jpeg::JpegEncoder;

/// One screen picture, 4 bytes per pixel.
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
    let (tx, ty) = (a.w.div_ceil(TILE), a.h.div_ceil(TILE));
    if a.w != b.w || a.h != b.h {
        return vec![true; tx * ty];
    }
    let d = tile_diff_inner(a, b, None);
    d.1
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
    let rgb: Vec<u8> = small.buffer().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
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
