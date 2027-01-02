//! The real Mac: ScreenCaptureKit through `xcap`, CGEvent input through
//! `enigo`, and the Accessibility tree. Screen Recording and Accessibility
//! permission come from the app that starts this process.
use accessibility_sys::{
    AXIsProcessTrusted, AXUIElementCopyActionNames, AXUIElementCopyAttributeValue, AXUIElementCopyElementAtPosition, AXUIElementCreateApplication, AXUIElementCreateSystemWide, AXUIElementGetPid, AXUIElementPerformAction, AXUIElementRef, AXUIElementSetAttributeValue,
    AXUIElementSetMessagingTimeout, AXValueGetValue, AXValueRef, kAXErrorSuccess, kAXValueTypeCGPoint, kAXValueTypeCGSize,
};
use anyhow::{Context, Result, anyhow, bail};
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::{CFURL, CFURLRef};
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};

use crate::desktop::Desktop;

mod front;
mod nav;
pub mod read;
mod to_app;
mod view;
use crate::target::Element;
use crate::vision::Frame;

pub struct MacDesktop {
    monitor: xcap::Monitor,
    enigo: Enigo,
    /// The scroll bar of the area found by `scroll_area`, and the headings
    /// found by `headings`.
    bar: Option<CFType>,
    heads: Vec<CFType>,
    guard: Guard,
    /// The field that took the first piece of a long text.
    field: Option<CFType>,
    /// The front window's picture, for `picture_texts`.
    picture: read::Picture,
}

pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn screen_recording_allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

use crate::guard::{Guard, Receiver, To};

impl MacDesktop {
    pub fn open() -> Result<Self> {
        let monitor = xcap::Monitor::all()?.into_iter().find(|m| m.is_primary().unwrap_or(false)).context("no primary monitor")?;
        let enigo = Enigo::new(&Settings::default()).map_err(|e| anyhow!("input: {e}"))?;
        Ok(Self { monitor, enigo, bar: None, heads: Vec::new(), guard: Guard::from_env(), field: None, picture: Default::default() })
    }
}

/// Texts of more pieces than this go straight to their app.
const STRAIGHT: usize = 3;

impl MacDesktop {
    /// The process whose field took the first piece of a text, once the field
    /// shows it. None when it does not show it soon, or the keys were planned
    /// for another process: then the text goes the usual way.
    fn took(&mut self, before: &str, first: &str) -> Option<i32> {
        let pid = self.guard.keys_for.as_ref()?.pid;
        let first = first.trim();
        let t = std::time::Instant::now();
        while !first.is_empty() && t.elapsed() < std::time::Duration::from_millis(250) {
            if front_pid().ok() != Some(pid) {
                return None;
            }
            if self.focused_value().is_some_and(|v| v != before && v.contains(first)) {
                self.field = focused_element();
                return Some(pid);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }

    /// Move the pointer and wait until it has arrived: a click goes where
    /// the pointer is at that moment, and the move lands asynchronously.
    fn move_to(&mut self, x: i32, y: i32) -> Result<()> {
        self.gate(To::Point(x as f64, y as f64))?;
        let (x, y) = if corner_guard_on() {
            let (w, h) = self.points();
            off_corner(x, y, (w as i32, h as i32))
        } else {
            (x, y)
        };
        self.enigo.move_mouse(x, y, Coordinate::Abs).map_err(|e| anyhow!("{e}"))?;
        // The move lands asynchronously, and a click goes where the pointer
        // is at that moment: wait until the pointer has arrived.
        let start = std::time::Instant::now();
        while self.enigo.location().ok() != Some((x, y)) {
            if start.elapsed() > std::time::Duration::from_millis(300) {
                bail!("the pointer did not reach ({x}, {y})");
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Ok(())
    }
}

impl MacDesktop {
    /// A mouse button at the point the pointer is at, after one more look at
    /// what is there: the move took a moment.
    fn button(&mut self, b: Button, d: Direction, x: i32, y: i32) -> Result<()> {
        self.gate_press(x as f64, y as f64)?;
        self.enigo.button(b, d).map_err(|e| anyhow!("{e}"))
    }
}

impl Desktop for MacDesktop {
    fn guard(&mut self) -> Option<&mut Guard> {
        Some(&mut self.guard)
    }

    fn receiver(&mut self, to: To) -> Receiver {
        receiver(to, self.points())
    }

    fn front_window(&mut self) -> Option<[f64; 4]> {
        let w = self.receiver(To::Keys).window;
        windows(front_pid().unwrap_or(-1)).iter().find(|l| w != 0 && l.0 == w).map(|l| l.1.rect)
    }

    fn grab(&mut self) -> Result<Frame> {
        let img = self.monitor.capture_image()?;
        let (w, h) = (img.width() as usize, img.height() as usize);
        Ok(Frame { w, h, data: img.into_raw(), bgra: false })
    }

    fn points(&self) -> (f64, f64) {
        unsafe {
            let d = CGMainDisplayID();
            (CGDisplayPixelsWide(d) as f64, CGDisplayPixelsHigh(d) as f64)
        }
    }

    fn snapshot(&mut self) -> (Vec<Element>, Option<Element>, bool) {
        let Ok(pid) = front_pid() else { return (self.elements(), None, true) };
        unsafe {
            let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            full_tree(pid, app.as_CFTypeRef() as AXUIElementRef);
        }
        let mut s = ax_snapshot(pid);
        // A Chromium or Electron app builds its tree only after being asked
        // (full_tree): the first read can come back nearly empty. Read once
        // more after a short wait (Jarhead trick A, with the fast walk only).
        if walk_mode() != Walk::Old && s.elements.len() < 10 && web_engine(pid) {
            std::thread::sleep(std::time::Duration::from_millis(120));
            s = ax_snapshot(pid);
        }
        (s.elements, s.window, s.truncated)
    }

    fn answer_texts(&mut self) -> Vec<Element> {
        LONGEST.set(crate::desktop::LONG);
        let all = self.window_texts();
        LONGEST.set(80);
        all
    }

    fn elements(&mut self) -> Vec<Element> {
        let mut out = Vec::new();
        unsafe {
            if !AXIsProcessTrusted() {
                return out;
            }
            let Ok(app) = front_app_element() else { return out };
            walk_app(app.as_CFTypeRef() as AXUIElementRef, &mut out);
        }
        out
    }

    fn picture_texts(&mut self, excluded: &[String]) -> Vec<String> {
        let screen = self.points();
        front_pid().ok().and_then(|pid| self.picture.texts(pid, screen, excluded)).unwrap_or_default()
    }

    fn picture_lines(&mut self, picture: &Frame, part: [f64; 4]) -> Vec<([f64; 4], String)> {
        self.line_reader().map(|read| read(picture, part)).unwrap_or_default()
    }

    fn line_reader(&mut self) -> Option<crate::desktop::LineReader> {
        Some(read::reader(self.points().0))
    }

    fn lying_over(&mut self, part: [f64; 4], excluded: &[String]) -> Option<Vec<[f64; 4]>> {
        let pid = front_pid().ok()?;
        let all = windows(pid);
        let page = all.iter().position(|(_, w, _)| w.front && w.layer == 0 && w.rect[2] > 80.0 && w.rect[3] > 80.0)?;
        let over: Vec<_> = all[..page].iter().filter(|(_, w, _)| !w.front && w.rect[0] < part[0] + part[2] && part[0] < w.rect[0] + w.rect[2] && w.rect[1] < part[1] + part[3] && part[1] < w.rect[1] + w.rect[3]).collect();
        if over.iter().any(|(_, w, _)| crate::safety::is_excluded(&w.owner, excluded)) {
            return None;
        }
        Some(over.into_iter().map(|(_, w, _)| w.rect).collect())
    }

    fn eyes(&mut self, excluded: Vec<String>) -> Option<crate::flash::Eyes> {
        Some(Box::new(move || {
            let app = unsafe { CFType::wrap_under_create_rule(AXUIElementCreateApplication(front_pid().ok()?) as CFTypeRef) };
            let name = unsafe { string_attr(app.as_CFTypeRef() as AXUIElementRef, "AXTitle") };
            if crate::safety::is_excluded(&name, &excluded) {
                return None;
            }
            let monitor = xcap::Monitor::all().ok()?.into_iter().find(|m| m.is_primary().unwrap_or(false))?;
            let img = monitor.capture_image().ok()?;
            let (w, h) = (img.width() as usize, img.height() as usize);
            Some(Frame { w, h, data: img.into_raw(), bgra: false })
        }))
    }

    fn watcher(&mut self, excluded: Vec<String>) -> Option<crate::watch::Reader> {
        let screen = self.points();
        let mut picture = read::Picture::default();
        Some(Box::new(move || {
            let pid = front_pid().ok()?;
            let app = unsafe { CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef) };
            let name = unsafe { string_attr(app.as_CFTypeRef() as AXUIElementRef, "AXTitle") };
            if crate::safety::is_excluded(&name, &excluded) {
                return None;
            }
            let elements = ax_snapshot(pid).elements;
            let mut texts = crate::watch::texts(&elements, screen);
            if crate::watch::poor(&elements) {
                texts.extend(picture.texts(pid, screen, &excluded).unwrap_or_default().into_iter().map(|t| (t, true)));
            }
            Some(texts)
        }))
    }

    fn window_elements(&mut self) -> Vec<Element> {
        let mut out = Vec::new();
        unsafe {
            if !AXIsProcessTrusted() {
                return out;
            }
            let Ok(app) = front_app_element() else { return out };
            let app = app.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(app, 0.25);
            let Some(w) = copy_attr(app, "AXFocusedWindow").or_else(|| copy_attr(app, "AXMainWindow")) else { return out };
            let mut budget = 1500usize;
            collect(w.as_CFTypeRef() as AXUIElementRef, &mut out, &mut budget, std::time::Instant::now() + std::time::Duration::from_millis(200));
        }
        crate::target::drop_slivers(&mut out);
        out
    }

    fn element_at(&mut self, x: f64, y: f64) -> Option<Element> {
        unsafe {
            if !AXIsProcessTrusted() {
                return None;
            }
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut out: AXUIElementRef = std::ptr::null_mut();
            let err = AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut out);
            if err != kAXErrorSuccess || out.is_null() {
                return None;
            }
            let el = CFType::wrap_under_create_rule(out as CFTypeRef);
            if is_own(el.as_CFTypeRef() as AXUIElementRef) {
                return None;
            }
            Some(describe(el.as_CFTypeRef() as AXUIElementRef))
        }
    }

    fn owner_at(&mut self, x: f64, y: f64) -> Option<String> {
        unsafe {
            if !AXIsProcessTrusted() {
                return None;
            }
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return None;
            }
            let h = CFType::wrap_under_create_rule(hit as CFTypeRef);
            let mut pid = 0;
            if AXUIElementGetPid(h.as_CFTypeRef() as AXUIElementRef, &mut pid) != kAXErrorSuccess || pid <= 0 {
                return None;
            }
            let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let t = string_attr(app.as_CFTypeRef() as AXUIElementRef, "AXTitle");
            if !t.is_empty() {
                return Some(t);
            }
            // Background helpers often have no title: their process name.
            let out = std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output().ok()?;
            let comm = String::from_utf8_lossy(&out.stdout).trim().to_string();
            comm.rsplit('/').next().map(str::to_string).filter(|c| !c.is_empty())
        }
    }

    fn hit_ok(&mut self, x: f64, y: f64, el: &Element) -> Option<bool> {
        unsafe {
            if !AXIsProcessTrusted() {
                return None;
            }
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return None;
            }
            let h = CFType::wrap_under_create_rule(hit as CFTypeRef);
            if is_own(h.as_CFTypeRef() as AXUIElementRef) {
                return None;
            }
            let mut pid = 0;
            AXUIElementGetPid(h.as_CFTypeRef() as AXUIElementRef, &mut pid);
            if front_pid().is_ok_and(|f| f != pid) {
                return Some(false);
            }
            Some(crate::target::hit_matches(&describe(h.as_CFTypeRef() as AXUIElementRef), el))
        }
    }

    fn bring_into_view(&mut self, el: &Element) -> crate::desktop::View {
        unsafe {
            if !AXIsProcessTrusted() {
                return crate::desktop::View::Seen;
            }
            let Ok(app) = front_app_element() else { return crate::desktop::View::Seen };
            let app = app.as_CFTypeRef() as AXUIElementRef;
            let Some(w) = copy_attr(app, "AXFocusedWindow").or_else(|| copy_attr(app, "AXMainWindow")) else { return crate::desktop::View::Seen };
            view::bring(&w, el, |x, y| self.gate(To::Point(x, y)).is_ok())
        }
    }

    fn select_field(&mut self) -> Result<bool> {
        self.gate(To::Keys)?;
        unsafe {
            let Ok(app) = front_app_element() else { return Ok(false) };
            let Some(f) = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement") else { return Ok(false) };
            Ok(view::select_all(f.as_CFTypeRef() as AXUIElementRef))
        }
    }

    fn elements_near(&mut self, x: f64, y: f64) -> Vec<Element> {
        let mut out = Vec::new();
        unsafe {
            if !AXIsProcessTrusted() {
                return out;
            }
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            let err = AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit);
            let mut pid = 0;
            if err == kAXErrorSuccess && !hit.is_null() {
                let hit = CFType::wrap_under_create_rule(hit as CFTypeRef);
                if !is_own(hit.as_CFTypeRef() as AXUIElementRef) {
                    AXUIElementGetPid(hit.as_CFTypeRef() as AXUIElementRef, &mut pid);
                }
            }
            if pid > 0 {
                let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
                walk_app(app.as_CFTypeRef() as AXUIElementRef, &mut out);
            }
            // The model aims badly: the point may land outside the app it
            // means, so the frontmost app is always searched too.
            if let Ok(front) = front_app_element() {
                let mut front_pid = 0;
                AXUIElementGetPid(front.as_CFTypeRef() as AXUIElementRef, &mut front_pid);
                if front_pid != pid {
                    walk_app(front.as_CFTypeRef() as AXUIElementRef, &mut out);
                }
            }
        }
        out
    }

    fn focused(&mut self) -> Option<Element> {
        unsafe {
            if !AXIsProcessTrusted() {
                return None;
            }
            let app = front_app_element().ok()?;
            let el = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement")?;
            Some(describe(el.as_CFTypeRef() as AXUIElementRef))
        }
    }

    fn around(&mut self, x: f64, y: f64) -> Vec<Element> {
        unsafe {
            if !AXIsProcessTrusted() {
                return Vec::new();
            }
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut out: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut out) != kAXErrorSuccess || out.is_null() {
                return Vec::new();
            }
            with_parents(CFType::wrap_under_create_rule(out as CFTypeRef))
        }
    }

    fn around_focus(&mut self) -> Vec<Element> {
        unsafe {
            if !AXIsProcessTrusted() {
                return Vec::new();
            }
            let Ok(app) = front_app_element() else { return Vec::new() };
            let Some(e) = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement") else { return Vec::new() };
            // The page itself or a drawing on it holds no such box: a game's
            // keys go there, many a second.
            if matches!(string_attr(e.as_CFTypeRef() as AXUIElementRef, "AXRole").as_str(), "AXWebArea" | "AXCanvas" | "AXImage" | "AXWindow") {
                return Vec::new();
            }
            with_parents(e)
        }
    }

    fn return_buttons(&mut self) -> Vec<Element> {
        let mut out = Vec::new();
        unsafe {
            let Ok(app) = front_app_element() else { return out };
            let app = app.as_CFTypeRef() as AXUIElementRef;
            let focused = copy_attr(app, "AXFocusedUIElement");
            if focused.as_ref().is_some_and(|f| string_attr(f.as_CFTypeRef() as AXUIElementRef, "AXSubrole") == "AXSearchField") {
                return out;
            }
            // The sheet or window around the focus, and its default button.
            let top = focused.as_ref().and_then(|f| copy_attr(f.as_CFTypeRef() as AXUIElementRef, "AXTopLevelUIElement"));
            for w in [top, copy_attr(app, "AXFocusedWindow")].into_iter().flatten() {
                if let Some(b) = copy_attr(w.as_CFTypeRef() as AXUIElementRef, "AXDefaultButton") {
                    out.push(describe(b.as_CFTypeRef() as AXUIElementRef));
                    return out;
                }
            }
            // A web page has no default button to read: take the buttons of
            // the smallest part of the page that holds both the field and one.
            let Some(field) = focused.filter(|f| matches!(string_attr(f.as_CFTypeRef() as AXUIElementRef, "AXRole").as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXCheckBox" | "AXRadioButton")) else { return out };
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(150);
            let (mut chain, mut at, mut web) = (Vec::new(), field, false);
            while chain.len() < 40 && !web {
                let Some(p) = copy_attr(at.as_CFTypeRef() as AXUIElementRef, "AXParent") else { break };
                web = string_attr(p.as_CFTypeRef() as AXUIElementRef, "AXRole") == "AXWebArea";
                chain.push(p.clone());
                at = p;
            }
            if !web {
                return out;
            }
            for part in chain {
                let mut found = Vec::new();
                let mut budget = 400;
                collect_multi(part.as_CFTypeRef() as AXUIElementRef, &mut found, &mut budget, deadline, true);
                out.extend(found.into_iter().filter(|e| e.role == "AXButton" && !e.name.trim().is_empty()));
                if !out.is_empty() || std::time::Instant::now() > deadline {
                    break;
                }
            }
        }
        out
    }

    fn field_left(&mut self) -> bool {
        let Some(was) = &self.field else { return false };
        // No answer, or the entry of a list that opened under the field:
        // the keys still go where they went.
        let Some(now) = focused_element().filter(|n| n != was) else { return false };
        let place = |e: &CFType| unsafe {
            let e = e.as_CFTypeRef() as AXUIElementRef;
            (string_attr(e, "AXRole"), pair_attr(e, "AXPosition", kAXValueTypeCGPoint).map(|p| (p.a, p.b)))
        };
        other_field(&place(was), &place(&now))
    }

    fn focused_value(&mut self) -> Option<String> {
        unsafe {
            let app = front_app_element().ok()?;
            let el = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement")?;
            let el = el.as_CFTypeRef() as AXUIElementRef;
            if string_attr(el, "AXRole") == "AXSecureTextField" || string_attr(el, "AXSubrole") == "AXSecureTextField" {
                return None;
            }
            Some(view::whole_value(el))
        }
    }

    fn front_app(&mut self) -> Option<String> {
        unsafe {
            let app = front_app_element().ok()?;
            let t = string_attr(app.as_CFTypeRef() as AXUIElementRef, "AXTitle");
            (!t.is_empty()).then_some(t)
        }
    }

    fn click(&mut self, x: i32, y: i32) -> Result<()> {
        self.move_to(x, y)?;
        self.button(Button::Left, Direction::Click, x, y)
    }


    fn click_with(&mut self, x: i32, y: i32, right: bool, count: u32) -> Result<()> {
        self.move_to(x, y)?;
        let b = if right { Button::Right } else { Button::Left };
        for _ in 0..count.max(1) {
            // enigo counts presses inside the system double-click interval,
            // so the app sees a real double click.
            self.button(b, Direction::Click, x, y)?;
        }
        Ok(())
    }

    fn click_full(&mut self, x: i32, y: i32, button: &str, count: u32, mods: &[String]) -> Result<()> {
        self.move_to(x, y)?;
        // Browsers take a middle click on a link only once the pointer has
        // hovered it for a moment.
        std::thread::sleep(std::time::Duration::from_millis(if button == "middle" { 120 } else { 30 }));
        let keys: Vec<Key> = mods
            .iter()
            .filter_map(|m| match m.trim().to_lowercase().as_str() {
                "cmd" | "command" | "meta" => Some(Key::Meta),
                "shift" => Some(Key::Shift),
                "option" | "alt" | "opt" => Some(Key::Alt),
                "ctrl" | "control" => Some(Key::Control),
                _ => None,
            })
            .collect();
        self.gate(To::Point(x as f64, y as f64))?;
        for k in &keys {
            self.enigo.key(*k, Direction::Press).map_err(|e| anyhow!("{e}"))?;
        }
        let b = match button {
            "right" => Button::Right,
            "middle" => Button::Middle,
            _ => Button::Left,
        };
        let mut r = Ok(());
        for _ in 0..count.max(1) {
            if let Err(e) = self.button(b, Direction::Click, x, y) {
                r = Err(e);
                break;
            }
        }
        // Always let go of the modifiers, even after a failed click.
        for k in keys.iter().rev() {
            let _ = self.enigo.key(*k, Direction::Release);
        }
        r
    }

    fn clipboard(&mut self) -> Option<String> {
        let out = std::process::Command::new("pbpaste").output().ok()?;
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    }

    fn set_clipboard(&mut self, text: &str) -> Result<()> {
        use std::io::Write as _;
        let mut c = std::process::Command::new("pbcopy").stdin(std::process::Stdio::piped()).spawn()?;
        c.stdin.as_mut().context("pbcopy")?.write_all(text.as_bytes())?;
        c.wait()?;
        Ok(())
    }

    fn save_screenshot(&mut self, what: &str, to: &str) -> Result<String> {
        let mut args: Vec<String> = vec!["-x".into()];
        if what == "window" {
            let app = self.front_app().unwrap_or_default();
            if let Some(r) = self.app_windows(&app).first() {
                args.push("-R".into());
                args.push(format!("{},{},{},{}", r[0].round(), r[1].round(), r[2].round(), r[3].round()));
            }
        }
        let place = if to == "clipboard" {
            args.push("-c".into());
            "the clipboard".to_string()
        } else {
            let home = std::env::var("HOME").unwrap_or_default();
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let path = format!("{home}/Desktop/Oxidive screenshot {stamp}.png");
            args.push(path.clone());
            path
        };
        let ok = std::process::Command::new("screencapture").args(&args).status()?.success();
        if !ok {
            bail!("the screenshot could not be taken");
        }
        Ok(place)
    }

    fn place_window(&mut self, app: &str, place: &str) -> Result<String> {
        self.gate_open(app)?;
        let (w, h) = self.points();
        // The menu bar takes the top 25 points.
        let (top, hh) = (25.0, h - 25.0);
        let frame = match place {
            "left" => Some((0.0, top, w / 2.0, hh)),
            "right" => Some((w / 2.0, top, w / 2.0, hh)),
            "full" => Some((0.0, top, w, hh)),
            "center" => Some((w * 0.15, top + hh * 0.1, w * 0.7, hh * 0.8)),
            _ => None,
        };
        let app = app.replace('"', "");
        let mut script = format!("tell application \"{app}\" to activate\n");
        if let Some((x, y, fw, fh)) = frame {
            script.push_str(&format!(
                "tell application \"System Events\" to tell process \"{app}\"\nset position of window 1 to {{{}, {}}}\nset size of window 1 to {{{}, {}}}\nend tell",
                x.round(), y.round(), fw.round(), fh.round()
            ));
        }
        // An app in a menu or a modal loop does not answer Apple events, and
        // osascript then waits forever (a task once hung here for minutes):
        // give it 4 s, then stop it.
        let mut child = std::process::Command::new("osascript").arg("-e").arg(&script).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::piped()).spawn()?;
        let t = std::time::Instant::now();
        let status = loop {
            if let Some(st) = child.try_wait()? {
                break st;
            }
            if t.elapsed() > std::time::Duration::from_secs(4) {
                let _ = child.kill();
                let _ = child.wait();
                bail!("{app} did not answer (a menu or dialog may be open in it): press escape first");
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        if !status.success() {
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                use std::io::Read;
                let _ = e.read_to_string(&mut err);
            }
            bail!("could not place {app}'s window: {}", err.trim());
        }
        Ok(match frame {
            Some((x, y, fw, fh)) => format!("{place}: {x:.0},{y:.0} {fw:.0}x{fh:.0}"),
            None => "in front".into(),
        })
    }

    fn hover(&mut self, x: i32, y: i32) -> Result<()> {
        self.move_to(x, y)
    }

    fn scroll_x(&mut self, x: i32, y: i32, dx: i32) -> Result<()> {
        self.move_to(x, y)?;
        self.gate(To::Point(x as f64, y as f64))?;
        self.enigo.scroll(dx, Axis::Horizontal).map_err(|e| anyhow!("{e}"))
    }

    fn button_down(&mut self) -> Option<bool> {
        // kCGEventSourceStateCombinedSessionState = 0, kCGMouseButtonLeft = 0.
        Some(unsafe { CGEventSourceButtonState(0, 0) })
    }

    fn mouse_button(&mut self, x: i32, y: i32, down: bool) -> Result<()> {
        if down {
            self.move_to(x, y)?;
            self.button(Button::Left, Direction::Press, x, y)
        } else {
            // Move while pressed in steps, so apps see a drag, then release.
            if let Some((cx, cy)) = self.cursor() {
                for i in 1..=10 {
                    let _ = self.enigo.move_mouse(cx + (x - cx) * i / 10, cy + (y - cy) * i / 10, Coordinate::Abs);
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
            }
            self.enigo.button(Button::Left, Direction::Release).map_err(|e| anyhow!("{e}"))
        }
    }

    fn drag(&mut self, from: (i32, i32), to: (i32, i32)) -> Result<()> {
        self.move_to(from.0, from.1)?;
        self.button(Button::Left, Direction::Press, from.0, from.1)?;
        // Apps start a drag only after the pointer moves a little while
        // pressed; move in steps so drop targets see the pointer arrive.
        std::thread::sleep(std::time::Duration::from_millis(60));
        let steps = 12;
        for i in 1..=steps {
            let x = from.0 + (to.0 - from.0) * i / steps;
            let y = from.1 + (to.1 - from.1) * i / steps;
            let _ = self.enigo.move_mouse(x, y, Coordinate::Abs);
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
        self.enigo.button(Button::Left, Direction::Release).map_err(|e| anyhow!("{e}"))?;
        Ok(())
    }

    fn type_text(&mut self, text: &str) -> Result<()> {
        // A few words at a time, with a look before each: a dialog that opens
        // in the middle of a long text gets none of the rest.
        self.gate_text()?;
        let pieces = crate::desktop::pieces(text);
        // A long text goes to its app alone once the first piece is seen
        // there: by then the keys and clicks before it have arrived, too.
        let mut own = None;
        self.field = None;
        let before = if pieces.len() > STRAIGHT { self.focused_value() } else { None };
        for (i, part) in pieces.into_iter().enumerate() {
            self.next_piece()?;
            if i == 1
                && let Some(before) = &before
            {
                own = self.took(before, &text[..part.as_ptr() as usize - text.as_ptr() as usize]);
                self.next_piece()?;
            }
            if let Some(pid) = own {
                if !to_app::text(pid, part) {
                    bail!("the rest of the text could not be sent");
                }
                self.sent_text(part);
                continue;
            }
            // enigo types an invisible U+200B before a line end or tab that
            // a text begins with: press those as keys.
            let rest = part.trim_start_matches(['\n', '\t']);
            for c in part[..part.len() - rest.len()].chars() {
                self.press_combo(if c == '\n' { "return" } else { "tab" }, Press::Click)?;
            }
            if !rest.is_empty() {
                self.enigo.text(rest).map_err(|e| anyhow!("{e}"))?;
            }
            self.sent_text(part);
        }
        if own.is_some() {
            let (held, stop) = (before.map_or(0, |b| b.chars().count()), self.guard.stop.clone());
            crate::desktop::taken_in(held, text, || self.focused_value(), || stop.as_ref().is_some_and(|s| s.load(std::sync::atomic::Ordering::Relaxed)));
            self.next_piece()?;
        }
        Ok(())
    }

    fn key(&mut self, combo: &str) -> Result<()> {
        self.press_combo(combo, Press::Click)
    }

    fn key_hold(&mut self, combo: &str, ms: u64) -> Result<()> {
        self.press_combo(combo, Press::Hold(ms.min(5000)))
    }

    fn key_down(&mut self, key: &str) -> Result<()> {
        self.press_combo(key, Press::Down)
    }

    fn key_up(&mut self, key: &str) -> Result<()> {
        self.press_combo(key, Press::Up)
    }

    fn grab_region(&mut self, x: f64, y: f64, w: f64, h: f64) -> Result<Frame> {
        let (pw, ph) = self.points();
        let (x0, y0) = (x.clamp(0.0, pw - 1.0), y.clamp(0.0, ph - 1.0));
        let (w, h) = (w.min(pw - x0).max(1.0), h.min(ph - y0).max(1.0));
        let img = self.monitor.capture_region(x0 as u32, y0 as u32, w as u32, h as u32)?;
        let (iw, ih) = (img.width() as usize, img.height() as usize);
        Ok(Frame { w: iw, h: ih, data: img.into_raw(), bgra: false })
    }


    fn cursor(&mut self) -> Option<(i32, i32)> {
        self.enigo.location().ok()
    }

    fn pointer(&mut self) -> Option<(f64, f64)> {
        // The real pointer, in the same top-left points as Accessibility.
        #[repr(C)]
        struct Pt {
            x: f64,
            y: f64,
        }
        unsafe extern "C" {
            fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
            fn CGEventGetLocation(event: *mut std::ffi::c_void) -> Pt;
            fn CFRelease(cf: *const std::ffi::c_void);
        }
        unsafe {
            let e = CGEventCreate(std::ptr::null());
            if e.is_null() {
                return None;
            }
            let p = CGEventGetLocation(e);
            CFRelease(e);
            Some((p.x, p.y))
        }
    }

    fn set_value(&mut self, x: f64, y: f64, value: f64) -> Result<Option<f64>> {
        self.gate_press(x, y)?;
        unsafe {
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return Ok(None);
            }
            let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
            if is_own(el.as_CFTypeRef() as AXUIElementRef) {
                return Ok(None);
            }
            // The knob is a child of the slider: walk up to the slider.
            for _ in 0..4 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                let role = string_attr(e, "AXRole");
                if matches!(role.as_str(), "AXSlider" | "AXScrollBar" | "AXIncrementor" | "AXLevelIndicator") {
                    let n = core_foundation::number::CFNumber::from(value);
                    if AXUIElementSetAttributeValue(e, CFString::new("AXValue").as_concrete_TypeRef(), n.as_CFTypeRef()) != kAXErrorSuccess {
                        return Ok(None);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(30));
                    let now = any_value(e).parse::<f64>().ok();
                    return Ok(now.or(Some(value)));
                }
                let Some(parent) = copy_attr(e, "AXParent") else { return Ok(None) };
                el = parent;
            }
            Ok(None)
        }
    }

    fn text_at(&mut self, x: f64, y: f64) -> Option<String> {
        unsafe {
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return None;
            }
            let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
            // The text may sit on the element or on its container.
            for _ in 0..3 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                let role = string_attr(e, "AXRole");
                if role == "AXSecureTextField" || string_attr(e, "AXSubrole") == "AXSecureTextField" {
                    return None;
                }
                for attr in ["AXValue", "AXTitle", "AXDescription"] {
                    let t = if attr == "AXValue" { any_value(e) } else { string_attr(e, attr) };
                    if t.trim().chars().count() > 1 {
                        return Some(t);
                    }
                }
                let Some(parent) = copy_attr(e, "AXParent") else { return None };
                el = parent;
            }
            None
        }
    }

    fn raise_front_window(&mut self) -> bool {
        if self.gate(To::Keys).is_err() {
            return false;
        }
        unsafe {
            let Ok(app) = front_app_element() else { return false };
            let appr = app.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(appr, 1.0);
            let Some(wins) = copy_attr(appr, "AXWindows").filter(|w| w.instance_of::<CFArray>()) else { return false };
            let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(wins.as_CFTypeRef() as CFArrayRef);
            // The first real window (not a panel such as an Open dialog).
            let Some(w) = arr.iter().find(|w| string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXSubrole") == "AXStandardWindow").map(|w| w.clone()) else { return false };
            let wr = w.as_CFTypeRef() as AXUIElementRef;
            let yes = core_foundation::boolean::CFBoolean::true_value();
            AXUIElementPerformAction(wr, CFString::new("AXRaise").as_concrete_TypeRef());
            AXUIElementSetAttributeValue(wr, CFString::new("AXMain").as_concrete_TypeRef(), yes.as_CFTypeRef());
            AXUIElementSetAttributeValue(wr, CFString::new("AXFocused").as_concrete_TypeRef(), yes.as_CFTypeRef());
            true
        }
    }

    fn user_key_idle(&mut self) -> Option<f64> {
        unsafe extern "C" {
            fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
        }
        // kCGEventSourceStateHIDSystemState = 1, kCGEventKeyDown = 10.
        let s = unsafe { CGEventSourceSecondsSinceLastEventType(1, 10) };
        s.is_finite().then_some(s)
    }

    fn mouse_idle(&mut self) -> Option<f64> {
        unsafe extern "C" {
            fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
        }
        // kCGEventMouseMoved = 5, kCGEventLeftMouseDragged = 6.
        let s = unsafe { CGEventSourceSecondsSinceLastEventType(1, 5).min(CGEventSourceSecondsSinceLastEventType(1, 6)) };
        s.is_finite().then_some(s)
    }

    fn focus_page(&mut self) -> bool {
        if self.gate(To::Keys).is_err() {
            return false;
        }
        unsafe {
            let Ok(app) = front_app_element() else { return false };
            let appr = app.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(appr, 1.0);
            let Some(win) = copy_attr(appr, "AXFocusedWindow") else { return false };
            let mut all = Vec::new();
            let mut budget = 400;
            collect_raw(win.as_CFTypeRef() as AXUIElementRef, &mut all, &mut budget, std::time::Instant::now() + std::time::Duration::from_millis(600));
            let Some(web) = all.iter().find(|e| string_attr(e.as_CFTypeRef() as AXUIElementRef, "AXRole") == "AXWebArea") else { return false };
            let yes = core_foundation::boolean::CFBoolean::true_value();
            AXUIElementSetAttributeValue(web.as_CFTypeRef() as AXUIElementRef, CFString::new("AXFocused").as_concrete_TypeRef(), yes.as_CFTypeRef()) == kAXErrorSuccess
        }
    }

    fn draw_path(&mut self, pts: &[(i32, i32)]) -> Result<()> {
        let Some(&(x0, y0)) = pts.first() else { return Ok(()) };
        self.move_to(x0, y0)?;
        self.button(Button::Left, Direction::Press, x0, y0)?;
        std::thread::sleep(std::time::Duration::from_millis(40));
        // Each segment in small steps, so canvases see a smooth line.
        let mut at = (x0, y0);
        let mut ok = Ok(());
        for &(x, y) in &pts[1..] {
            ok = self.gate(To::Point(x as f64, y as f64));
            if ok.is_err() {
                break;
            }
            let n = (((x - at.0).abs().max((y - at.1).abs())) / 6).clamp(1, 60);
            for i in 1..=n {
                let _ = self.enigo.move_mouse(at.0 + (x - at.0) * i / n, at.1 + (y - at.1) * i / n, Coordinate::Abs);
                std::thread::sleep(std::time::Duration::from_millis(6));
            }
            at = (x, y);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        self.enigo.button(Button::Left, Direction::Release).map_err(|e| anyhow!("{e}"))?;
        ok
    }

    fn choose_menu(&mut self, path: &[String]) -> Result<std::result::Result<(), Vec<String>>> {
        self.gate(To::Keys)?;
        unsafe {
            let app = front_app_element()?;
            let appr = app.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(appr, 2.0);
            let Some(bar) = copy_attr(appr, "AXMenuBar") else { return Ok(Err(vec![])) };
            let norm = |t: &str| t.to_lowercase().replace('…', "").replace("...", "").trim().to_string();
            let mut level = bar;
            for (i, want) in path.iter().enumerate() {
                // A menu bar item's children are one AXMenu; a menu's are items.
                let mut items: Vec<CFType> = Vec::new();
                let kids = |e: AXUIElementRef| -> Vec<CFType> {
                    copy_attr(e, "AXChildren")
                        .filter(|c| c.instance_of::<CFArray>())
                        .map(|c| CFArray::<CFType>::wrap_under_get_rule(c.as_CFTypeRef() as CFArrayRef).iter().map(|x| x.clone()).collect())
                        .unwrap_or_default()
                };
                for k in kids(level.as_CFTypeRef() as AXUIElementRef) {
                    if string_attr(k.as_CFTypeRef() as AXUIElementRef, "AXRole") == "AXMenu" {
                        items.extend(kids(k.as_CFTypeRef() as AXUIElementRef));
                    } else {
                        items.push(k);
                    }
                }
                let names: Vec<String> = items.iter().map(|k| string_attr(k.as_CFTypeRef() as AXUIElementRef, "AXTitle")).filter(|t| !t.is_empty()).collect();
                let w = norm(want);
                let hit = items.iter().find(|k| norm(&string_attr(k.as_CFTypeRef() as AXUIElementRef, "AXTitle")) == w)
                    .or_else(|| items.iter().find(|k| norm(&string_attr(k.as_CFTypeRef() as AXUIElementRef, "AXTitle")).starts_with(&w)));
                let Some(hit) = hit.cloned() else { return Ok(Err(names)) };
                if i + 1 == path.len() {
                    AXUIElementPerformAction(hit.as_CFTypeRef() as AXUIElementRef, CFString::new("AXPress").as_concrete_TypeRef());
                    return Ok(Ok(()));
                }
                level = hit;
            }
            Ok(Err(vec![]))
        }
    }

    fn ax_press(&mut self, x: f64, y: f64) -> Result<bool> {
        self.gate_press(x, y)?;
        unsafe {
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return Ok(false);
            }
            let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
            if is_own(el.as_CFTypeRef() as AXUIElementRef) {
                return Ok(false);
            }
            // The label under the point is often text inside a button, cell
            // or row: walk up to the first element that can be pressed or selected.
            for _ in 0..6 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                let role = string_attr(e, "AXRole");
                if role == "AXSecureTextField" || role == "AXWindow" || role == "AXApplication" {
                    return Ok(false);
                }
                if has_action(e, "AXPress") {
                    let size = pair_attr(e, "AXSize", kAXValueTypeCGSize).unwrap_or_default();
                    if place_matters(&role, (size.a, size.b)) {
                        return Ok(false);
                    }
                    return Ok(AXUIElementPerformAction(e, CFString::new("AXPress").as_concrete_TypeRef()) == kAXErrorSuccess);
                }
                if role == "AXRow" {
                    let yes = core_foundation::boolean::CFBoolean::true_value();
                    return Ok(AXUIElementSetAttributeValue(e, CFString::new("AXSelected").as_concrete_TypeRef(), yes.as_CFTypeRef()) == kAXErrorSuccess);
                }
                let Some(parent) = copy_attr(e, "AXParent") else { return Ok(false) };
                el = parent;
            }
            Ok(false)
        }
    }

    fn scrolls_at(&mut self, x: f64, y: f64) -> bool {
        unsafe {
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return false;
            }
            let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
            for _ in 0..24 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                if matches!(string_attr(e, "AXRole").as_str(), "AXScrollArea" | "AXWebArea" | "AXTable" | "AXOutline" | "AXList" | "AXBrowser" | "AXTextArea") {
                    return true;
                }
                let Some(parent) = copy_attr(e, "AXParent") else { return false };
                el = parent;
            }
            false
        }
    }

    fn dialog_text(&mut self) -> Vec<String> {
        let Some([x, y, w, h]) = self.front_window() else { return Vec::new() };
        unsafe {
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, (x + w / 2.0) as f32, (y + h / 2.0) as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return Vec::new();
            }
            let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
            if is_own(el.as_CFTypeRef() as AXUIElementRef) {
                return Vec::new();
            }
            for _ in 0..40 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                let role = string_attr(e, "AXRole");
                if role == "AXSheet" || matches!(string_attr(e, "AXSubrole").as_str(), "AXApplicationDialog" | "AXApplicationAlertDialog") {
                    let mut out = Vec::new();
                    texts_in(e, &mut out, &mut 4000, std::time::Instant::now() + std::time::Duration::from_millis(400));
                    return out;
                }
                if matches!(role.as_str(), "AXWebArea" | "AXWindow" | "AXApplication") {
                    break;
                }
                let Some(parent) = copy_attr(e, "AXParent") else { break };
                el = parent;
            }
            Vec::new()
        }
    }

    fn field_at(&mut self, x: f64, y: f64) -> Option<Element> {
        unsafe {
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return None;
            }
            let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
            if is_own(el.as_CFTypeRef() as AXUIElementRef) {
                return None;
            }
            // The text inside a field is an element of its own.
            for _ in 0..4 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                let role = string_attr(e, "AXRole");
                if role == "AXSecureTextField" || string_attr(e, "AXSubrole") == "AXSecureTextField" {
                    return None;
                }
                if matches!(role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" | "AXPopUpButton") {
                    return Some(Element { value: any_value(e), ..describe(e) });
                }
                el = copy_attr(e, "AXParent")?;
            }
            None
        }
    }

    fn focus_field(&mut self, x: f64, y: f64) -> Result<bool> {
        self.gate(To::Point(x, y))?;
        unsafe {
            let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
            let mut hit: AXUIElementRef = std::ptr::null_mut();
            if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
                return Ok(false);
            }
            let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
            if is_own(el.as_CFTypeRef() as AXUIElementRef) {
                return Ok(false);
            }
            for _ in 0..4 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                let role = string_attr(e, "AXRole");
                if role == "AXSecureTextField" || role == "AXWindow" || role == "AXWebArea" {
                    return Ok(false);
                }
                if role.contains("Text") || role == "AXComboBox" || role == "AXSearchField" {
                    let yes = core_foundation::boolean::CFBoolean::true_value();
                    return Ok(AXUIElementSetAttributeValue(e, CFString::new("AXFocused").as_concrete_TypeRef(), yes.as_CFTypeRef()) == kAXErrorSuccess);
                }
                let Some(parent) = copy_attr(e, "AXParent") else { return Ok(false) };
                el = parent;
            }
            Ok(false)
        }
    }

    fn ax_insert(&mut self, text: &str) -> Result<bool> {
        self.gate_text()?;
        unsafe {
            let Ok(app) = front_app_element() else { return Ok(false) };
            let Some(f) = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement") else { return Ok(false) };
            let f = f.as_CFTypeRef() as AXUIElementRef;
            let role = string_attr(f, "AXRole");
            if role == "AXSecureTextField" {
                return Ok(false);
            }
            // Only real text elements: setting text on a scroll area or a
            // canvas (Freeform's board with a new text box) reports success
            // and shows nothing. Keystrokes reach the box instead.
            if !(role.contains("Text") || role == "AXComboBox") {
                return Ok(false);
            }
            // A search field filters on key events: a value set through
            // Accessibility shows the text but searches nothing (seen in
            // Shortcuts' action library). Type real keys there.
            if string_attr(f, "AXRole") == "AXSearchField" || string_attr(f, "AXSubrole") == "AXSearchField" {
                return Ok(false);
            }
            let v = CFString::new(text);
            Ok(AXUIElementSetAttributeValue(f, CFString::new("AXSelectedText").as_concrete_TypeRef(), v.as_CFTypeRef()) == kAXErrorSuccess)
        }
    }

    fn app_running(&mut self, app: &str) -> bool {
        pid_of(app).is_some()
    }

    fn app_windows(&mut self, app: &str) -> Vec<[f64; 4]> {
        let Some(pid) = pid_of(app) else { return Vec::new() };
        unsafe {
            let a = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let Some(ws) = copy_attr(a.as_CFTypeRef() as AXUIElementRef, "AXWindows").filter(|v| v.instance_of::<CFArray>()) else { return Vec::new() };
            let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(ws.as_CFTypeRef() as CFArrayRef);
            arr.iter()
                .filter_map(|w| {
                    let w = w.as_CFTypeRef() as AXUIElementRef;
                    let p = pair_attr(w, "AXPosition", kAXValueTypeCGPoint)?;
                    let s = pair_attr(w, "AXSize", kAXValueTypeCGSize)?;
                    (s.a > 0.0 && s.b > 0.0).then_some([p.a, p.b, s.a, s.b])
                })
                .collect()
        }
    }

    fn app_elements(&mut self, app: &str) -> Vec<Element> {
        let mut out = Vec::new();
        let Some(pid) = pid_of(app) else { return out };
        unsafe {
            let a = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            walk_app(a.as_CFTypeRef() as AXUIElementRef, &mut out);
        }
        out
    }

    fn window_signature(&mut self) -> Option<String> {
        use core_foundation::dictionary::CFDictionary;
        use core_foundation::number::CFNumber;
        unsafe extern "C" {
            fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFArrayRef;
        }
        unsafe {
            let app = front_app_element().ok()?;
            let mut pid = 0;
            AXUIElementGetPid(app.as_CFTypeRef() as AXUIElementRef, &mut pid);
            // kCGWindowListOptionOnScreenOnly | ExcludeDesktopElements
            let raw = CGWindowListCopyWindowInfo(1 | 16, 0);
            if raw.is_null() {
                return None;
            }
            let list: CFArray<CFDictionary<CFString, CFType>> = CFArray::wrap_under_create_rule(raw);
            let num = |d: &CFDictionary<CFString, CFType>, k: &str| d.find(CFString::new(k)).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_f64());
            let mut wins: Vec<String> = Vec::new();
            for d in list.iter() {
                if num(&d, "kCGWindowOwnerPID") != Some(pid as f64) || num(&d, "kCGWindowLayer") != Some(0.0) {
                    continue;
                }
                let id = num(&d, "kCGWindowNumber").unwrap_or(0.0);
                let b = d.find(CFString::new("kCGWindowBounds")).and_then(|v| v.downcast::<CFDictionary>());
                let frame = b.map(|b| {
                    let b: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_get_rule(b.as_concrete_TypeRef());
                    ["X", "Y", "Width", "Height"].map(|k| num(&b, k).unwrap_or(0.0) as i64)
                });
                wins.push(format!("{id}:{frame:?}"));
            }
            wins.sort();
            Some(format!("{pid}|{}", wins.join(",")))
        }
    }

    fn top_window_at(&mut self, x: f64, y: f64) -> Option<crate::desktop::TopWindow> {
        let list: Vec<_> = windows(front_pid().ok()?).into_iter().map(|w| w.1).collect();
        crate::desktop::top_window_in(&list, x, y, self.points())
    }

    fn close_button(&mut self, x: f64, y: f64) -> Option<Element> {
        unsafe {
            if !AXIsProcessTrusted() {
                return None;
            }
            let app = front_app_element().ok()?;
            let ws = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXWindows").filter(|v| v.instance_of::<CFArray>())?;
            let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(ws.as_CFTypeRef() as CFArrayRef);
            let rect = |w: AXUIElementRef| Some((pair_attr(w, "AXPosition", kAXValueTypeCGPoint)?, pair_attr(w, "AXSize", kAXValueTypeCGSize)?)).map(|(p, s)| [p.a, p.b, s.a, s.b]);
            let wins: Vec<_> = arr.iter().filter_map(|w| Some((w.clone(), rect(w.as_CFTypeRef() as AXUIElementRef)?))).collect();
            let i = crate::target::window_over(&wins.iter().map(|w| w.1).collect::<Vec<_>>(), (x, y))?;
            let b = copy_attr(wins[i].0.as_CFTypeRef() as AXUIElementRef, "AXCloseButton")?;
            let [bx, by, bw, bh] = rect(b.as_CFTypeRef() as AXUIElementRef)?;
            Some(Element { role: "AXButton".into(), name: "close button".into(), x: bx, y: by, w: bw, h: bh, ..Default::default() })
        }
    }

    fn window_title(&mut self) -> Option<String> {
        unsafe {
            let app = front_app_element().ok()?;
            let w = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedWindow")?;
            let t = string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXTitle");
            (!t.is_empty()).then_some(t)
        }
    }

    fn selected(&mut self) -> Option<crate::desktop::Selected> {
        unsafe {
            let app = front_app_element().ok()?;
            let mut el = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement")?;
            // The keyboard may be on a row or a cell inside the list.
            for _ in 0..6 {
                let e = el.as_CFTypeRef() as AXUIElementRef;
                for list in ["AXSelectedRows", "AXSelectedChildren", "AXSelectedCells"] {
                    let Some(v) = copy_attr(e, list).filter(|v| v.instance_of::<CFArray>()) else { continue };
                    let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(v.as_CFTypeRef() as CFArrayRef);
                    if arr.is_empty() {
                        continue;
                    }
                    let first: Vec<CFType> = arr.iter().take(3).map(|x| (*x).clone()).collect();
                    let read: Vec<(String, String, String)> = first.iter().map(|x| item_name(x.as_CFTypeRef() as AXUIElementRef, 4)).collect();
                    if read.iter().any(|(n, ..)| n.is_empty()) {
                        return None;
                    }
                    // The files' own folder, if it is the same for all of them.
                    let place = Some(read[0].1.clone()).filter(|f| !f.is_empty() && read.iter().all(|(_, o, _)| o == f)).or_else(|| self.window_title()).unwrap_or_default();
                    // Each takes a moment to read: a thousand, and the number of them all.
                    let mark = crate::desktop::mark(arr.iter().take(1000).map(|x| {
                        let (name, folder, url) = item_name(x.as_CFTypeRef() as AXUIElementRef, 4);
                        if url.is_empty() { format!("{folder}\n{name}") } else { url }
                    }));
                    return Some(crate::desktop::Selected { names: read.into_iter().map(|(n, ..)| n).collect(), count: arr.len() as usize, place, mark });
                }
                el = copy_attr(e, "AXParent")?;
            }
            None
        }
    }

    fn field_text(&mut self, app: &str, window: &str) -> Option<String> {
        self.gate_open(app).ok()?;
        unsafe {
            let a = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid_of(app)?) as CFTypeRef);
            let a = a.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(a, 1.0);
            raise_window(a, window).ok()?;
            let f = text_field(a)?;
            copy_attr(f.as_CFTypeRef() as AXUIElementRef, "AXValue").filter(|v| v.instance_of::<CFString>()).map(|_| view::whole_value(f.as_CFTypeRef() as AXUIElementRef))
        }
    }

    fn replace_text(&mut self, app: &str, at: usize, len: usize, with: &str) -> Result<()> {
        self.gate_open(app)?;
        let pid = pid_of(app).with_context(|| format!("{app} is not running"))?;
        unsafe {
            let a = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let f = text_field(a.as_CFTypeRef() as AXUIElementRef).context("no text field in use")?;
            let f = f.as_CFTypeRef() as AXUIElementRef;
            let units = || string_attr(f, "AXValue").encode_utf16().collect::<Vec<u16>>();
            let mut want = units();
            // Half of the words would go and the rest stay.
            if crate::desktop::cut_short(&String::from_utf16_lossy(&want)) {
                bail!("{app} tells only the first part of so long a field");
            }
            if at + len > want.len() {
                bail!("the text is shorter now");
            }
            want.splice(at..at + len, with.encode_utf16());
            let range = core_foundation::base::CFRange { location: at as isize, length: len as isize };
            let v = accessibility_sys::AXValueCreate(accessibility_sys::kAXValueTypeCFRange, &range as *const _ as *const std::ffi::c_void);
            if v.is_null() {
                bail!("no text range");
            }
            let v = CFType::wrap_under_create_rule(v as CFTypeRef);
            // Never write before the right words are the selected ones.
            let picked = AXUIElementSetAttributeValue(f, CFString::new("AXSelectedTextRange").as_concrete_TypeRef(), v.as_CFTypeRef()) == kAXErrorSuccess;
            let now = units();
            if !picked || at + len > now.len() || string_attr(f, "AXSelectedText").encode_utf16().ne(now[at..at + len].iter().copied()) {
                bail!("{app} did not select the words");
            }
            AXUIElementSetAttributeValue(f, CFString::new("AXSelectedText").as_concrete_TypeRef(), CFString::new(with).as_CFTypeRef());
            for _ in 0..10 {
                if units() == want {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            bail!("{app} did not change the text")
        }
    }

    fn undo_in(&mut self, app: &str, window: &str) -> Result<()> {
        self.gate_open(app)?;
        let pid = pid_of(app).with_context(|| format!("{app} is not running"))?;
        unsafe {
            let a = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let a = a.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(a, 1.0);
            raise_window(a, window)?;
            // Find Edit > Undo… in the app's own menu bar and press it.
            let bar = copy_attr(a, "AXMenuBar").context("the app has no menu bar")?;
            let mut items = Vec::new();
            let mut budget = 600usize;
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(800);
            collect_raw(bar.as_CFTypeRef() as AXUIElementRef, &mut items, &mut budget, deadline);
            let undo = items.into_iter().find(|e| {
                let el = e.as_CFTypeRef() as AXUIElementRef;
                string_attr(el, "AXRole") == "AXMenuItem" && string_attr(el, "AXTitle").starts_with("Undo")
            });
            let Some(undo) = undo else { bail!("{app} has no Undo menu item") };
            let err = AXUIElementPerformAction(undo.as_CFTypeRef() as AXUIElementRef, CFString::new("AXPress").as_concrete_TypeRef());
            if err != kAXErrorSuccess {
                bail!("{app}'s Undo could not be pressed (it may be disabled)");
            }
        }
        Ok(())
    }

    fn scroll(&mut self, x: i32, y: i32, dy: i32) -> Result<()> {
        self.gate(To::Point(x as f64, y as f64))?;
        // Move the scroll area's own scroll bar through Accessibility first:
        // it reaches the right list whatever the pointer and focus are doing.
        if unsafe { ax_scroll(x as f64, y as f64, dy) } {
            return Ok(());
        }
        // Wait for the pointer to arrive, so the wheel goes to the right
        // list and the run does not take its late arrival for the user.
        self.move_to(x, y)?;
        self.gate(To::Point(x as f64, y as f64))?;
        self.enigo.scroll(dy, Axis::Vertical).map_err(|e| anyhow!("{e}"))
    }

    fn open_app(&mut self, name: &str) -> Result<()> {
        self.gate_open(name)?;
        let ok = std::process::Command::new("open").arg("-a").arg(name).stderr(std::process::Stdio::null()).status()?.success();
        // A running app that LaunchServices cannot find by name (a build
        // outside the Applications folders): bring it forward through
        // Accessibility (no Apple-event consent needed).
        if !ok {
            if let Some(pid) = pid_of(name) {
                unsafe {
                    let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
                    let yes = core_foundation::boolean::CFBoolean::true_value();
                    if AXUIElementSetAttributeValue(app.as_CFTypeRef() as AXUIElementRef, CFString::new("AXFrontmost").as_concrete_TypeRef(), yes.as_CFTypeRef()) == kAXErrorSuccess {
                        return Ok(());
                    }
                }
            }
        }
        if !ok {
            bail!("no app named {name:?} could be opened");
        }
        Ok(())
    }

    fn open_url(&mut self, url: &str) -> Result<()> {
        self.gate_open(url)?;
        // Chrome in front with a tab already showing this address: go to
        // that tab instead of opening another (never navigates a tab away
        // from what it shows).
        if self.front_app().as_deref() == Some("Chrome") || self.front_app().as_deref() == Some("Google Chrome") {
            let want = url.trim_end_matches('/').replace('"', "");
            let script = format!(
                "tell application \"Google Chrome\"\nrepeat with w in windows\nset i to 0\nrepeat with t in tabs of w\nset i to i + 1\nset u to URL of t\nif u is \"{want}\" or u is \"{want}/\" then\nset active tab index of w to i\nset index of w to 1\nreturn \"found\"\nend if\nend repeat\nend repeat\nreturn \"\"\nend tell"
            );
            let mut c = std::process::Command::new("osascript").arg("-e").arg(&script).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn()?;
            let t = std::time::Instant::now();
            while t.elapsed() < std::time::Duration::from_secs(2) {
                if let Ok(Some(_)) = c.try_wait() {
                    let mut out = String::new();
                    use std::io::Read as _;
                    let _ = c.stdout.take().map(|mut o| o.read_to_string(&mut out));
                    if out.trim() == "found" {
                        return Ok(());
                    }
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            let _ = c.kill();
        }
        let ok = std::process::Command::new("open").arg(url).status()?.success();
        if !ok {
            bail!("could not open {url:?}");
        }
        Ok(())
    }

    fn scroll_area(&mut self) -> Option<crate::desktop::Area> {
        self.nav_area()
    }
    fn scroll_pos(&mut self) -> Option<f64> {
        self.nav_pos()
    }
    fn set_scroll_pos(&mut self, to: f64) -> bool {
        if self.gate(To::Keys).is_err() {
            return false;
        }
        self.nav_set_pos(to)
    }
    fn wheel(&mut self, area: &crate::desktop::Area) -> Option<Box<dyn crate::desktop::Wheel>> {
        self.nav_wheel(area)
    }
    fn inputs(&mut self) -> crate::desktop::Inputs {
        nav::inputs()
    }
    fn headings(&mut self, name: &str) -> Vec<crate::nav::Part> {
        self.nav_headings(name)
    }
    fn show_heading(&mut self, i: usize) -> Option<f64> {
        self.gate(To::Keys).ok()?;
        self.nav_show(i)
    }
    fn find_count(&mut self) -> Option<(u32, u32)> {
        nav::find_count()
    }
    fn slideshow(&mut self) -> Option<bool> {
        let app = self.front_app()?;
        nav::slideshow(&app)
    }

    fn mouse_presses(&mut self) -> u64 {
        // kCGEventSourceStateCombinedSessionState = 0, kCGEventLeftMouseDown = 1
        unsafe { CGEventSourceCounterForEventType(0, 1) as u64 }
    }
}

/// How a key goes down and comes back up.
#[derive(Clone, Copy)]
enum Press {
    Click,
    /// Down, wait this many milliseconds, up.
    Hold(u64),
    /// Down only; `Up` releases it later.
    Down,
    Up,
}

impl MacDesktop {
    /// Press a key or chord; with `Press::Hold`, keep the main key down that long.
    fn press_combo(&mut self, combo: &str, hold: Press) -> Result<()> {
        let mut mods = Vec::new();
        let mut main = None;
        for part in combo.split('+').map(|p| p.trim().to_lowercase()) {
            // "right_arrow", "arrow right", "ArrowRight" all mean the arrow key.
            let part = if part.contains("arrow") { part.replace("arrow", "").replace(['_', ' ', '-'], "") } else { part };
            let k = match part.as_str() {
                "cmd" | "command" | "meta" | "super" => Key::Meta,
                "ctrl" | "control" => Key::Control,
                "alt" | "option" | "opt" => Key::Alt,
                "shift" => Key::Shift,
                "return" | "enter" => Key::Return,
                "tab" => Key::Tab,
                "space" => Key::Space,
                "esc" | "escape" => Key::Escape,
                "backspace" | "delete" => Key::Backspace,
                "up" => Key::UpArrow,
                "down" => Key::DownArrow,
                "left" => Key::LeftArrow,
                "right" => Key::RightArrow,
                "pageup" | "page_up" | "pgup" | "page up" => Key::PageUp,
                "pagedown" | "page_down" | "pgdn" | "page down" => Key::PageDown,
                "forward_delete" | "fn+delete" => Key::Delete,
                "f1" => Key::F1,
                "f2" => Key::F2,
                "f3" => Key::F3,
                "f4" => Key::F4,
                "f5" => Key::F5,
                "f6" => Key::F6,
                "f7" => Key::F7,
                "f8" => Key::F8,
                "f9" => Key::F9,
                "f10" => Key::F10,
                "f11" => Key::F11,
                "f12" => Key::F12,
                "slash" => Key::Unicode('/'),
                "backslash" => Key::Unicode('\\'),
                "comma" => Key::Unicode(','),
                "period" | "dot" => Key::Unicode('.'),
                "minus" | "hyphen" => Key::Unicode('-'),
                "equal" | "equals" | "plus" => Key::Unicode('='),
                "home" => Key::Home,
                "end" => Key::End,
                s if s.chars().count() == 1 => Key::Unicode(s.chars().next().unwrap_or(' ')),
                other => bail!("unknown key {other:?} in {combo:?}"),
            };
            if matches!(k, Key::Meta | Key::Control | Key::Alt | Key::Shift) {
                mods.push(k);
            } else if main.replace(k).is_some() {
                bail!("more than one main key in {combo:?}");
            }
        }
        let main = main.context("no main key")?;
        // Letting go is always allowed.
        if !matches!(hold, Press::Up) {
            self.gate_key(combo)?;
        }
        for m in &mods {
            self.enigo.key(*m, Direction::Press).map_err(|e| anyhow!("{e}"))?;
        }
        let r = match hold {
            Press::Click => self.enigo.key(main, Direction::Click).map_err(|e| anyhow!("{e}")),
            Press::Down => self.enigo.key(main, Direction::Press).map_err(|e| anyhow!("{e}")),
            Press::Up => self.enigo.key(main, Direction::Release).map_err(|e| anyhow!("{e}")),
            Press::Hold(ms) => {
                let r = self.enigo.key(main, Direction::Press).map_err(|e| anyhow!("{e}"));
                // Held only while the same rule still allows it.
                let t = std::time::Instant::now();
                let mut ok = Ok(());
                while ok.is_ok() && t.elapsed().as_millis() < ms as u128 {
                    std::thread::sleep(std::time::Duration::from_millis((ms - (t.elapsed().as_millis() as u64).min(ms)).min(50)));
                    ok = self.gate(To::Keys);
                }
                let _ = self.enigo.key(main, Direction::Release);
                r.and(ok)
            }
        };
        for m in mods.iter().rev() {
            let _ = self.enigo.key(*m, Direction::Release);
        }
        r
    }
}


/// The windows on the screen, front to back, Oxidive's own left out: number,
/// what it is, process.
fn windows(front: i32) -> Vec<(u32, crate::desktop::WindowInfo, i32)> {
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::number::CFNumber;
    unsafe extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFArrayRef;
    }
    let mut out = Vec::new();
    unsafe {
        // kCGWindowListOptionOnScreenOnly | ExcludeDesktopElements.
        let raw = CGWindowListCopyWindowInfo(1 | 16, 0);
        if raw.is_null() {
            return out;
        }
        let list: CFArray<CFDictionary<CFString, CFType>> = CFArray::wrap_under_create_rule(raw);
        let num = |d: &CFDictionary<CFString, CFType>, k: &str| d.find(CFString::new(k)).and_then(|v| v.downcast::<CFNumber>()).and_then(|n| n.to_f64());
        let text = |d: &CFDictionary<CFString, CFType>, k: &str| d.find(CFString::new(k)).and_then(|v| v.downcast::<CFString>()).map(|s| s.to_string()).unwrap_or_default();
        for d in list.iter() {
            if num(&d, "kCGWindowAlpha").is_some_and(|a| a <= 0.01) {
                continue;
            }
            let Some(b) = d.find(CFString::new("kCGWindowBounds")).and_then(|v| v.downcast::<CFDictionary>()) else { continue };
            let b: CFDictionary<CFString, CFType> = CFDictionary::wrap_under_get_rule(b.as_concrete_TypeRef());
            let rect = ["X", "Y", "Width", "Height"].map(|k| num(&b, k).unwrap_or(0.0));
            let owner = text(&d, "kCGWindowOwnerName");
            if owner == "Oxidive" {
                continue;
            }
            let pid = num(&d, "kCGWindowOwnerPID").unwrap_or(-1.0) as i32;
            let id = num(&d, "kCGWindowNumber").unwrap_or(0.0) as u32;
            out.push((id, crate::desktop::WindowInfo { owner, layer: num(&d, "kCGWindowLayer").unwrap_or(0.0) as i64, front: pid == front, rect }, pid));
        }
    }
    out
}

/// Who would get an input sent now, from the window server's list (about a
/// millisecond).
fn receiver(to: To, screen: (f64, f64)) -> Receiver {
    let front = front_pid().unwrap_or(-1);
    let list = windows(front);
    let dialog = list.iter().map(|w| &w.1.owner).find(|o| crate::safety::system_dialog(o)).cloned();
    let hit = match to {
        // The front app's window, not a tooltip or a status line of it.
        To::Keys => list.iter().find(|w| w.1.front && w.1.layer == 0 && w.1.rect[2] >= 200.0 && w.1.rect[3] >= 120.0).or_else(|| list.iter().find(|w| w.1.front)),
        To::Point(x, y) => {
            let infos: Vec<_> = list.iter().map(|w| w.1.clone()).collect();
            crate::desktop::top_window_in(&infos, x, y, screen).and_then(|t| list.iter().find(|w| w.1.owner == t.owner && w.1.layer == t.layer && x >= w.1.rect[0] && x < w.1.rect[0] + w.1.rect[2] && y >= w.1.rect[1] && y < w.1.rect[1] + w.1.rect[3]))
        }
    };
    match (hit, to) {
        (Some(w), _) => Receiver { app: w.1.owner.clone(), pid: w.2, window: w.0, dialog },
        // No window of its own (the menu bar, the desktop).
        (None, To::Keys) => Receiver { app: comm_of(front), pid: front, window: 0, dialog },
        (None, _) => Receiver { app: "the desktop".into(), pid: -1, window: 0, dialog },
    }
}

fn comm_of(pid: i32) -> String {
    let out = std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output();
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().rsplit('/').next().unwrap_or("").to_string()).unwrap_or_default()
}

/// Oxidive's own windows (the overlay covers the whole screen) must never
/// stand in for what is under a point: the app shell is our parent process.
fn is_own(el: AXUIElementRef) -> bool {
    let mut pid = 0;
    unsafe { AXUIElementGetPid(el, &mut pid) };
    pid > 0 && (pid as u32 == std::os::unix::process::parent_id() || pid as u32 == std::process::id())
}

unsafe fn copy_attr(el: AXUIElementRef, name: &str) -> Option<CFType> {
    let key = CFString::new(name);
    let mut out: CFTypeRef = std::ptr::null();
    let err = unsafe { AXUIElementCopyAttributeValue(el, key.as_concrete_TypeRef(), &mut out) };
    if err != kAXErrorSuccess || out.is_null() {
        return None;
    }
    Some(unsafe { CFType::wrap_under_create_rule(out) })
}

/// Pid of the app the user works in: the frontmost one, or, where that is a
/// helper without a window, the app it is a part of (see `front`).
fn front_pid() -> Result<i32> {
    let pid = frontmost()?;
    let Some(exe) = front::program(pid).filter(|p| front::bundles(p).is_some_and(|(outer, inner)| outer != inner)) else { return Ok(pid) };
    let list: Vec<front::Win> = windows(pid).into_iter().map(|w| (w.2, w.1.layer, w.1.rect[2], w.1.rect[3])).collect();
    Ok(front::works_in(pid, &list, |p| front::program(p).is_some_and(|main| front::part_of(&exe, &main, front::identifier))))
}

/// Pid of the frontmost app, from `lsappinfo` (part of macOS).
fn frontmost() -> Result<i32> {
    // Accessibility's focused application: about 0.1 ms, where lsappinfo
    // (two child processes) took about 10 ms and ran some 13 times a click.
    // Same answer in the review's measurements; lsappinfo stays the fallback.
    unsafe {
        let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
        if let Some(app) = copy_attr(sys.as_CFTypeRef() as AXUIElementRef, "AXFocusedApplication") {
            let mut pid = 0;
            if AXUIElementGetPid(app.as_CFTypeRef() as AXUIElementRef, &mut pid) == kAXErrorSuccess && pid > 0 && std::env::var("OXIDIVE_LSAPPINFO").is_err() {
                return Ok(pid);
            }
        }
    }
    let run = |args: &[&str]| -> Result<String> {
        let out = std::process::Command::new("lsappinfo").args(args).output()?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let asn = run(&["front"])?;
    let info = run(&["info", "-only", "pid", &asn])?;
    info.rsplit('=').next().and_then(|v| v.trim().parse().ok()).context("no frontmost application")
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementIsAttributeSettable(el: AXUIElementRef, attr: core_foundation::string::CFStringRef, settable: *mut u8) -> i32;
}

/// Whether an attribute can be changed: a text field whose value cannot be
/// set is a label (file names in Finder's list view), not a typing field.
unsafe fn settable(el: AXUIElementRef, attr: &str) -> bool {
    let a = CFString::new(attr);
    let mut v = 0u8;
    unsafe { AXUIElementIsAttributeSettable(el, a.as_concrete_TypeRef(), &mut v) == 0 && v != 0 }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayPixelsWide(display: u32) -> usize;
    fn CGDisplayPixelsHigh(display: u32) -> usize;
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGEventSourceCounterForEventType(state: i32, event: u32) -> u32;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Pair {
    a: f64,
    b: f64,
}

/// The frontmost app's element: the system-wide read, else by pid (the
/// system-wide read can fail, seen on macOS 15 with Chrome in front).
fn focused_element() -> Option<CFType> {
    unsafe {
        let app = front_app_element().ok()?;
        copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement")
    }
}

/// Whether the focus went on to something that would take the keys as its
/// own. A page that draws its field anew gives it a new element at the same
/// place.
fn other_field(was: &(String, Option<(f64, f64)>), now: &(String, Option<(f64, f64)>)) -> bool {
    const TAKES: [&str; 11] = ["AXTextField", "AXTextArea", "AXSearchField", "AXComboBox", "AXSecureTextField", "AXButton", "AXLink", "AXCheckBox", "AXRadioButton", "AXPopUpButton", "AXWebArea"];
    TAKES.contains(&now.0.as_str()) && was != now
}

unsafe fn front_app_element() -> Result<CFType> {
    unsafe {
        let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
        AXUIElementSetMessagingTimeout(sys.as_CFTypeRef() as AXUIElementRef, 2.0);
        // The frontmost app by process first: keyboard focus can lag behind
        // an app that was just brought forward.
        if let Ok(pid) = front_pid() {
            let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            full_tree(pid, app.as_CFTypeRef() as AXUIElementRef);
            return Ok(app);
        }
        copy_attr(sys.as_CFTypeRef() as AXUIElementRef, "AXFocusedApplication").context("no frontmost application")
    }
}

/// Chrome-based browsers and Electron apps build their full accessibility
/// tree (the page's links, fields and buttons) only when asked: Chrome
/// with AXEnhancedUserInterface, Electron with AXManualAccessibility. Set
/// once per process, only for those apps (the first can upset window
/// managers in other apps).
unsafe fn full_tree(pid: i32, app: AXUIElementRef) {
    static DONE: std::sync::Mutex<Vec<i32>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut done) = DONE.lock() else { return };
    if done.contains(&pid) {
        return;
    }
    done.push(pid);
    let (chromium, electron) = engine_of(pid);
    let yes = core_foundation::boolean::CFBoolean::true_value();
    unsafe {
        if chromium {
            AXUIElementSetAttributeValue(app, CFString::new("AXEnhancedUserInterface").as_concrete_TypeRef(), yes.as_CFTypeRef());
        }
        if electron || chromium {
            AXUIElementSetAttributeValue(app, CFString::new("AXManualAccessibility").as_concrete_TypeRef(), yes.as_CFTypeRef());
        }
    }
}

/// Whether a process is a Chromium browser, and whether it is an Electron app.
fn engine_of(pid: i32) -> (bool, bool) {
    let path = std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let bundle = path.find(".app/").map(|i| &path[..i + 4]).unwrap_or("");
    let chromium = ["Google Chrome", "Chromium", "Brave Browser", "Microsoft Edge", "Arc.app", "Vivaldi", "Opera"].iter().any(|n| path.contains(n));
    let electron = !bundle.is_empty() && std::path::Path::new(bundle).join("Contents/Frameworks/Electron Framework.framework").exists();
    (chromium, electron)
}

/// Chromium or Electron, remembered per process.
fn web_engine(pid: i32) -> bool {
    static SEEN: std::sync::Mutex<Vec<(i32, bool)>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut seen) = SEEN.lock() else { return false };
    if let Some((_, w)) = seen.iter().find(|(p, _)| *p == pid) {
        return *w;
    }
    let (c, e) = engine_of(pid);
    seen.push((pid, c || e));
    c || e
}

/// Bring the exact window forward inside its app.
unsafe fn raise_window(app: AXUIElementRef, title: &str) -> Result<()> {
    if title.is_empty() {
        return Ok(());
    }
    unsafe {
        if let Some(ws) = copy_attr(app, "AXWindows").filter(|v| v.instance_of::<CFArray>()) {
            let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(ws.as_CFTypeRef() as CFArrayRef);
            let found = arr.iter().find(|w| string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXTitle") == title);
            let Some(w) = found else { bail!("the window {title:?} is gone") };
            let w = w.as_CFTypeRef() as AXUIElementRef;
            AXUIElementPerformAction(w, CFString::new("AXRaise").as_concrete_TypeRef());
            let yes = core_foundation::boolean::CFBoolean::true_value();
            AXUIElementSetAttributeValue(w, CFString::new("AXMain").as_concrete_TypeRef(), yes.as_CFTypeRef());
        }
    }
    Ok(())
}

/// The text field an app has in use, never one for a password.
unsafe fn text_field(app: AXUIElementRef) -> Option<CFType> {
    unsafe {
        let f = copy_attr(app, "AXFocusedUIElement")?;
        let e = f.as_CFTypeRef() as AXUIElementRef;
        let role = string_attr(e, "AXRole");
        let ok = role != "AXSecureTextField" && string_attr(e, "AXSubrole") != "AXSecureTextField" && (role.contains("Text") || role == "AXComboBox");
        ok.then_some(f)
    }
}

/// The name of a row, file or message, and the folder it is in if it is a
/// file: its own, or the first one inside it.
unsafe fn item_name(el: AXUIElementRef, deep: usize) -> (String, String, String) {
    unsafe {
        let own = copy_attr(el, "AXURL").filter(|u| u.instance_of::<CFURL>()).map(|u| CFURL::wrap_under_get_rule(u.as_CFTypeRef() as CFURLRef));
        let mut folder = own.as_ref().map(folder_of).unwrap_or_default();
        let mut url = own.map(|u| u.get_string().to_string()).unwrap_or_default();
        let role = string_attr(el, "AXRole");
        let mut keys = vec!["AXFilename", "AXTitle"];
        if matches!(role.as_str(), "AXTextField" | "AXStaticText") {
            keys.push("AXValue");
        }
        let mut name = keys.iter().map(|k| string_attr(el, k).trim().to_string()).find(|n| !n.is_empty()).unwrap_or_default();
        if deep > 0 && (name.is_empty() || folder.is_empty()) && let Some(v) = copy_attr(el, "AXChildren").filter(|v| v.instance_of::<CFArray>()) {
            let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(v.as_CFTypeRef() as CFArrayRef);
            for c in arr.iter().take(8) {
                let (n, f, u) = item_name(c.as_CFTypeRef() as AXUIElementRef, deep - 1);
                if name.is_empty() {
                    name = n;
                }
                if folder.is_empty() {
                    folder = f;
                }
                if url.is_empty() {
                    url = u;
                }
                if !name.is_empty() {
                    break;
                }
            }
        }
        (name.chars().take(80).collect(), folder, url)
    }
}

/// The name of the folder a file is in; empty for a page's address. Finder
/// gives a file's number ("file:///.file/id=…"), not its path.
fn folder_of(url: &CFURL) -> String {
    if !url.get_string().to_string().starts_with("file:") {
        return String::new();
    }
    let real = unsafe {
        let r = CFURLCreateFilePathURL(std::ptr::null(), url.as_concrete_TypeRef(), std::ptr::null_mut());
        (!r.is_null()).then(|| CFURL::wrap_under_create_rule(r))
    };
    let path = real.and_then(|u| u.to_path()).unwrap_or_default();
    path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
}

unsafe extern "C" {
    fn CFURLCreateFilePathURL(allocator: *const std::ffi::c_void, url: CFURLRef, error: *mut *mut std::ffi::c_void) -> CFURLRef;
}

unsafe fn string_attr(el: AXUIElementRef, name: &str) -> String {
    unsafe {
        copy_attr(el, name)
            .filter(|t| t.instance_of::<CFString>())
            .map(|t| CFString::wrap_under_get_rule(t.as_CFTypeRef() as CFStringRef).to_string())
            .unwrap_or_default()
    }
}

/// AXValue as text, whether the app reports a string or a number.
unsafe fn any_value(el: AXUIElementRef) -> String {
    unsafe {
        let Some(v) = copy_attr(el, "AXValue") else { return String::new() };
        if v.instance_of::<CFString>() {
            return CFString::wrap_under_get_rule(v.as_CFTypeRef() as CFStringRef).to_string();
        }
        if v.instance_of::<core_foundation::number::CFNumber>() {
            let n: core_foundation::number::CFNumber = core_foundation::number::CFNumber::wrap_under_get_rule(v.as_CFTypeRef() as core_foundation::number::CFNumberRef);
            if let Some(f) = n.to_f64() {
                return if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f:.2}") };
            }
        }
        String::new()
    }
}

unsafe fn pair_attr(el: AXUIElementRef, name: &str, kind: u32) -> Option<Pair> {
    unsafe {
        let v = copy_attr(el, name)?;
        let mut p = Pair::default();
        AXValueGetValue(v.as_CFTypeRef() as AXValueRef, kind, &mut p as *mut Pair as *mut std::ffi::c_void).then_some(p)
    }
}

/// An element and what it lies in, up to its window.
unsafe fn with_parents(el: CFType) -> Vec<Element> {
    let mut out = Vec::new();
    let mut at = Some(el);
    while let Some(e) = at.take().filter(|_| out.len() < 24) {
        let r = e.as_CFTypeRef() as AXUIElementRef;
        if is_own(r) {
            break;
        }
        let d = unsafe { describe(r) };
        if matches!(d.role.as_str(), "AXWindow" | "AXApplication") {
            break;
        }
        out.push(d);
        at = unsafe { copy_attr(r, "AXParent") };
    }
    out
}

/// Role, best available name, and frame of one element. Never reads the
/// value of a password field.
unsafe fn describe(el: AXUIElementRef) -> Element {
    unsafe {
        let role = string_attr(el, "AXRole");
        let mut name = string_attr(el, "AXTitle");
        if name.is_empty() {
            name = string_attr(el, "AXDescription");
        }
        // A text field's value is what was typed into it, not its name.
        let editable = matches!(role.as_str(), "AXTextField" | "AXSecureTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField");
        if name.is_empty() && editable && settable(el, "AXValue") {
            name = string_attr(el, "AXPlaceholderValue");
            // A field inside a table cell names its row: a file name in
            // Finder's list view, a mailbox, a list item being renamed.
            if name.is_empty() && copy_attr(el, "AXParent").is_some_and(|p| string_attr(p.as_CFTypeRef() as AXUIElementRef, "AXRole") == "AXCell") {
                name = string_attr(el, "AXValue");
            }
            // A field with no name and no placeholder is known by what it
            // holds: a parameter in a Shortcuts action, say, shows a URL.
            if name.is_empty() && role != "AXSecureTextField" {
                let v = string_attr(el, "AXValue");
                let v = v.trim_matches(|c: char| c.is_control() || matches!(c, '\u{2068}' | '\u{2069}' | '\u{91}')).trim();
                if !v.is_empty() && v.chars().count() <= 80 {
                    name = v.to_string();
                }
            }
        } else if name.is_empty() {
            name = string_attr(el, "AXValue");
        }
        let pos = pair_attr(el, "AXPosition", kAXValueTypeCGPoint).unwrap_or_default();
        let size = pair_attr(el, "AXSize", kAXValueTypeCGSize).unwrap_or_default();
        // The state of controls whose value is a setting, never of text
        // fields (typed content) and never of password fields.
        let stateful = matches!(role.as_str(), "AXSlider" | "AXCheckBox" | "AXPopUpButton" | "AXRadioButton" | "AXValueIndicator" | "AXIncrementor" | "AXSwitch");
        let value = if stateful { any_value(el) } else { String::new() };
        Element { role, name, value, x: pos.a, y: pos.b, w: size.a, h: size.b }
    }
}

/// The parts of an app a user can act on now: its focused window (with any
/// sheet or dialog inside it) and its menu bar, within a node and time
/// budget. Walking every window of a busy app, or a file browser in a Save
/// sheet, took tens of seconds.
/// The plain texts under an element, in its order.
unsafe fn texts_in(el: AXUIElementRef, out: &mut Vec<String>, budget: &mut usize, deadline: std::time::Instant) {
    if *budget == 0 || std::time::Instant::now() > deadline {
        return;
    }
    *budget -= 1;
    if string_attr(el, "AXRole") == "AXStaticText" {
        let t = string_attr(el, "AXValue").split_whitespace().collect::<Vec<_>>().join(" ");
        if !t.is_empty() {
            out.push(t);
        }
        return;
    }
    let Some(kids) = copy_attr(el, "AXChildren").and_then(|k| k.downcast::<CFArray>()) else { return };
    for k in kids.iter() {
        texts_in(*k as AXUIElementRef, out, budget, deadline);
    }
}

unsafe fn walk_app(app: AXUIElementRef, out: &mut Vec<Element>) {
    unsafe {
        AXUIElementSetMessagingTimeout(app, 0.25);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
        let mut budget = 3000usize;
        let window = copy_attr(app, "AXFocusedWindow").or_else(|| copy_attr(app, "AXMainWindow"));
        let mode = walk_mode();
        match &window {
            Some(w) => walk_into(w.as_CFTypeRef() as AXUIElementRef, out, &mut budget, deadline, mode),
            None => walk_into(app, out, &mut budget, deadline, mode),
        }
        if window.is_some() {
            if let Some(menu) = copy_attr(app, "AXMenuBar") {
                let mut menu_budget = 400usize;
                let menu_deadline = std::time::Instant::now() + std::time::Duration::from_millis(80);
                walk_into(menu.as_CFTypeRef() as AXUIElementRef, out, &mut menu_budget, menu_deadline, mode);
            }
        }
        crate::target::drop_slivers(out);
    }
}

/// A read-only snapshot of one app's named controls, for measuring: the
/// elements, whether the walk ran out of budget or time (a twin may be
/// missing), how long it took, and the focused window's frame.
pub struct AxSnap {
    pub elements: Vec<Element>,
    pub truncated: bool,
    pub ms: f64,
    pub window: Option<Element>,
}

pub fn ax_snapshot(pid: i32) -> AxSnap {
    ax_snapshot_with(pid, walk_mode()).0
}

/// `ax_snapshot` with a chosen walk, and how many elements it visited.
pub fn ax_snapshot_with(pid: i32, mode: Walk) -> (AxSnap, usize) {
    ax_snapshot_limits(pid, mode, 1)
}

/// `ax_snapshot_with` with the time and node limits multiplied by `slack`
/// (a bench reads the whole tree with a large one, to compare walks).
pub fn ax_snapshot_limits(pid: i32, mode: Walk, slack: u32) -> (AxSnap, usize) {
    let slack = slack.max(1);
    let mut visited = 0usize;
    let t = std::time::Instant::now();
    let mut out = Vec::new();
    let mut truncated = false;
    let mut window_el = None;
    unsafe {
        if AXIsProcessTrusted() {
            let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let a = app.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(a, 0.25);
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350 * slack as u64);
            let full = 3000 * slack as usize;
            let mut budget = full;
            let window = copy_attr(a, "AXFocusedWindow").or_else(|| copy_attr(a, "AXMainWindow"));
            match &window {
                Some(w) => {
                    window_el = Some(describe(w.as_CFTypeRef() as AXUIElementRef));
                    walk_into(w.as_CFTypeRef() as AXUIElementRef, &mut out, &mut budget, deadline, mode)
                }
                None => walk_into(a, &mut out, &mut budget, deadline, mode),
            }
            truncated = budget == 0 || std::time::Instant::now() > deadline;
            visited += full - budget;
            if window.is_some() {
                if let Some(menu) = copy_attr(a, "AXMenuBar") {
                    let mut menu_budget = 400 * slack as usize;
                    let menu_deadline = std::time::Instant::now() + std::time::Duration::from_millis(80 * slack as u64);
                    walk_into(menu.as_CFTypeRef() as AXUIElementRef, &mut out, &mut menu_budget, menu_deadline, mode);
                    visited += 400 * slack as usize - menu_budget;
                }
            }
        }
    }
    crate::target::drop_slivers(&mut out);
    (AxSnap { elements: out, truncated, ms: t.elapsed().as_secs_f64() * 1000.0, window: window_el }, visited)
}

/// Every element under `el` (menus included, which load on request).
unsafe fn collect_raw(el: AXUIElementRef, out: &mut Vec<CFType>, budget: &mut usize, deadline: std::time::Instant) {
    unsafe {
        if *budget == 0 || std::time::Instant::now() > deadline {
            return;
        }
        *budget -= 1;
        let Some(children) = copy_attr(el, "AXChildren") else { return };
        if !children.instance_of::<CFArray>() {
            return;
        }
        let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(children.as_CFTypeRef() as CFArrayRef);
        for child in arr.iter() {
            out.push(child.clone());
            collect_raw(child.as_CFTypeRef() as AXUIElementRef, out, budget, deadline);
        }
    }
}

/// Scroll the scroll area under a point by setting its vertical scroll
/// bar's value; each step is 5% of the range. False when there is none.
unsafe fn ax_scroll(x: f64, y: f64, steps: i32) -> bool {
    unsafe {
        let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
        let mut hit: AXUIElementRef = std::ptr::null_mut();
        if AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, x as f32, y as f32, &mut hit) != kAXErrorSuccess || hit.is_null() {
            return false;
        }
        let mut el = CFType::wrap_under_create_rule(hit as CFTypeRef);
        for _ in 0..12 {
            let e = el.as_CFTypeRef() as AXUIElementRef;
            if string_attr(e, "AXRole") == "AXScrollArea" {
                let Some(bar) = copy_attr(e, "AXVerticalScrollBar") else { return false };
                let b = bar.as_CFTypeRef() as AXUIElementRef;
                let Some(v) = copy_attr(b, "AXValue").filter(|v| v.instance_of::<core_foundation::number::CFNumber>()) else { return false };
                let n: core_foundation::number::CFNumber = core_foundation::number::CFNumber::wrap_under_get_rule(v.as_CFTypeRef() as core_foundation::number::CFNumberRef);
                let now = n.to_f64().unwrap_or(0.0);
                let next = (now + steps as f64 * 0.05).clamp(0.0, 1.0);
                let val = core_foundation::number::CFNumber::from(next);
                return AXUIElementSetAttributeValue(b, CFString::new("AXValue").as_concrete_TypeRef(), val.as_CFTypeRef()) == kAXErrorSuccess;
            }
            let Some(parent) = copy_attr(e, "AXParent") else { return false };
            el = parent;
        }
        false
    }
}

/// Whether a press must say where: a drawing (canvas, map, chart) or a large
/// area of a page that handles its own clicks. An Accessibility press has no
/// place: a web page gets it at its corner, and nothing says that it missed.
fn place_matters(role: &str, (w, h): (f64, f64)) -> bool {
    matches!(role, "AXImage" | "AXCanvas" | "AXGroup" | "AXWebArea" | "AXScrollArea" | "AXUnknown" | "AXLayoutArea" | "") && (w > 64.0 || h > 64.0)
}

/// Whether an element offers an action, such as AXPress.
unsafe fn has_action(el: AXUIElementRef, action: &str) -> bool {
    unsafe {
        let mut names: CFArrayRef = std::ptr::null();
        if AXUIElementCopyActionNames(el, &mut names) != kAXErrorSuccess || names.is_null() {
            return false;
        }
        let arr: CFArray<CFString> = CFArray::wrap_under_create_rule(names);
        arr.iter().any(|n| n.to_string() == action)
    }
}

/// Pid of a running app by its name, through `lsappinfo`.
/// Of two running apps of one name (two Chromes) the one in front is meant:
/// asking by name alone gave the windows of the other one.
fn pid_of(app: &str) -> Option<i32> {
    if let Ok(pid) = front_pid() {
        let front = unsafe { CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef) };
        if !app.is_empty() && unsafe { string_attr(front.as_CFTypeRef() as AXUIElementRef, "AXTitle") } == app {
            return Some(pid);
        }
    }
    let out = std::process::Command::new("lsappinfo").args(["info", "-only", "pid", app]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).rsplit('=').next().and_then(|v| v.trim().parse().ok())
}

thread_local! {
    /// How long a name may be to be listed: longer ones are texts to read,
    /// no controls. More only while a page's answer to a press is read.
    static LONGEST: std::cell::Cell<usize> = const { std::cell::Cell::new(80) };
}

/// A text that a browser gives no size, for it is out of view: read only for
/// a page's answer to a press.
fn below_the_edge(e: &Element) -> bool {
    LONGEST.get() > 80 && matches!(e.role.as_str(), "AXStaticText" | "AXHeading")
}

unsafe fn collect(el: AXUIElementRef, out: &mut Vec<Element>, budget: &mut usize, deadline: std::time::Instant) {
    unsafe {
        if *budget == 0 || std::time::Instant::now() > deadline {
            return;
        }
        *budget -= 1;
        let mut e = describe(el);
        // A drawing surface (a canvas, an image map, a game) has no name:
        // list it by what it is, so the planner can find its edges.
        if e.name.is_empty() && e.w >= 80.0 && e.h >= 40.0 && matches!(e.role.as_str(), "AXImage" | "AXCanvas") {
            e.name = format!("unnamed {} area", if e.role == "AXImage" { "picture" } else { "canvas" });
        }
        if !e.name.is_empty() && (e.w > 0.0 && e.h > 0.0 || below_the_edge(&e)) && e.name.chars().count() <= LONGEST.get() {
            out.push(e);
        }
        let Some(children) = copy_attr(el, "AXChildren") else { return };
        if !children.instance_of::<CFArray>() {
            return;
        }
        let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(children.as_CFTypeRef() as CFArrayRef);
        for child in arr.iter() {
            collect(child.as_CFTypeRef() as AXUIElementRef, out, budget, deadline);
        }
    }
}

/// How the tree is walked. `Old`: one Accessibility call per attribute,
/// depth first. The others read the attributes of an element in one call
/// (Jarhead trick A), depth or breadth first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Walk {
    Old,
    MultiDfs,
    MultiBfs,
    /// MultiBfs that walks only the rows a long table, outline or list
    /// shows now (idea E, from spacedive).
    MultiBfsVisible,
}

/// OXIDIVE_AX_MULTI=1 (or "bfs"): one call per element, breadth first;
/// "dfs" (the default): one call per element, depth first; "0" the old walk.
pub fn walk_mode() -> Walk {
    match std::env::var("OXIDIVE_AX_MULTI").as_deref() {
        Ok("1") | Ok("bfs") => Walk::MultiBfs,
        Ok("dfs") => Walk::MultiDfs,
        Ok("visible") => Walk::MultiBfsVisible,
        Ok("0") | Ok("old") => Walk::Old,
        // Default: one call per element in the old (depth-first) order, so
        // the numbered rows and the 150-control cap see the same order.
        _ => Walk::MultiDfs,
    }
}

unsafe fn walk_into(el: AXUIElementRef, out: &mut Vec<Element>, budget: &mut usize, deadline: std::time::Instant, mode: Walk) {
    unsafe {
        match mode {
            Walk::Old => collect(el, out, budget, deadline),
            Walk::MultiDfs => collect_multi(el, out, budget, deadline, false),
            Walk::MultiBfs => collect_multi(el, out, budget, deadline, true),
            Walk::MultiBfsVisible => collect_multi_v(el, out, budget, deadline, true, true),
        }
    }
}

const MULTI: [&str; 7] = ["AXRole", "AXTitle", "AXDescription", "AXValue", "AXPosition", "AXSize", "AXChildren"];

thread_local! {
    static MULTI_KEYS: CFArray<CFString> = CFArray::from_CFTypes(&MULTI.map(CFString::new));
}

/// The attributes in MULTI of one element in one Accessibility call; a
/// slot is None when the element has no such attribute.
unsafe fn read_multi(el: AXUIElementRef) -> Option<Vec<Option<CFType>>> {
    unsafe {
        let mut out: CFArrayRef = std::ptr::null();
        let err = MULTI_KEYS.with(|k| accessibility_sys::AXUIElementCopyMultipleAttributeValues(el, k.as_concrete_TypeRef(), 0, &mut out));
        if err != kAXErrorSuccess || out.is_null() {
            return None;
        }
        let arr: CFArray<CFType> = CFArray::wrap_under_create_rule(out);
        if arr.len() as usize != MULTI.len() {
            return None;
        }
        let ax_value = accessibility_sys::AXValueGetTypeID();
        Some(
            arr.iter()
                .map(|v| {
                    let v = v.clone();
                    let error = v.type_of() == ax_value && accessibility_sys::AXValueGetType(v.as_CFTypeRef() as AXValueRef) == accessibility_sys::kAXValueTypeAXError;
                    (!error).then_some(v)
                })
                .collect(),
        )
    }
}

fn text_of(v: &Option<CFType>) -> String {
    v.as_ref().filter(|t| t.instance_of::<CFString>()).map(|t| unsafe { CFString::wrap_under_get_rule(t.as_CFTypeRef() as CFStringRef) }.to_string()).unwrap_or_default()
}

fn pair_of(v: &Option<CFType>, kind: u32) -> Pair {
    let mut p = Pair::default();
    if let Some(v) = v {
        if v.type_of() == unsafe { accessibility_sys::AXValueGetTypeID() } {
            unsafe { AXValueGetValue(v.as_CFTypeRef() as AXValueRef, kind, &mut p as *mut Pair as *mut std::ffi::c_void) };
        }
    }
    p
}

/// `describe` from attributes already read. Editable fields, whose name
/// needs more reads, go through `describe` itself, so the result is the same.
unsafe fn describe_from(el: AXUIElementRef, v: &[Option<CFType>]) -> Element {
    let role = text_of(&v[0]);
    if matches!(role.as_str(), "AXTextField" | "AXSecureTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField") {
        return unsafe { describe(el) };
    }
    let mut name = text_of(&v[1]);
    if name.is_empty() {
        name = text_of(&v[2]);
    }
    if name.is_empty() {
        name = text_of(&v[3]);
    }
    let pos = pair_of(&v[4], kAXValueTypeCGPoint);
    let size = pair_of(&v[5], kAXValueTypeCGSize);
    let stateful = matches!(role.as_str(), "AXSlider" | "AXCheckBox" | "AXPopUpButton" | "AXRadioButton" | "AXValueIndicator" | "AXIncrementor" | "AXSwitch");
    let value = match (&v[3], stateful) {
        (Some(t), true) if t.instance_of::<CFString>() => text_of(&v[3]),
        (Some(t), true) if t.instance_of::<core_foundation::number::CFNumber>() => {
            let n: core_foundation::number::CFNumber = unsafe { core_foundation::number::CFNumber::wrap_under_get_rule(t.as_CFTypeRef() as core_foundation::number::CFNumberRef) };
            n.to_f64().map(|f| if f.fract() == 0.0 { format!("{}", f as i64) } else { format!("{f:.2}") }).unwrap_or_default()
        }
        _ => String::new(),
    };
    Element { role, name, value, x: pos.a, y: pos.b, w: size.a, h: size.b }
}

/// `collect` with one Accessibility call per element, depth first (the
/// same order as `collect`) or breadth first (what is near the top of the
/// window first, when the budget runs out).
unsafe fn collect_multi(root: AXUIElementRef, out: &mut Vec<Element>, budget: &mut usize, deadline: std::time::Instant, bfs: bool) {
    unsafe { collect_multi_v(root, out, budget, deadline, bfs, false) }
}

/// The children worth walking of a table, outline or list: its rows that
/// show now instead of all rows (a list of thousands of files has a few
/// dozen on screen), plus every child that is not a row (headers, columns,
/// scroll bars). None when the element does not say which rows show.
unsafe fn visible_kids(el: AXUIElementRef, role: &str, kids: &[CFType]) -> Option<Vec<CFType>> {
    unsafe {
        let (all, shown) = match role {
            "AXTable" | "AXOutline" => ("AXRows", "AXVisibleRows"),
            "AXList" => ("AXChildren", "AXVisibleChildren"),
            _ => return None,
        };
        if kids.len() < 30 {
            return None;
        }
        let read = |name: &str| copy_attr(el, name).filter(|a| a.instance_of::<CFArray>()).map(|a| CFArray::<CFType>::wrap_under_get_rule(a.as_CFTypeRef() as CFArrayRef).iter().map(|c| c.clone()).collect::<Vec<CFType>>());
        let shown = read(shown)?;
        let rows = if all == "AXChildren" { kids.to_vec() } else { read(all)? };
        let mut out: Vec<CFType> = kids.iter().filter(|k| !rows.iter().any(|r| r == *k)).cloned().collect();
        out.extend(shown);
        Some(out)
    }
}

unsafe fn collect_multi_v(root: AXUIElementRef, out: &mut Vec<Element>, budget: &mut usize, deadline: std::time::Instant, bfs: bool, visible: bool) {
    unsafe {
        let mut todo: std::collections::VecDeque<CFType> = std::collections::VecDeque::new();
        todo.push_back(CFType::wrap_under_get_rule(root as CFTypeRef));
        while let Some(node) = if bfs { todo.pop_front() } else { todo.pop_back() } {
            if *budget == 0 || std::time::Instant::now() > deadline {
                return;
            }
            *budget -= 1;
            let el = node.as_CFTypeRef() as AXUIElementRef;
            let (mut e, children) = match read_multi(el) {
                Some(v) => (describe_from(el, &v), v[6].clone()),
                None => (describe(el), copy_attr(el, "AXChildren")),
            };
            if e.name.is_empty() && e.w >= 80.0 && e.h >= 40.0 && matches!(e.role.as_str(), "AXImage" | "AXCanvas") {
                e.name = format!("unnamed {} area", if e.role == "AXImage" { "picture" } else { "canvas" });
            }
            let e_role = e.role.clone();
            if !e.name.is_empty() && (e.w > 0.0 && e.h > 0.0 || below_the_edge(&e)) && e.name.chars().count() <= LONGEST.get() {
                out.push(e);
            }
            let Some(children) = children.filter(|c| c.instance_of::<CFArray>()) else { continue };
            let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(children.as_CFTypeRef() as CFArrayRef);
            let mut kids: Vec<CFType> = arr.iter().map(|c| c.clone()).collect();
            if visible {
                if let Some(v) = visible_kids(el, &e_role, &kids) {
                    kids = v;
                }
            }
            if bfs {
                todo.extend(kids);
            } else {
                todo.extend(kids.into_iter().rev());
            }
        }
    }
}

/// Jarhead trick B, measured without input: for each named control of an
/// app's focused window whose centre is on screen, what an Accessibility
/// hit test at that centre finds. Returns (counts by kind, examples of a
/// different control on top, hit-test times in ms).
pub fn hit_survey(pid: i32) -> (std::collections::BTreeMap<String, usize>, Vec<String>, Vec<f64>) {
    let mut counts = std::collections::BTreeMap::new();
    let mut examples = Vec::new();
    let mut times = Vec::new();
    unsafe {
        if !AXIsProcessTrusted() {
            return (counts, examples, times);
        }
        let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
        let a = app.as_CFTypeRef() as AXUIElementRef;
        AXUIElementSetMessagingTimeout(a, 0.5);
        let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
        let Some(w) = copy_attr(a, "AXFocusedWindow").or_else(|| copy_attr(a, "AXMainWindow")) else { return (counts, examples, times) };
        let win = describe(w.as_CFTypeRef() as AXUIElementRef);
        let mut raw = Vec::new();
        let mut budget = 3000usize;
        collect_raw(w.as_CFTypeRef() as AXUIElementRef, &mut raw, &mut budget, std::time::Instant::now() + std::time::Duration::from_secs(3));
        let (sw, sh) = screen_points();
        const ACT: [&str; 16] = ["AXButton", "AXLink", "AXCheckBox", "AXRadioButton", "AXPopUpButton", "AXMenuButton", "AXTextField", "AXTextArea", "AXSearchField", "AXComboBox", "AXSlider", "AXSwitch", "AXDisclosureTriangle", "AXTab", "AXIncrementor", "AXRow"];
        let up = |from: &CFType, to: &CFType| -> bool {
            let mut cur = from.clone();
            for _ in 0..10 {
                if &cur == to {
                    return true;
                }
                match copy_attr(cur.as_CFTypeRef() as AXUIElementRef, "AXParent") {
                    Some(p) => cur = p,
                    None => return false,
                }
            }
            false
        };
        for r in &raw {
            let e = describe(r.as_CFTypeRef() as AXUIElementRef);
            if e.name.is_empty() || e.w <= 0.0 || e.h <= 0.0 || !ACT.contains(&e.role.as_str()) {
                continue;
            }
            let (cx, cy) = e.center();
            let kind = if cx < 0.0 || cy < 0.0 || cx > sw || cy > sh {
                "off_screen".to_string()
            } else if cx < win.x || cy < win.y || cx > win.x + win.w || cy > win.y + win.h {
                "outside_window".to_string()
            } else {
                let t = std::time::Instant::now();
                // The system-wide hit test: what a click there would reach. (Asked
                // of the app element, the test returns the menu bar for an app
                // that is not in front.)
                let mut hit: AXUIElementRef = std::ptr::null_mut();
                let ok = AXUIElementCopyElementAtPosition(sys.as_CFTypeRef() as AXUIElementRef, cx as f32, cy as f32, &mut hit) == kAXErrorSuccess && !hit.is_null();
                let mut hit_pid = 0;
                if ok {
                    AXUIElementGetPid(hit, &mut hit_pid);
                }
                let kind = if !ok {
                    "no_hit".to_string()
                } else if hit_pid != pid {
                    let _ = CFType::wrap_under_create_rule(hit as CFTypeRef);
                    "other_app_on_top".to_string()
                } else {
                    let h = CFType::wrap_under_create_rule(hit as CFTypeRef);
                    if !crate::target::hit_matches(&describe(h.as_CFTypeRef() as AXUIElementRef), &e) {
                        *counts.entry("guard_would_refuse".to_string()).or_insert(0) += 1;
                    }
                    if &h == r {
                        "same".into()
                    } else if up(&h, r) {
                        "inside".into()
                    } else if up(r, &h) {
                        let he = describe(h.as_CFTypeRef() as AXUIElementRef);
                        format!("container:{}", he.role)
                    } else {
                        let he = describe(h.as_CFTypeRef() as AXUIElementRef);
                        let in_frame = he.x >= e.x - 1.0 && he.y >= e.y - 1.0 && he.x + he.w <= e.x + e.w + 1.0 && he.y + he.h <= e.y + e.h + 1.0;
                        if in_frame {
                            "inside_frame".into()
                        } else {
                            if examples.len() < 12 {
                                examples.push(format!("{} {:?} at ({:.0},{:.0}) -> {} {:?} [{:.0},{:.0} {:.0}x{:.0}]", e.role, e.name, cx, cy, he.role, he.name, he.x, he.y, he.w, he.h));
                            }
                            "different".into()
                        }
                    }
                };
                times.push(t.elapsed().as_secs_f64() * 1000.0);
                kind
            };
            *counts.entry(kind).or_insert(0) += 1;
        }
    }
    (counts, examples, times)
}

/// Pid of the app with keyboard focus, through Accessibility (no process spawn).
pub fn focused_app_pid() -> Option<i32> {
    unsafe {
        let sys = CFType::wrap_under_create_rule(AXUIElementCreateSystemWide() as CFTypeRef);
        let app = copy_attr(sys.as_CFTypeRef() as AXUIElementRef, "AXFocusedApplication")?;
        let mut pid = 0;
        AXUIElementGetPid(app.as_CFTypeRef() as AXUIElementRef, &mut pid);
        (pid > 0).then_some(pid)
    }
}

/// Main display size in points.
pub fn screen_points() -> (f64, f64) {
    unsafe {
        let d = CGMainDisplayID();
        (CGDisplayPixelsWide(d) as f64, CGDisplayPixelsHigh(d) as f64)
    }
}

/// OXIDIVE_CORNER_GUARD=1: the pointer never stops in a screen corner,
/// where a hot corner (Quick Note, Mission Control, a screen saver) fires.
fn corner_guard_on() -> bool {
    std::env::var("OXIDIVE_CORNER_GUARD").is_ok_and(|v| v == "1")
}

/// A point moved out of the 4 corners: within 4 points of two edges at
/// once, it steps 4 points in along both. Points along one edge stay.
pub fn off_corner(x: i32, y: i32, screen: (i32, i32)) -> (i32, i32) {
    const M: i32 = 4;
    let (w, h) = screen;
    let near_x = x < M || x > w - 1 - M;
    let near_y = y < M || y > h - 1 - M;
    if !(near_x && near_y) {
        return (x, y);
    }
    (x.clamp(M, w - 1 - M), y.clamp(M, h - 1 - M))
}

#[cfg(test)]
mod field_tests {
    use super::other_field;

    #[test]
    fn a_list_under_the_field_keeps_it_and_another_field_does_not() {
        let at = |r: &str, x: f64| (r.to_string(), Some((x, 200.0)));
        let was = at("AXTextArea", 40.0);
        for (now, other) in [(at("AXTextArea", 40.0), false), (at("AXMenuItem", 40.0), false), (at("AXStaticText", 44.0), false), (at("AXTextArea", 400.0), true), (at("AXSecureTextField", 40.0), true), (at("AXButton", 40.0), true), (at("AXWebArea", 0.0), true)] {
            assert_eq!(other_field(&was, &now), other, "{now:?}");
        }
    }
}

#[cfg(test)]
mod corner_tests {
    use super::{To, receiver};
    use crate::desktop::pieces;
    use super::off_corner;

    /// Reads only: what would get a key or a click now.
    #[test]
    #[ignore = "reads this Mac's windows"]
    fn who_gets_the_input_here() {
        let t = std::time::Instant::now();
        for _ in 0..50 {
            receiver(To::Keys, (1440.0, 900.0));
        }
        println!("one look {:.2} ms", t.elapsed().as_secs_f64() * 20.0);
        println!("keys: {:?}", receiver(To::Keys, (1440.0, 900.0)));
        println!("point: {:?}", receiver(To::Point(400.0, 400.0), (1440.0, 900.0)));
    }

    #[test]
    fn a_long_text_goes_in_pieces_and_loses_nothing() {
        let t = "Xin chào các bạn, hôm nay trời đẹp quá nhỉ\nvà mai cũng vậy 👨‍👩‍👧 nhé";
        assert!(pieces(t).len() > 2);
        assert_eq!(pieces(t).concat(), t);
        assert!(pieces("").is_empty());
    }

    #[test]
    fn corners_are_avoided_edges_are_not() {
        let s = (1512, 982);
        assert_eq!(off_corner(1511, 981, s), (1507, 977));
        assert_eq!(off_corner(0, 0, s), (4, 4));
        assert_eq!(off_corner(1511, 0, s), (1507, 4));
        assert_eq!(off_corner(0, 500, s), (0, 500));
        assert_eq!(off_corner(700, 981, s), (700, 981));
        assert_eq!(off_corner(700, 400, s), (700, 400));
    }
}

#[cfg(test)]
mod folder_tests {
    use super::*;

    unsafe extern "C" {
        fn CFURLCreateFileReferenceURL(allocator: *const std::ffi::c_void, url: CFURLRef, error: *mut *mut std::ffi::c_void) -> CFURLRef;
    }

    #[test]
    fn a_file_known_by_its_number_is_in_its_real_folder() {
        let dir = std::env::temp_dir().join(format!("oxidive folder ư {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a b.txt");
        std::fs::write(&file, "x").unwrap();
        let plain = CFURL::from_path(&file, false).unwrap();
        let number = unsafe {
            let r = CFURLCreateFileReferenceURL(std::ptr::null(), plain.as_concrete_TypeRef(), std::ptr::null_mut());
            assert!(!r.is_null());
            CFURL::wrap_under_create_rule(r)
        };
        assert!(number.get_string().to_string().contains("/.file/"), "as Finder tells it");
        // The disk may write ư in two parts; compare the plain ones.
        let ends = |u: &CFURL| folder_of(u).ends_with(&std::process::id().to_string()) && folder_of(u).starts_with("oxidive folder");
        assert!(ends(&plain) && ends(&number), "{:?}", folder_of(&number));
        std::fs::remove_file(&file).unwrap();
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(folder_of(&number), "", "gone: nothing made up");
    }
}

#[cfg(test)]
mod press_tests {
    use super::place_matters;

    #[test]
    fn a_press_on_a_drawing_needs_its_place() {
        for role in ["AXImage", "AXGroup", "AXWebArea"] {
            assert!(place_matters(role, (1512.0, 801.0)), "{role}");
            assert!(place_matters(role, (300.0, 40.0)), "{role}");
            assert!(!place_matters(role, (32.0, 32.0)), "{role}");
        }
        for role in ["AXButton", "AXLink", "AXCheckBox", "AXMenuItem", "AXPopUpButton", "AXRadioButton"] {
            assert!(!place_matters(role, (600.0, 300.0)), "{role}");
        }
    }
}
