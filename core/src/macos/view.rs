//! A row that its list has scrolled out of view keeps a place in
//! Accessibility: below or above the list, where a click hits whatever is
//! there. Here such a control is found out by the scroll areas around it and
//! scrolled into view before the click.
use super::*;
use crate::desktop::View;
use core_foundation::base::CFRange;
use core_foundation::number::{CFNumber, CFNumberRef};
use std::time::{Duration, Instant};

type Rect = [f64; 4];

const ALL: Rect = [-1e6, -1e6, 2e6, 2e6];

struct Found {
    el: CFType,
    at: Rect,
    /// What the scroll areas around it let through.
    seen: Rect,
    /// The nearest scroll area.
    area: Option<CFType>,
}

fn clip(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a[0].max(b[0]), a[1].max(b[1]));
    [x, y, ((a[0] + a[2]).min(b[0] + b[2]) - x).max(0.0), ((a[1] + a[3]).min(b[1] + b[3]) - y).max(0.0)]
}

fn middle_in(at: Rect, seen: Rect) -> bool {
    let (x, y) = (at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
    x >= seen[0] && x <= seen[0] + seen[2] && y >= seen[1] && y <= seen[1] + seen[3]
}

/// The part of a control that can be clicked: all of it when its middle
/// shows, the part that shows when that is most of its height (a row wider
/// than its list), None when it is out of view.
fn shown(at: Rect, seen: Rect) -> Option<Rect> {
    if middle_in(at, seen) {
        return Some(at);
    }
    let c = clip(at, seen);
    (c[3] >= at[3] * 0.6 && c[2] >= at[2].min(12.0) && c[2] > 0.0).then_some(c)
}

/// What an element lets through of what is in it. What opens over the window
/// is not cut off by the list it belongs to. A menu or a list in a web page
/// scrolls by itself, with no scroll area around its items.
fn through(role: &str, at: Rect, seen: Rect) -> Rect {
    let real = at[2] > 0.0 && at[3] > 0.0;
    match role {
        "AXScrollArea" | "AXList" if real => clip(at, seen),
        "AXMenu" if real => at,
        "AXSheet" | "AXPopover" | "AXWindow" | "AXMenu" => ALL,
        _ => seen,
    }
}

/// Where to put a scroll bar (0 to 1) so that `at` comes to the middle of
/// `area`, when the content is `long` points high.
fn bar_for(now: f64, at: Rect, area: Rect, long: f64) -> Option<f64> {
    let room = long - area[3];
    (room > 1.0).then(|| (now + (at[1] + at[3] / 2.0 - area[1] - area[3] / 2.0) / room).clamp(0.0, 1.0))
}

unsafe fn frame(e: AXUIElementRef) -> Option<Rect> {
    unsafe {
        let p = pair_attr(e, "AXPosition", kAXValueTypeCGPoint)?;
        let s = pair_attr(e, "AXSize", kAXValueTypeCGSize)?;
        Some([p.a, p.b, s.a, s.b])
    }
}

/// The element of this role, name and, if given, place; None too when there
/// are two and no place tells them apart.
unsafe fn find(win: &CFType, el: &Element, place: bool) -> Option<Found> {
    let end = Instant::now() + Duration::from_millis(350);
    let mut stack = vec![(win.clone(), ALL, None::<CFType>)];
    let mut hit: Option<Found> = None;
    let mut budget = 3000;
    while let Some((node, seen, area)) = stack.pop() {
        if budget == 0 || Instant::now() > end {
            // Not all was looked at: only an exact place is sure.
            return None;
        }
        budget -= 1;
        let e = node.as_CFTypeRef() as AXUIElementRef;
        let Some(v) = (unsafe { read_multi(e) }) else { continue };
        let role = text_of(&v[0]);
        let (p, s) = (pair_of(&v[4], kAXValueTypeCGPoint), pair_of(&v[5], kAXValueTypeCGSize));
        let at = [p.a, p.b, s.a, s.b];
        let same_place = (at[0] - el.x).abs() < 1.5 && (at[1] - el.y).abs() < 1.5 && (at[2] - el.w).abs() < 1.5 && (at[3] - el.h).abs() < 1.5;
        if role == el.role && (same_place || !place) && unsafe { describe_from(e, &v) }.name == el.name {
            if place {
                return Some(Found { el: node, at, seen, area });
            }
            if hit.is_some() {
                return None;
            }
            hit = Some(Found { el: node.clone(), at, seen, area: area.clone() });
        }
        // A page's plain list (bullets, a row of links) does not scroll, and
        // what drops down from it stands outside of it.
        let plain = role == "AXList" && matches!(unsafe { string_attr(e, "AXSubrole") }.as_str(), "AXContentList" | "AXDefinitionList" | "AXDescriptionList");
        let seen = if plain { seen } else { through(&role, at, seen) };
        let area = match role.as_str() {
            "AXScrollArea" if at[2] > 0.0 && at[3] > 0.0 => Some(node.clone()),
            "AXSheet" | "AXPopover" | "AXWindow" | "AXMenu" => None,
            _ => area,
        };
        if let Some(c) = v[6].as_ref().filter(|c| c.instance_of::<CFArray>()) {
            let c: CFArray<CFType> = unsafe { CFArray::wrap_under_get_rule(c.as_CFTypeRef() as CFArrayRef) };
            let from = stack.len();
            stack.extend(c.iter().map(|c| (c.clone(), seen, area.clone())));
            stack[from..].reverse();
        }
    }
    hit
}

/// Its place once it stands still: some lists scroll smoothly.
unsafe fn settled(e: AXUIElementRef) -> Option<Rect> {
    let t = Instant::now();
    let mut last = unsafe { frame(e) }?;
    let mut same = 0;
    while same < 2 && t.elapsed() < Duration::from_millis(700) {
        std::thread::sleep(Duration::from_millis(30));
        let now = unsafe { frame(e) }?;
        same = if (now[1] - last[1]).abs() < 1.0 { same + 1 } else { 0 };
        last = now;
    }
    Some(last)
}

pub(super) unsafe fn bring(win: &CFType, el: &Element, mut may: impl FnMut(f64, f64) -> bool) -> View {
    let place = |r: Rect| Element { x: r[0], y: r[1], w: r[2], h: r[3], ..el.clone() };
    unsafe {
        let Some(mut f) = find(win, el, true) else { return View::Seen };
        match shown(f.at, f.seen) {
            Some(r) if r == f.at => return View::Seen,
            Some(r) => return View::Moved(place(r)),
            None => {}
        }
        // Scrolling is input for that list: the same gate as a wheel turn there.
        if f.seen[2] > 0.0 && !may(f.seen[0] + f.seen[2] / 2.0, f.seen[1] + f.seen[3] / 2.0) {
            return View::Hidden;
        }
        for way in 0..3 {
            let e = f.el.as_CFTypeRef() as AXUIElementRef;
            let did = if way == 0 { ask(&f) } else { f.area.as_ref().is_some_and(|a| turn(a.as_CFTypeRef() as AXUIElementRef, f.at)) };
            if !did {
                continue;
            }
            // A list may make its rows anew while it scrolls.
            f = match settled(e) {
                Some(at) => Found { at, ..f },
                None => match find(win, el, false) {
                    Some(n) => n,
                    None => return View::Hidden,
                },
            };
            if let Some(r) = shown(f.at, f.seen) {
                return View::Moved(place(r));
            }
        }
        View::Hidden
    }
}

/// Ask the control, or the row it is in, to show itself.
unsafe fn ask(f: &Found) -> bool {
    unsafe {
        let mut el = f.el.clone();
        for _ in 0..4 {
            let e = el.as_CFTypeRef() as AXUIElementRef;
            if string_attr(e, "AXRole") == "AXScrollArea" {
                return false;
            }
            if has_action(e, "AXScrollToVisible") {
                return AXUIElementPerformAction(e, CFString::new("AXScrollToVisible").as_concrete_TypeRef()) == kAXErrorSuccess;
            }
            let Some(p) = copy_attr(e, "AXParent") else { return false };
            el = p;
        }
        false
    }
}

/// Set the scroll bar so that `at` comes to the middle of the area.
unsafe fn turn(area: AXUIElementRef, at: Rect) -> bool {
    unsafe {
        let Some(bar) = copy_attr(area, "AXVerticalScrollBar") else { return false };
        let bar = bar.as_CFTypeRef() as AXUIElementRef;
        let Some(now) = copy_attr(bar, "AXValue").filter(|v| v.instance_of::<CFNumber>()) else { return false };
        let now = CFNumber::wrap_under_get_rule(now.as_CFTypeRef() as CFNumberRef).to_f64().unwrap_or(0.0);
        let Some(around) = frame(area) else { return false };
        let Some(c) = copy_attr(area, "AXChildren").filter(|c| c.instance_of::<CFArray>()) else { return false };
        let c: CFArray<CFType> = CFArray::wrap_under_get_rule(c.as_CFTypeRef() as CFArrayRef);
        let long = c.iter().filter(|c| string_attr(c.as_CFTypeRef() as AXUIElementRef, "AXRole") != "AXScrollBar").filter_map(|c| frame(c.as_CFTypeRef() as AXUIElementRef)).map(|r| r[3]).fold(0.0, f64::max);
        let Some(to) = bar_for(now, at, around, long) else { return false };
        AXUIElementSetAttributeValue(bar, CFString::new("AXValue").as_concrete_TypeRef(), CFNumber::from(to).as_CFTypeRef()) == kAXErrorSuccess
    }
}

/// Select all the text of a field, checked by reading the selection back.
pub(super) unsafe fn select_all(e: AXUIElementRef) -> bool {
    unsafe {
        let role = string_attr(e, "AXRole");
        if string_attr(e, "AXSubrole") == "AXSecureTextField" || !matches!(role.as_str(), "AXTextField" | "AXComboBox" | "AXSearchField") {
            return false;
        }
        let value = string_attr(e, "AXValue");
        // It holds more than it tells: the rest would stay unselected.
        if crate::desktop::cut_short(&value) {
            return false;
        }
        let long = value.encode_utf16().count() as isize;
        let all = CFRange { location: 0, length: long };
        let v = accessibility_sys::AXValueCreate(accessibility_sys::kAXValueTypeCFRange, &all as *const CFRange as *const std::ffi::c_void);
        if v.is_null() {
            return false;
        }
        let v = CFType::wrap_under_create_rule(v as CFTypeRef);
        if AXUIElementSetAttributeValue(e, CFString::new("AXSelectedTextRange").as_concrete_TypeRef(), v.as_CFTypeRef()) != kAXErrorSuccess {
            return false;
        }
        let Some(got) = copy_attr(e, "AXSelectedTextRange") else { return false };
        let mut r = CFRange { location: -1, length: -1 };
        AXValueGetValue(got.as_CFTypeRef() as AXValueRef, accessibility_sys::kAXValueTypeCFRange, &mut r as *mut CFRange as *mut std::ffi::c_void) && (r.location, r.length) == (0, long)
    }
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCopyParameterizedAttributeValue(el: AXUIElementRef, attr: CFStringRef, param: CFTypeRef, out: *mut CFTypeRef) -> i32;
}

/// What a field holds. One that tells only its first part is asked for its
/// text up to the cursor, which stands at the end of what was typed.
pub(super) unsafe fn whole_value(e: AXUIElementRef) -> String {
    unsafe {
        let told = string_attr(e, "AXValue");
        if !crate::desktop::cut_short(&told) {
            return told;
        }
        let Some(at) = copy_attr(e, "AXSelectedTextRange") else { return told };
        let mut r = CFRange { location: 0, length: 0 };
        if !AXValueGetValue(at.as_CFTypeRef() as AXValueRef, accessibility_sys::kAXValueTypeCFRange, &mut r as *mut CFRange as *mut std::ffi::c_void) {
            return told;
        }
        let up_to = CFRange { location: 0, length: r.location + r.length };
        let v = accessibility_sys::AXValueCreate(accessibility_sys::kAXValueTypeCFRange, &up_to as *const CFRange as *const std::ffi::c_void);
        if up_to.length <= 0 || v.is_null() {
            return told;
        }
        let v = CFType::wrap_under_create_rule(v as CFTypeRef);
        let mut out: CFTypeRef = std::ptr::null();
        if AXUIElementCopyParameterizedAttributeValue(e, CFString::new("AXStringForRange").as_concrete_TypeRef(), v.as_CFTypeRef(), &mut out) != kAXErrorSuccess || out.is_null() {
            return told;
        }
        let got = CFType::wrap_under_create_rule(out);
        if !got.instance_of::<CFString>() {
            return told;
        }
        longer(told, CFString::wrap_under_get_rule(got.as_CFTypeRef() as CFStringRef).to_string())
    }
}

/// The longer reading of the same text; another text is not taken for it.
fn longer(told: String, got: String) -> String {
    let start = |t: &str| t.chars().filter(|c| !c.is_whitespace()).take(400).collect::<String>();
    if got.len() > told.len() && start(&got) == start(&told) { got } else { told }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_longer_reading_of_the_same_text_is_taken() {
        let told = "Line one\nLine two ".repeat(60);
        let more = told.replace('\n', "") + &"and the end, which only the range tells. ".repeat(3);
        assert_eq!(longer(told.clone(), more.clone()), more);
        assert_eq!(longer(told.clone(), "Another page. ".repeat(200)), told);
        assert_eq!(longer(told.clone(), told[..40].to_string()), told);
    }

    #[test]
    fn a_row_is_shown_cut_off_or_out_of_view() {
        let list = [100.0, 100.0, 200.0, 100.0];
        assert_eq!(shown([100.0, 120.0, 200.0, 20.0], list), Some([100.0, 120.0, 200.0, 20.0]));
        // Below the list, and only its edge showing.
        assert_eq!(shown([100.0, 260.0, 200.0, 20.0], list), None);
        assert_eq!(shown([100.0, 195.0, 200.0, 20.0], list), None);
        // Wider than the list: the part that shows.
        assert_eq!(shown([100.0, 120.0, 900.0, 20.0], list), Some([100.0, 120.0, 200.0, 20.0]));
        // No scroll area around it.
        assert_eq!(shown([-50.0, 5.0, 20.0, 20.0], ALL), Some([-50.0, 5.0, 20.0, 20.0]));
    }

    #[test]
    fn an_item_scrolled_out_of_its_menu_is_out_of_view() {
        let (menu, item) = ([760.0, 270.0, 140.0, 240.0], [760.0, 180.0, 140.0, 27.0]);
        for role in ["AXMenu", "AXList", "AXScrollArea"] {
            assert_eq!(shown(item, through(role, menu, ALL)), None, "{role}");
            assert_eq!(shown([760.0, 300.0, 140.0, 27.0], through(role, menu, ALL)), Some([760.0, 300.0, 140.0, 27.0]), "{role}");
        }
        // One that opens over a list is not cut off by it, nor is one that
        // tells no size.
        assert_eq!(through("AXMenu", menu, [0.0, 0.0, 10.0, 10.0]), menu);
        assert_eq!(through("AXMenu", [0.0; 4], menu), ALL);
        assert_eq!(through("AXGroup", item, menu), menu);
    }

    #[test]
    fn the_scroll_bar_goes_where_the_row_is_in_the_middle() {
        // A 1000-point list in a 100-point area, at the top; a row at 500.
        assert_eq!(bar_for(0.0, [0.0, 590.0, 10.0, 20.0], [0.0, 100.0, 10.0, 100.0], 1000.0), Some(0.5));
        assert_eq!(bar_for(0.5, [0.0, 100.0 - 440.0, 10.0, 20.0], [0.0, 100.0, 10.0, 100.0], 1000.0), Some(0.0));
        assert_eq!(bar_for(0.0, [0.0, 590.0, 10.0, 20.0], [0.0, 100.0, 10.0, 100.0], 100.0), None);
    }

    /// `VIEW_PID=<pid of a test app with a long list> VIEW_ROW=<name>`: finds
    /// the row in that app only and scrolls it into view. No click, no keys.
    #[test]
    #[ignore = "needs a test app"]
    fn a_real_list_is_scrolled() {
        let pid: i32 = std::env::var("VIEW_PID").unwrap().parse().unwrap();
        let name = std::env::var("VIEW_ROW").unwrap();
        unsafe {
            let app = CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid) as CFTypeRef);
            let win = copy_attr(app.as_CFTypeRef() as AXUIElementRef, "AXWindows").unwrap();
            let win: CFArray<CFType> = CFArray::wrap_under_get_rule(win.as_CFTypeRef() as CFArrayRef);
            let win = win.iter().next().unwrap().clone();
            let mut all = Vec::new();
            walk_into(win.as_CFTypeRef() as AXUIElementRef, &mut all, &mut 3000, Instant::now() + Duration::from_secs(2), Walk::MultiDfs);
            let el = all.iter().find(|e| e.name == name).unwrap_or_else(|| panic!("no {name}")).clone();
            let f = find(&win, &el, true).unwrap();
            println!("{} {:?} seen through {:?}", el.role, f.at, f.seen);
            let t = Instant::now();
            let r = bring(&win, &el, |_, _| true);
            println!("{r:?} in {} ms", t.elapsed().as_millis());
            if let View::Moved(n) = r {
                let f = find(&win, &n, true).unwrap();
                assert!(middle_in(f.at, f.seen), "{:?} {:?}", f.at, f.seen);
            }
        }
    }
}
