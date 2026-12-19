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
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};

use crate::desktop::Desktop;
use crate::target::Element;
use crate::vision::Frame;

pub struct MacDesktop {
    monitor: xcap::Monitor,
    enigo: Enigo,
}

pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

pub fn screen_recording_allowed() -> bool {
    unsafe { CGPreflightScreenCaptureAccess() }
}

impl MacDesktop {
    pub fn open() -> Result<Self> {
        let monitor = xcap::Monitor::all()?.into_iter().find(|m| m.is_primary().unwrap_or(false)).context("no primary monitor")?;
        let enigo = Enigo::new(&Settings::default()).map_err(|e| anyhow!("input: {e}"))?;
        Ok(Self { monitor, enigo })
    }
}

impl MacDesktop {
    /// Move the pointer and wait until it has arrived: a click goes where
    /// the pointer is at that moment, and the move lands asynchronously.
    fn move_to(&mut self, x: i32, y: i32) -> Result<()> {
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

impl Desktop for MacDesktop {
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
        let s = ax_snapshot(pid);
        (s.elements, s.window, s.truncated)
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

    fn focused_value(&mut self) -> Option<String> {
        unsafe {
            let app = front_app_element().ok()?;
            let el = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedUIElement")?;
            let el = el.as_CFTypeRef() as AXUIElementRef;
            if string_attr(el, "AXRole") == "AXSecureTextField" || string_attr(el, "AXSubrole") == "AXSecureTextField" {
                return None;
            }
            Some(string_attr(el, "AXValue"))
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
        self.enigo.button(Button::Left, Direction::Click).map_err(|e| anyhow!("{e}"))?;
        Ok(())
    }


    fn click_with(&mut self, x: i32, y: i32, right: bool, count: u32) -> Result<()> {
        self.move_to(x, y)?;
        let b = if right { Button::Right } else { Button::Left };
        for _ in 0..count.max(1) {
            // enigo counts presses inside the system double-click interval,
            // so the app sees a real double click.
            self.enigo.button(b, Direction::Click).map_err(|e| anyhow!("{e}"))?;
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
            if let Err(e) = self.enigo.button(b, Direction::Click) {
                r = Err(anyhow!("{e}"));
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
        self.enigo.scroll(dx, Axis::Horizontal).map_err(|e| anyhow!("{e}"))
    }

    fn mouse_button(&mut self, x: i32, y: i32, down: bool) -> Result<()> {
        if down {
            self.move_to(x, y)?;
            self.enigo.button(Button::Left, Direction::Press).map_err(|e| anyhow!("{e}"))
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
        self.enigo.button(Button::Left, Direction::Press).map_err(|e| anyhow!("{e}"))?;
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
        self.enigo.text(text).map_err(|e| anyhow!("{e}"))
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

    fn set_value(&mut self, x: f64, y: f64, value: f64) -> Result<Option<f64>> {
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
        self.enigo.button(Button::Left, Direction::Press).map_err(|e| anyhow!("{e}"))?;
        std::thread::sleep(std::time::Duration::from_millis(40));
        // Each segment in small steps, so canvases see a smooth line.
        let mut at = (x0, y0);
        for &(x, y) in &pts[1..] {
            let n = (((x - at.0).abs().max((y - at.1).abs())) / 6).clamp(1, 60);
            for i in 1..=n {
                let _ = self.enigo.move_mouse(at.0 + (x - at.0) * i / n, at.1 + (y - at.1) * i / n, Coordinate::Abs);
                std::thread::sleep(std::time::Duration::from_millis(6));
            }
            at = (x, y);
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
        self.enigo.button(Button::Left, Direction::Release).map_err(|e| anyhow!("{e}"))
    }

    fn choose_menu(&mut self, path: &[String]) -> Result<std::result::Result<(), Vec<String>>> {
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

    fn focus_field(&mut self, x: f64, y: f64) -> Result<bool> {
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

    fn window_title(&mut self) -> Option<String> {
        unsafe {
            let app = front_app_element().ok()?;
            let w = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXFocusedWindow")?;
            let t = string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXTitle");
            (!t.is_empty()).then_some(t)
        }
    }

    fn undo_in(&mut self, app: &str, window: &str) -> Result<()> {
        let pid = pid_of(app).with_context(|| format!("{app} is not running"))?;
        unsafe {
            let a = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let a = a.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(a, 1.0);
            // Bring the exact window forward inside its app.
            if !window.is_empty() {
                if let Some(ws) = copy_attr(a, "AXWindows").filter(|v| v.instance_of::<CFArray>()) {
                    let arr: CFArray<CFType> = CFArray::wrap_under_get_rule(ws.as_CFTypeRef() as CFArrayRef);
                    let found = arr.iter().find(|w| string_attr(w.as_CFTypeRef() as AXUIElementRef, "AXTitle") == window);
                    let Some(w) = found else { bail!("the window {window:?} is gone") };
                    let w = w.as_CFTypeRef() as AXUIElementRef;
                    AXUIElementPerformAction(w, CFString::new("AXRaise").as_concrete_TypeRef());
                    let yes = core_foundation::boolean::CFBoolean::true_value();
                    AXUIElementSetAttributeValue(w, CFString::new("AXMain").as_concrete_TypeRef(), yes.as_CFTypeRef());
                }
            }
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
        // Move the scroll area's own scroll bar through Accessibility first:
        // it reaches the right list whatever the pointer and focus are doing.
        if unsafe { ax_scroll(x as f64, y as f64, dy) } {
            return Ok(());
        }
        // Wait for the pointer to arrive, so the wheel goes to the right
        // list and the run does not take its late arrival for the user.
        self.move_to(x, y)?;
        self.enigo.scroll(dy, Axis::Vertical).map_err(|e| anyhow!("{e}"))
    }

    fn open_app(&mut self, name: &str) -> Result<()> {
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
        for m in &mods {
            self.enigo.key(*m, Direction::Press).map_err(|e| anyhow!("{e}"))?;
        }
        let r = match hold {
            Press::Click => self.enigo.key(main, Direction::Click).map_err(|e| anyhow!("{e}")),
            Press::Down => self.enigo.key(main, Direction::Press).map_err(|e| anyhow!("{e}")),
            Press::Up => self.enigo.key(main, Direction::Release).map_err(|e| anyhow!("{e}")),
            Press::Hold(ms) => {
                let r = self.enigo.key(main, Direction::Press).map_err(|e| anyhow!("{e}"));
                std::thread::sleep(std::time::Duration::from_millis(ms));
                let _ = self.enigo.key(main, Direction::Release);
                r
            }
        };
        for m in mods.iter().rev() {
            let _ = self.enigo.key(*m, Direction::Release);
        }
        r
    }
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

/// Pid of the frontmost app, from `lsappinfo` (part of macOS).
fn front_pid() -> Result<i32> {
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
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Pair {
    a: f64,
    b: f64,
}

/// The frontmost app's element: the system-wide read, else by pid (the
/// system-wide read can fail, seen on macOS 15 with Chrome in front).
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
    let path = std::process::Command::new("ps").args(["-p", &pid.to_string(), "-o", "comm="]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let bundle = path.find(".app/").map(|i| &path[..i + 4]).unwrap_or("");
    let chromium = ["Google Chrome", "Chromium", "Brave Browser", "Microsoft Edge", "Arc.app", "Vivaldi", "Opera"].iter().any(|n| path.contains(n));
    let electron = !bundle.is_empty() && std::path::Path::new(bundle).join("Contents/Frameworks/Electron Framework.framework").exists();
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
unsafe fn walk_app(app: AXUIElementRef, out: &mut Vec<Element>) {
    unsafe {
        AXUIElementSetMessagingTimeout(app, 0.25);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
        let mut budget = 3000usize;
        let window = copy_attr(app, "AXFocusedWindow").or_else(|| copy_attr(app, "AXMainWindow"));
        match &window {
            Some(w) => collect(w.as_CFTypeRef() as AXUIElementRef, out, &mut budget, deadline),
            None => collect(app, out, &mut budget, deadline),
        }
        if window.is_some() {
            if let Some(menu) = copy_attr(app, "AXMenuBar") {
                let mut menu_budget = 400usize;
                let menu_deadline = std::time::Instant::now() + std::time::Duration::from_millis(80);
                collect(menu.as_CFTypeRef() as AXUIElementRef, out, &mut menu_budget, menu_deadline);
            }
        }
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
    let t = std::time::Instant::now();
    let mut out = Vec::new();
    let mut truncated = false;
    let mut window_el = None;
    unsafe {
        if AXIsProcessTrusted() {
            let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let a = app.as_CFTypeRef() as AXUIElementRef;
            AXUIElementSetMessagingTimeout(a, 0.25);
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(350);
            let mut budget = 3000usize;
            let window = copy_attr(a, "AXFocusedWindow").or_else(|| copy_attr(a, "AXMainWindow"));
            match &window {
                Some(w) => {
                    window_el = Some(describe(w.as_CFTypeRef() as AXUIElementRef));
                    collect(w.as_CFTypeRef() as AXUIElementRef, &mut out, &mut budget, deadline)
                }
                None => collect(a, &mut out, &mut budget, deadline),
            }
            truncated = budget == 0 || std::time::Instant::now() > deadline;
            if window.is_some() {
                if let Some(menu) = copy_attr(a, "AXMenuBar") {
                    let mut menu_budget = 400usize;
                    let menu_deadline = std::time::Instant::now() + std::time::Duration::from_millis(80);
                    collect(menu.as_CFTypeRef() as AXUIElementRef, &mut out, &mut menu_budget, menu_deadline);
                }
            }
        }
    }
    AxSnap { elements: out, truncated, ms: t.elapsed().as_secs_f64() * 1000.0, window: window_el }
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
fn pid_of(app: &str) -> Option<i32> {
    let out = std::process::Command::new("lsappinfo").args(["info", "-only", "pid", app]).output().ok()?;
    String::from_utf8_lossy(&out.stdout).rsplit('=').next().and_then(|v| v.trim().parse().ok())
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
        if !e.name.is_empty() && e.w > 0.0 && e.h > 0.0 && e.name.len() <= 80 {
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
