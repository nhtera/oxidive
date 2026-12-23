//! Voice navigation on the real Mac: the scrolling part of the front window
//! and its headings through Accessibility, a smooth wheel through CGEvent,
//! and whether slides are being shown.
use super::*;
use crate::desktop::{Area, Inputs, Wheel};
use crate::nav::Part;
use core_foundation::number::{CFNumber, CFNumberRef};
use std::time::{Duration, Instant};

type EventRef = *mut std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    at: Point,
    size: Point,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetActiveDisplayList(max: u32, ids: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(id: u32) -> Rect;
    fn CGEventCreateScrollWheelEvent2(source: *const std::ffi::c_void, units: u32, count: u32, w1: i32, w2: i32, w3: i32) -> EventRef;
    fn CGEventPost(tap: u32, event: EventRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(o: *const std::ffi::c_void);
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCopyParameterizedAttributeValue(el: AXUIElementRef, attr: CFStringRef, param: CFTypeRef, out: *mut CFTypeRef) -> i32;
}

/// Turns the wheel in points, like a trackpad.
/// In background mode too: a wheel posted straight to a browser's process
/// is dropped, so it always goes to the window under the pointer.
struct MacWheel {
    guard: crate::guard::Guard,
    at: (f64, f64),
    screen: (f64, f64),
}

impl Wheel for MacWheel {
    fn by(&mut self, dy: i32) {
        let to = crate::guard::To::Point(self.at.0, self.at.1);
        if self.guard.check(to, &super::receiver(to, self.screen)).is_err() {
            return;
        }
        // kCGScrollEventUnitPixel = 0; a positive wheel goes up.
        unsafe {
            let e = CGEventCreateScrollWheelEvent2(std::ptr::null(), 0, 1, -dy, 0, 0);
            if e.is_null() {
                return;
            }
            // kCGSessionEventTap = 1. Without a location of its own it goes
            // to the window under the pointer, as a real one does.
            CGEventPost(1, e);
            CFRelease(e);
        }
    }
}

/// What the hardware has sent so far (kCGEventSourceStateHIDSystemState):
/// key downs, presses of the left, right and other buttons, wheel turns.
pub(super) fn inputs() -> Inputs {
    let n = |event: u32| unsafe { CGEventSourceCounterForEventType(1, event) as u64 };
    Inputs { keys: n(10), clicks: n(1) + n(3) + n(25), wheel: n(22) }
}

fn clip(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    [x, y, ((a[0] + a[2]).min(b[0] + b[2]) - x).max(0.0), ((a[1] + a[3]).min(b[1] + b[3]) - y).max(0.0)]
}

unsafe fn frame(el: AXUIElementRef) -> Option<[f64; 4]> {
    unsafe {
        let p = pair_attr(el, "AXPosition", kAXValueTypeCGPoint)?;
        let s = pair_attr(el, "AXSize", kAXValueTypeCGSize)?;
        Some([p.a, p.b, s.a, s.b])
    }
}

unsafe fn children(el: AXUIElementRef) -> Vec<CFType> {
    unsafe {
        let Some(c) = copy_attr(el, "AXChildren").filter(|c| c.instance_of::<CFArray>()) else { return Vec::new() };
        let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(c.as_CFTypeRef() as CFArrayRef);
        arr.iter().map(|c| c.clone()).collect()
    }
}

/// The windows the page may be in, the likeliest first: the focused one can
/// be a small one of its own, such as Chrome's find bar.
unsafe fn windows() -> Vec<CFType> {
    unsafe {
        let Ok(app) = front_app_element() else { return Vec::new() };
        let a = app.as_CFTypeRef() as AXUIElementRef;
        AXUIElementSetMessagingTimeout(a, 0.5);
        let mut out: Vec<CFType> = Vec::new();
        for w in [copy_attr(a, "AXFocusedWindow"), copy_attr(a, "AXMainWindow")].into_iter().flatten() {
            if !out.contains(&w) {
                out.push(w);
            }
        }
        if let Some(l) = copy_attr(a, "AXWindows").filter(|l| l.instance_of::<CFArray>()) {
            let l: CFArray<CFType> = CFArray::wrap_under_get_rule(l.as_CFTypeRef() as CFArrayRef);
            if let Some(w) = l.iter().map(|w| w.clone()).find(|w| string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXSubrole") == "AXStandardWindow")
                && !out.contains(&w)
            {
                out.push(w);
            }
        }
        out
    }
}

struct Found {
    el: CFType,
    rect: [f64; 4],
    web: bool,
    bar: Option<CFType>,
}

/// The main scrolling part of the window in front. A Chromium app that was
/// just started builds what Accessibility sees only when first asked: give
/// it a moment.
unsafe fn main_part(screen: [f64; 4]) -> Option<Found> {
    let t = Instant::now();
    loop {
        if let Some(f) = unsafe { main_in(screen) } {
            return Some(f);
        }
        if t.elapsed() > Duration::from_millis(1200) || !front_pid().is_ok_and(web_engine) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

unsafe fn main_in(screen: [f64; 4]) -> Option<Found> {
    unsafe { windows().into_iter().find_map(|w| part_of(w, screen)) }
}

/// The largest scrolling part of a window that is on screen.
unsafe fn part_of(win: CFType, screen: [f64; 4]) -> Option<Found> {
    unsafe {
        let whole = clip(frame(win.as_CFTypeRef() as AXUIElementRef)?, screen);
        let end = Instant::now() + Duration::from_millis(400);
        let mut best: Option<Found> = None;
        // Level by level: the main area is near the top, lists are deep.
        let mut queue = std::collections::VecDeque::from([(win, whole, None::<CFType>)]);
        let mut budget = 1500;
        while let Some((el, seen, bar)) = queue.pop_front() {
            if budget == 0 || Instant::now() > end {
                break;
            }
            budget -= 1;
            let e = el.as_CFTypeRef() as AXUIElementRef;
            let role = string_attr(e, "AXRole");
            if matches!(role.as_str(), "AXToolbar" | "AXMenuBar" | "AXMenu" | "AXButton" | "AXStaticText" | "AXImage" | "AXRow" | "AXCell") {
                continue;
            }
            let web = role == "AXWebArea";
            let scrolls = role == "AXScrollArea";
            let (mut seen, mut bar) = (seen, bar);
            if web || scrolls {
                let Some(f) = frame(e) else { continue };
                seen = clip(f, seen);
                if scrolls {
                    bar = copy_attr(e, "AXVerticalScrollBar");
                }
                let size = |r: &[f64; 4]| r[2] * r[3];
                // A page inside its scroll area is the same place: the page.
                if best.as_ref().is_none_or(|b| size(&seen) > size(&b.rect) * if web && !b.web { 0.9 } else { 1.0 }) {
                    best = Some(Found { el: el.clone(), rect: seen, web, bar: bar.clone() });
                }
            }
            if web || seen[2] * seen[3] < 6400.0 {
                continue;
            }
            for c in children(e) {
                queue.push_back((c, seen, bar.clone()));
            }
        }
        best
    }
}

unsafe fn number(el: AXUIElementRef) -> Option<f64> {
    unsafe {
        let v = copy_attr(el, "AXValue").filter(|v| v.instance_of::<CFNumber>())?;
        CFNumber::wrap_under_get_rule(v.as_CFTypeRef() as CFNumberRef).to_f64()
    }
}

/// The words of a heading: its title, else the texts inside it.
unsafe fn words(el: AXUIElementRef, depth: usize, out: &mut String) {
    unsafe {
        if depth == 0 {
            let t = string_attr(el, "AXTitle");
            if !t.trim().is_empty() {
                out.push_str(t.trim());
                return;
            }
        }
        if string_attr(el, "AXRole") == "AXStaticText" {
            let t = string_attr(el, "AXValue");
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            out.push_str(t.trim());
            return;
        }
        if depth < 5 && out.len() < 300 {
            for c in children(el).iter().take(20) {
                words(c.as_CFTypeRef() as AXUIElementRef, depth + 1, out);
            }
        }
    }
}

/// The headings of a web area, asked of the browser in one call.
unsafe fn search_headings(web: AXUIElementRef) -> Vec<CFType> {
    use core_foundation::dictionary::CFDictionary;
    unsafe {
        let k = |s: &str| CFString::new(s).as_CFType();
        let q = CFDictionary::from_CFType_pairs(&[
            (k("AXSearchKey"), k("AXHeadingSearchKey")),
            (k("AXDirection"), k("AXDirectionNext")),
            (k("AXResultsLimit"), CFNumber::from(400i32).as_CFType()),
        ]);
        let mut out: CFTypeRef = std::ptr::null();
        let attr = CFString::new("AXUIElementsForSearchPredicate");
        if AXUIElementCopyParameterizedAttributeValue(web, attr.as_concrete_TypeRef(), q.as_CFTypeRef(), &mut out) != kAXErrorSuccess || out.is_null() {
            return Vec::new();
        }
        let got = CFType::wrap_under_create_rule(out);
        if !got.instance_of::<CFArray>() {
            return Vec::new();
        }
        let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(got.as_CFTypeRef() as CFArrayRef);
        arr.iter().map(|c| c.clone()).collect()
    }
}

/// Where the pointer may turn the wheel, as shares of the area: the middle
/// first, then around it within the main column.
const SPOTS: [(f64, f64); 7] = [(0.5, 0.5), (0.5, 0.3), (0.5, 0.7), (0.3, 0.5), (0.7, 0.5), (0.5, 0.15), (0.5, 0.85)];

impl MacDesktop {
    fn screen(&self) -> [f64; 4] {
        let (w, h) = self.points();
        [0.0, 0.0, w, h]
    }

    pub(super) fn nav_area(&mut self) -> Option<Area> {
        let screen = self.screen();
        self.bar = None;
        if let Some(f) = unsafe { main_in(screen) } {
            self.bar = f.bar;
            return Some(Area { rect: f.rect, web: f.web });
        }
        // Chromium shows no page to Accessibility while its find bar has the
        // keyboard, nor right after it was started: the page is what is
        // under the tabs and the address bar.
        if !front_pid().is_ok_and(web_engine) {
            return None;
        }
        let win = unsafe { windows() }.into_iter().find(|w| unsafe { string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXSubrole") } == "AXStandardWindow")?;
        let [x, y, w, h] = clip(unsafe { frame(win.as_CFTypeRef() as AXUIElementRef) }?, screen);
        (h > 300.0).then_some(Area { rect: [x, y + 120.0, w, h - 120.0], web: true })
    }

    pub(super) fn nav_pos(&mut self) -> Option<f64> {
        unsafe { number(self.bar.as_ref()?.as_CFTypeRef() as AXUIElementRef) }
    }

    pub(super) fn nav_set_pos(&mut self, to: f64) -> bool {
        let Some(b) = &self.bar else { return false };
        let b = b.as_CFTypeRef() as AXUIElementRef;
        unsafe {
            let Some(was) = number(b) else { return false };
            let v = CFNumber::from(to);
            if AXUIElementSetAttributeValue(b, CFString::new("AXValue").as_concrete_TypeRef(), v.as_CFTypeRef()) != kAXErrorSuccess {
                return false;
            }
            // Some apps accept the value and stay where they are.
            std::thread::sleep(Duration::from_millis(60));
            number(b).is_some_and(|now| (now - to).abs() < 0.05 || (now - was).abs() > 0.01)
        }
    }

    pub(super) fn nav_wheel(&mut self, area: &Area) -> Option<Box<dyn Wheel>> {
        let [x, y, w, h] = area.rect;
        let mid = Point { x: x + w / 2.0, y: y + h / 2.0 };
        let front = front_pid().ok()?;
        // The wheel goes to whatever is under the pointer. It stays where it
        // is when that is the main column of this area and nothing of
        // another app (Oxidive's own bar too) lies over it there.
        let good = self.pointer().is_some_and(|(px, py)| {
            let inside = px > x + w * 0.2 && px < x + w * 0.85 && py > y + h * 0.1 && py < y + h * 0.9;
            inside && unsafe { pid_at(px, py) } == Some(front)
        });
        if !good {
            // The middle, unless something lies over it: Oxidive's bar dragged
            // there, a floating window. Then the nearest clear place.
            let clear = SPOTS.iter().map(|(fx, fy)| (x + w * fx, y + h * fy)).find(|(px, py)| unsafe { pid_at(*px, *py) } == Some(front));
            let (px, py) = clear.unwrap_or((mid.x, mid.y));
            self.move_to(px as i32, py as i32).ok()?;
        }
        let at = self.pointer().unwrap_or((mid.x, mid.y));
        Some(Box::new(MacWheel { guard: self.guard.clone(), at, screen: self.points() }))
    }

    pub(super) fn nav_headings(&mut self, _name: &str) -> Vec<Part> {
        self.heads.clear();
        let mut out = Vec::new();
        unsafe {
            let Some(f) = main_part(self.screen()) else { return out };
            self.bar = f.bar;
            let e = f.el.as_CFTypeRef() as AXUIElementRef;
            let mut found = if f.web { search_headings(e) } else { Vec::new() };
            // A page just loaded, or an app just started, may still be
            // telling Accessibility what it holds.
            let t = Instant::now();
            while f.web && found.is_empty() && t.elapsed() < Duration::from_millis(500) {
                std::thread::sleep(Duration::from_millis(60));
                found = search_headings(e);
            }
            if found.is_empty() {
                let mut all = Vec::new();
                let mut budget = 4000;
                collect_raw(e, &mut all, &mut budget, Instant::now() + Duration::from_millis(900));
                found = all.into_iter().filter(|c| string_attr(c.as_CFTypeRef() as AXUIElementRef, "AXRole") == "AXHeading").collect();
            }
            let end = Instant::now() + Duration::from_millis(1500);
            for h in found {
                // Half a list could make a repeated title look unique.
                if Instant::now() > end {
                    self.heads.clear();
                    return Vec::new();
                }
                let r = h.as_CFTypeRef() as AXUIElementRef;
                let mut text = String::new();
                words(r, 0, &mut text);
                let Some(at) = frame(r) else { continue };
                if !text.trim().is_empty() {
                    out.push(Part { text, kind: "heading".into(), y: at[1] - f.rect[1] });
                    self.heads.push(h);
                }
            }
        }
        out
    }

    pub(super) fn nav_show(&mut self, i: usize) -> Option<f64> {
        let h = self.heads.get(i)?.clone();
        let e = h.as_CFTypeRef() as AXUIElementRef;
        unsafe {
            if AXUIElementPerformAction(e, CFString::new("AXScrollToVisible").as_concrete_TypeRef()) != kAXErrorSuccess {
                return None;
            }
            // Wait until it stands still: some browsers scroll smoothly.
            let mut last = frame(e)?;
            let t = Instant::now();
            let mut same = 0;
            while same < 3 && t.elapsed() < Duration::from_millis(900) {
                std::thread::sleep(Duration::from_millis(40));
                let now = frame(e)?;
                same = if (now[1] - last[1]).abs() < 1.0 { same + 1 } else { 0 };
                last = now;
            }
            let area = main_part(self.screen())?;
            let y = last[1] - area.rect[1];
            // It said yes and did nothing: not there.
            (y > -20.0 && y < area.rect[3]).then_some(y)
        }
    }
}

unsafe fn pid_at(x: f64, y: f64) -> Option<i32> {
    unsafe {
        let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
        AXUIElementSetMessagingTimeout(sys.as_CFTypeRef() as AXUIElementRef, 0.3);
        let mut hit: AXUIElementRef = std::ptr::null_mut();
        if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
            return None;
        }
        let el = CFType::wrap_under_create_rule(hit as CFTypeRef);
        let mut pid = 0;
        (AXUIElementGetPid(el.as_CFTypeRef() as AXUIElementRef, &mut pid) == kAXErrorSuccess).then_some(pid)
    }
}

/// The counter in Chromium's find bar ("Result 2 of 3", in the browser's
/// own language), which is a small window of its own.
pub(super) fn find_count() -> Option<(u32, u32)> {
    unsafe fn status(el: AXUIElementRef, depth: usize) -> Option<(u32, u32)> {
        unsafe {
            if string_attr(el, "AXSubrole") == "AXApplicationStatus" {
                let t = string_attr(el, "AXTitle");
                let n: Vec<u32> = t.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
                return if let [i, n] = n[..] { Some((i.min(n), i.max(n))) } else { None };
            }
            if depth == 0 {
                return None;
            }
            children(el).iter().find_map(|c| status(c.as_CFTypeRef() as AXUIElementRef, depth - 1))
        }
    }
    if !front_pid().is_ok_and(web_engine) {
        return None;
    }
    unsafe {
        let app = front_app_element().ok()?;
        let l = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXWindows").filter(|l| l.instance_of::<CFArray>())?;
        let l: CFArray<CFType> = CFArray::wrap_under_get_rule(l.as_CFTypeRef() as CFArrayRef);
        l.iter().filter(|w| string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXSubrole") != "AXStandardWindow").find_map(|w| status(w.as_CFTypeRef() as AXUIElementRef, 6))
    }
}

/// Whether Keynote or PowerPoint is showing slides now: then its focused
/// window has no title bar or close button and covers a display, while the
/// editor, full screen too, is an ordinary window. Read through
/// Accessibility, so macOS has nothing to ask the user.
pub(super) fn slideshow(app: &str) -> Option<bool> {
    let a = app.to_lowercase();
    if !a.contains("powerpoint") && !a.starts_with("keynote") {
        return None;
    }
    unsafe {
        let app = front_app_element().ok()?;
        let win = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedWindow")?;
        let w = win.as_CFTypeRef() as AXUIElementRef;
        let role = string_attr(w, "AXSubrole");
        if role.is_empty() || role == "AXStandardWindow" || role == "AXDialog" || copy_attr(w, "AXCloseButton").is_some() {
            return Some(false);
        }
        let f = frame(w)?;
        let mut ids = [0u32; 16];
        let mut n = 0;
        CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n);
        Some(ids[..n as usize].iter().any(|d| {
            let b = CGDisplayBounds(*d);
            let seen = clip(f, [b.at.x, b.at.y, b.size.x, b.size.y]);
            seen[2] >= b.size.x * 0.98 && seen[3] >= b.size.y * 0.9
        }))
    }
}
