//! Text sent straight to one process. What goes out the usual way lands in
//! whatever window is in front when it arrives: a window that comes up in the
//! middle of a long text gets the pieces already on their way. What is sent to
//! a process stays with it.
use std::ffi::c_void;

const RETURN: u16 = 36;
const TAB: u16 = 48;

unsafe extern "C" {
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> *mut c_void;
    fn CGEventKeyboardSetUnicodeString(event: *mut c_void, len: std::ffi::c_ulong, text: *const u16);
    fn CGEventSetFlags(event: *mut c_void, flags: u64);
    fn CGEventPostToPid(pid: i32, event: *mut c_void);
    fn CFRelease(cf: *const c_void);
}

/// One key event: its key, whether it goes down, and the text it carries.
type Stroke = (u16, bool, Vec<u16>);

/// The events for a text: at most 20 units each, the most one carries, and a
/// line end or a tab as its key.
pub fn strokes(text: &str) -> Vec<Stroke> {
    let (mut out, mut held): (Vec<Stroke>, Vec<u16>) = (Vec::new(), Vec::new());
    let mut end = |held: &mut Vec<u16>| {
        if !held.is_empty() {
            let t = std::mem::take(held);
            out.push((0, true, t));
        }
    };
    for c in text.chars() {
        let mut b = [0; 2];
        let units = c.encode_utf16(&mut b);
        if matches!(c, '\n' | '\r' | '\t') || held.len() + units.len() > 20 {
            end(&mut held);
        }
        held.extend_from_slice(units);
        if matches!(c, '\n' | '\r' | '\t') {
            end(&mut held);
        }
    }
    end(&mut held);
    out.into_iter()
        .flat_map(|s| {
            let key = match s.2[..] {
                [10 | 13] => RETURN,
                [9] => TAB,
                _ => return vec![s],
            };
            vec![(key, true, Vec::new()), (key, false, Vec::new())]
        })
        .collect()
}

/// False when an event could not be made: nothing after it was sent.
pub fn text(pid: i32, text: &str) -> bool {
    for (key, down, units) in strokes(text) {
        unsafe {
            let e = CGEventCreateKeyboardEvent(std::ptr::null(), key, down);
            if e.is_null() {
                return false;
            }
            if !units.is_empty() {
                CGEventKeyboardSetUnicodeString(e, units.len() as _, units.as_ptr());
            }
            // Whatever the user holds down is not part of the text.
            CGEventSetFlags(e, 0);
            CGEventPostToPid(pid, e);
            CFRelease(e);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_goes_out_once_and_in_order() {
        let t = "Chào Lan, cảm ơn bạn 🌿 đã gửi cây.\n\n\tHẹn chủ nhật nhé, mang theo chậu và đất.\r";
        let s = strokes(t);
        assert!(s.iter().all(|s| s.2.len() <= 20));
        assert!(s.iter().all(|s| s.2.is_empty() == (s.0 != 0) && (s.1 || s.0 != 0)));
        let back: String = s.iter().filter(|s| s.1).map(|s| match s.0 { RETURN => "\n".into(), TAB => "\t".into(), _ => String::from_utf16(&s.2).expect("no letter cut in two") }).collect();
        assert_eq!(back, t.replace('\r', "\n"));
    }

    /// By hand: OXIDIVE_TEST_PID and OXIDIVE_TEST_OUT name a process that
    /// writes down the keys it gets, without a window or the front.
    #[test]
    #[ignore = "sends keys to the process named"]
    fn a_process_that_is_not_in_front_gets_the_whole_text() {
        let pid = std::env::var("OXIDIVE_TEST_PID").unwrap().parse().unwrap();
        let t: String = (1..=60).map(|i| format!("Dòng {i}: câu lạc bộ làm vườn họp chủ nhật 🌿, mỗi người mang một chậu.\n\t")).collect();
        for p in crate::desktop::pieces(&t) {
            assert!(super::text(pid, p));
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
        // It keeps what earlier runs sent.
        assert!(std::fs::read_to_string(std::env::var("OXIDIVE_TEST_OUT").unwrap()).unwrap().ends_with(&t));
    }
}
