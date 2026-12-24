//! Texts read from the picture of the front window by macOS itself (Vision),
//! on this Mac, for windows that tell Accessibility nothing: a canvas, a
//! remote desktop. Only what changed since the last reading is read again.
use anyhow::{Result, anyhow};
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel};

use crate::vision::{self, Frame};

type Area = (usize, usize, usize, usize);

/// Around a change, so that a line is read whole when a part of it changed.
const AROUND: usize = 48;

fn touch(a: Area, b: Area) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

fn together(a: Area, b: Area) -> Area {
    let (x, y) = (a.0.min(b.0), a.1.min(b.1));
    (x, y, (a.0 + a.2).max(b.0 + b.2) - x, (a.1 + a.3).max(b.1 + b.3) - y)
}

/// Reads the lines in a part of a picture that is `wide` points across, both
/// in points.
pub fn reader(wide: f64) -> crate::desktop::LineReader {
    let wide = wide.max(1.0);
    Box::new(move |picture, part| {
        let s = picture.w as f64 / wide;
        let (x, y) = (part[0].max(0.0) * s, part[1].max(0.0) * s);
        let (w, h) = ((part[2] * s).min(picture.w as f64 - x), (part[3] * s).min(picture.h as f64 - y));
        if w < 20.0 || h < 20.0 {
            return Vec::new();
        }
        let lines = lines(picture, (x as usize, y as usize, w as usize, h as usize)).unwrap_or_else(|e| {
            eprintln!("{e:#}");
            Vec::new()
        });
        lines.into_iter().map(|((x, y, w, h), t)| ([x, y, w, h].map(|v| v as f64 / s), t)).collect()
    })
}

/// The lines of text in a part of the picture, and where they are in it.
pub fn lines(f: &Frame, part: Area) -> Result<Vec<(Area, String)>> {
    let jpeg = vision::encode_jpeg(f, Some(part), usize::MAX, 90)?;
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        // The fast level knows no Vietnamese.
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        request.setUsesLanguageCorrection(false);
        request.setRecognitionLanguages(&NSArray::from_retained_slice(&[NSString::from_str("en-US"), NSString::from_str("vi-VT")]));
        let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &NSData::with_bytes(&jpeg), &NSDictionary::new());
        let one: Retained<VNRequest> = Retained::into_super(Retained::into_super(request.clone()));
        handler.performRequests_error(&NSArray::from_retained_slice(&[one])).map_err(|e| anyhow!("reading the picture: {e}"))?;
        let mut out = Vec::new();
        for seen in request.results().iter().flatten() {
            let Some(text) = seen.topCandidates(1).firstObject().map(|t| t.string().to_string()) else { continue };
            let b = unsafe { seen.boundingBox() };
            // From 0 to 1, counted from the bottom.
            let (w, h) = (part.2 as f64, part.3 as f64);
            let at = (part.0 + (b.origin.x * w).max(0.0) as usize, part.1 + ((1.0 - b.origin.y - b.size.height) * h).max(0.0) as usize, (b.size.width * w) as usize + 1, (b.size.height * h) as usize + 1);
            out.push((at, text));
        }
        out.sort_by_key(|(a, _)| (a.1, a.0));
        Ok(out)
    })
}

/// The front window's picture and the lines read in it.
#[derive(Default)]
pub struct Picture {
    last: Option<(Frame, i32, Area)>,
    lines: Vec<(Area, String)>,
}

impl Picture {
    /// The texts in the front window now. None when it can't be looked at: a
    /// window of an app that must not be read lies in the same place.
    pub fn texts(&mut self, pid: i32, screen: (f64, f64), excluded: &[String]) -> Option<Vec<String>> {
        let all = super::windows(pid);
        let r = all.iter().find(|(_, w, _)| w.front && w.layer == 0 && w.rect[2] > 80.0 && w.rect[3] > 80.0)?.1.rect;
        // (A password manager's sign in the menu bar is a window as well.)
        let over = |o: [f64; 4]| o[2] > 40.0 && o[3] > 40.0 && o[0] < r[0] + r[2] && r[0] < o[0] + o[2] && o[1] < r[1] + r[3] && r[1] < o[1] + o[3];
        if all.iter().any(|(_, w, _)| crate::safety::is_excluded(&w.owner, excluded) && over(w.rect)) {
            *self = Self::default();
            return None;
        }
        let m = xcap::Monitor::all().ok()?.into_iter().find(|m| m.is_primary().unwrap_or(false))?;
        let img = crate::capture::take(|| m.capture_image())?.ok()?;
        let f = Frame { w: img.width() as usize, h: img.height() as usize, data: img.into_raw(), bgra: false };
        let s = f.w as f64 / screen.0;
        let (x, y) = (r[0].max(0.0), r[1].max(0.0));
        let area = ((x * s) as usize, (y * s) as usize, ((r[2].min(screen.0 - x)).max(1.0) * s) as usize, ((r[3].min(screen.1 - y)).max(1.0) * s) as usize);
        let part = match &self.last {
            Some((before, p, a)) if *p == pid && *a == area => {
                let Some((x, y, w, h)) = vision::tile_diff(before, &f).bbox else {
                    return Some(self.told());
                };
                let (x, y) = (x.saturating_sub(AROUND), y.saturating_sub(AROUND));
                (x, y, w + 2 * AROUND, h + 2 * AROUND)
            }
            _ => {
                self.lines.clear();
                area
            }
        };
        self.last = Some((f, pid, area));
        if touch(part, area) {
            // A line that reaches into the changed part is read again whole.
            let mut part = part;
            for (a, _) in &self.lines {
                if touch(*a, part) {
                    part = together(part, *a);
                }
            }
            let (x, y) = (part.0.max(area.0), part.1.max(area.1));
            let part = (x, y, (part.0 + part.2).min(area.0 + area.2).saturating_sub(x), (part.1 + part.3).min(area.1 + area.3).saturating_sub(y));
            self.lines.retain(|(a, _)| !touch(*a, part));
            match lines(&self.last.as_ref()?.0, part) {
                Ok(new) => self.lines.extend(new),
                Err(e) => eprintln!("{e:#}"),
            }
            self.lines.sort_by_key(|(a, _)| (a.1, a.0));
        }
        Some(self.told())
    }

    fn told(&self) -> Vec<String> {
        self.lines.iter().map(|(_, t)| crate::notebook::line(t, 160)).filter(|t| t.chars().filter(|c| c.is_alphanumeric()).count() > 1).collect()
    }
}
