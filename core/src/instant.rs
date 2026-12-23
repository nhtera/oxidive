//! Instant commands: short requests matched before any model call, in
//! English and Vietnamese. A match becomes ordinary actions that go through
//! the same safety gate and mode as the planner's. Anything that reads like a
//! task ("open Notes and write ...") is left to the planner.
use serde_json::{Value, json};

fn norm(s: &str) -> String {
    let t = s.trim().trim_end_matches(['.', '!', '?']).trim();
    let lower = t.to_lowercase();
    // Polite openings say nothing about the action.
    let mut out = lower.as_str();
    for p in ["please ", "làm ơn ", "hãy ", "giúp tôi ", "giúp mình "] {
        if let Some(r) = out.strip_prefix(p) {
            out = r.trim_start();
        }
    }
    out.to_string()
}

/// Words that make a phrase a task for the planner, not an instant command.
fn tasky(s: &str) -> bool {
    const WORDS: [&str; 14] = [" and ", " then ", " rồi ", " và ", " sau đó ", " with ", " to ", " into ", " in ", " trong ", " vào ", " cho ", " để ", " if "];
    s.contains(',') || s.contains(';') || WORDS.iter().any(|w| s.contains(w))
}

fn key(combo: &str) -> Vec<(String, Value)> {
    vec![("key".into(), json!({"combo": combo}))]
}

fn scroll(amount: i64) -> Vec<(String, Value)> {
    vec![("scroll".into(), json!({"label": "", "x": 500, "y": 500, "amount": amount}))]
}

fn number(s: &str) -> Option<i64> {
    s.split_whitespace().find_map(|w| w.parse::<i64>().ok()).map(|n| n.clamp(1, 30))
}

fn looks_like_url(s: &str) -> bool {
    let host = s.split('/').next().unwrap_or("");
    s.starts_with("http://") || s.starts_with("https://") || (host.contains('.') && !s.contains(' ') && host.rsplit('.').next().is_some_and(|tld| (2..=6).contains(&tld.len()) && tld.chars().all(|c| c.is_ascii_alphabetic())))
}

/// Whether an app of this name is installed in the usual places.
pub fn app_exists(name: &str) -> bool {
    let want = format!("{}.app", name.trim().to_lowercase());
    let home = std::env::var("HOME").unwrap_or_default();
    ["/Applications", "/System/Applications", "/System/Applications/Utilities", "/Applications/Utilities", &format!("{home}/Applications")]
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().to_lowercase() == want)
}

/// The whole request is one of these: a single key press in the front app.
fn shortcut(s: &str) -> Option<&'static str> {
    Some(match s {
        "page down" | "trang sau" | "xuống một trang" => "pagedown",
        "page up" | "trang trước" | "lên một trang" => "pageup",
        // "Tao tiếp" is how the Vietnamese recognizer spells it.
        "next tab" | "tab tiếp" | "tao tiếp" | "tab sau" | "tab kế" => "ctrl+tab",
        "previous tab" | "prev tab" | "tab trước" => "ctrl+shift+tab",
        "new tab" | "tab mới" | "mở tab mới" => "cmd+t",
        "close tab" | "đóng tab" => "cmd+w",
        // Heard as "sóng to" by the Vietnamese recognizer.
        "zoom in" | "phóng to" | "sóng to" => "cmd+=",
        "zoom out" | "thu nhỏ" => "cmd+-",
        "go back" | "back" | "quay lại" | "trở lại" => "cmd+[",
        "go forward" | "forward" | "tiến tới" => "cmd+]",
        "reload" | "refresh" | "tải lại" | "làm mới" => "cmd+r",
        "find" | "find on page" | "tìm trên trang" => "cmd+f",
        "undo" | "undo that" | "undo the last step" | "undo the last action" | "hoàn tác" | "hoàn tác bước vừa rồi" | "hoàn tác bước trước" | "hoàn tác thao tác vừa rồi" | "quay lại bước trước" => "cmd+z",
        "redo" | "redo that" => "cmd+shift+z",
        "copy" | "sao chép" => "cmd+c",
        "paste" | "dán" => "cmd+v",
        "select all" | "chọn tất cả" => "cmd+a",
        _ => return None,
    })
}

/// The same for the final words of a spoken request, where people add
/// "đi", "nhé" or "please". Only fixed phrases: a transcript is not sure
/// enough to type or to open things by.
pub fn spoken(text: &str) -> Option<&'static str> {
    let s = crate::nav::bare(text);
    shortcut(&s)
}

/// "Hoàn tác", "quay lại bước trước", "undo" and nothing else.
pub fn is_undo(text: &str) -> bool {
    spoken(text) == Some("cmd+z")
}

/// "Hoàn tất" said alone: how the Vietnamese recognizer often spells "hoàn
/// tác" (8 of 20 said quietly). It also means "finish", so the user is asked.
pub fn maybe_undo(text: &str) -> bool {
    matches!(crate::nav::bare(text).as_str(), "hoàn tất" | "hoàn tất bước vừa rồi" | "hoàn tất bước trước" | "hoàn tất thao tác vừa rồi")
}

/// The answer to that question.
pub fn yes(text: &str) -> bool {
    matches!(crate::nav::clean(text).trim_matches(|c: char| !c.is_alphanumeric()), "ừ" | "ừm" | "ờ" | "uh" | "đúng" | "đúng rồi" | "phải" | "có" | "vâng" | "dạ" | "yes" | "yeah" | "yep" | "ok" | "okay")
}

/// Whether this names one key or a chord the Mac knows.
fn a_key(combo: &str) -> bool {
    let mut parts: Vec<&str> = combo.split('+').collect();
    let main = parts.pop().unwrap_or("");
    let name = main.replace("arrow", "").replace(['_', '-'], "");
    let known = matches!(
        name.as_str(),
        "return" | "enter" | "tab" | "space" | "esc" | "escape" | "backspace" | "delete" | "up" | "down" | "left" | "right" | "pageup" | "pgup" | "pagedown" | "pgdn" | "home" | "end" | "slash" | "backslash" | "comma" | "period" | "dot" | "minus" | "hyphen" | "equal" | "equals" | "plus"
    ) || name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (1..=12).contains(&n))
        || main.chars().count() == 1;
    known && parts.iter().all(|m| matches!(*m, "cmd" | "command" | "meta" | "super" | "ctrl" | "control" | "alt" | "option" | "opt" | "shift"))
}

/// The actions for an instant command, or `None` to ask the planner.
pub fn parse(text: &str) -> Option<Vec<(String, Value)>> {
    let original = text.trim();
    let s = norm(text);
    if s.is_empty() || s.len() > 80 {
        return None;
    }
    // Typing keeps the user's own words and case.
    for p in ["type ", "gõ ", "nhập "] {
        if s.starts_with(p) {
            let words = original[original.char_indices().nth(p.chars().count()).map(|(i, _)| i).unwrap_or(original.len())..].trim();
            let quoted = words.len() > 1 && words.starts_with(['"', '“']) && words.ends_with(['"', '”']);
            let words = words.trim_matches('"').trim_matches('“').trim_matches('”');
            // "Gõ số 1 trong TextEdit", "gõ dòng “abc” vào ghi chú": where, or
            // which part, is not to be typed. The planner sorts that out.
            let w = format!(" {} ", norm(words));
            let place = [" trong ", " vào ", " ở ", " in ", " into ", " on "].iter().any(|p| w.contains(p));
            if words.contains(['"', '“', '”']) || (place && !quoted) {
                return None;
            }
            if !words.is_empty() {
                return Some(vec![("type_text".into(), json!({"text": words}))]);
            }
        }
    }
    if let Some(combo) = shortcut(&s) {
        return Some(key(combo));
    }
    if tasky(&format!(" {s} ")) {
        return None;
    }
    let down = ["scroll down", "cuộn xuống", "kéo xuống"].iter().any(|p| s.starts_with(p));
    let up = ["scroll up", "cuộn lên", "kéo lên"].iter().any(|p| s.starts_with(p));
    // "cuộn xuống cuối trang" names a place: five steps down are not it.
    if (down || up) && crate::nav::has_destination(&s) {
        return None;
    }
    if down || up {
        let steps = number(&s).unwrap_or(5) * if down { 1 } else { -1 };
        return Some(scroll(steps));
    }
    for p in ["press ", "nhấn ", "bấm phím "] {
        if let Some(k) = s.strip_prefix(p) {
            let k = k.trim();
            let k = [" một lần", " 1 lần", " once"].iter().find_map(|e| k.strip_suffix(e)).unwrap_or(k).replace(' ', "");
            // Anything else ("press Send", "nhấn nút Gửi") is not a key: the
            // planner reads it.
            return a_key(&k).then(|| key(&k));
        }
    }
    for p in ["open ", "mở ", "launch "] {
        if let Some(target) = s.strip_prefix(p) {
            let t = target.trim();
            if t.is_empty() || t.split_whitespace().count() > 3 {
                return None;
            }
            if looks_like_url(t) {
                let url = if t.starts_with("http") { t.to_string() } else { format!("https://{t}") };
                return Some(vec![("open_url".into(), json!({"url": url}))]);
            }
            // Only a name that is an installed app: "open Appearance" means a
            // page somewhere, which is the planner's job.
            let name = original[original.len() - target.len()..].trim();
            return app_exists(name).then(|| vec![("open_app".into(), json!({"name": name}))]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(t: &str) -> Option<(String, Value)> {
        parse(t).map(|v| v[0].clone())
    }

    #[test]
    fn short_requests_become_actions_in_english_and_vietnamese() {
        assert_eq!(first("scroll down"), Some(("scroll".into(), json!({"label": "", "x": 500, "y": 500, "amount": 5}))));
        assert_eq!(first("Cuộn lên 10").unwrap().1["amount"], -10);
        assert_eq!(first("next tab").unwrap().1["combo"], "ctrl+tab");
        assert_eq!(first("Quay lại").unwrap().1["combo"], "cmd+[");
        assert_eq!(first("press cmd + t").unwrap().1["combo"], "cmd+t");
        assert_eq!(first("bấm phím Enter một lần").unwrap().1["combo"], "enter");
        assert_eq!(first("press page down").unwrap().1["combo"], "pagedown");
        assert_eq!(first("press arrow up once").unwrap().1["combo"], "arrowup");
        for words in ["press Send", "nhấn gửi", "press the blue button", "bấm phím cách hai lần", "press cmd+send"] {
            assert_eq!(first(words), None, "{words}");
        }
        if app_exists("Safari") {
            assert_eq!(first("open Safari"), Some(("open_app".into(), json!({"name": "Safari"}))));
        }
        if app_exists("Notes") {
            assert_eq!(first("mở Notes").unwrap().1["name"], "Notes");
        }
        assert!(first("open Appearance").is_none(), "not an app: the planner decides");
        assert_eq!(first("open github.com/trending").unwrap().1["url"], "https://github.com/trending");
        assert_eq!(first("Type Hello, World"), Some(("type_text".into(), json!({"text": "Hello, World"}))));
        assert_eq!(first("gõ xin chào"), Some(("type_text".into(), json!({"text": "xin chào"}))));
        for t in ["Gõ số 1 trong TextEdit", "gõ dòng “để hoàn tác” trong TextEdit", "nhập tên vào ô tìm kiếm", "type hello in Notes"] {
            assert!(parse(t).is_none(), "{t}: the place is not typed");
        }
        assert_eq!(first("gõ “tôi ở trong nhà”"), Some(("type_text".into(), json!({"text": "tôi ở trong nhà"}))));
        assert_eq!(first("please zoom in"), Some(("key".into(), json!({"combo": "cmd+="}))));
    }

    #[test]
    fn a_spoken_shortcut_is_the_whole_request() {
        for (t, k) in [("Hoàn tác.", "cmd+z"), ("hoàn tác đi", "cmd+z"), ("Undo.", "cmd+z"), ("undo that please", "cmd+z"), ("làm ơn hoàn tác giúp mình", "cmd+z"), ("Redo", "cmd+shift+z"), ("tab tiếp", "ctrl+tab"), ("Tao tiếp", "ctrl+tab"), ("Chọn tất cả nhé", "cmd+a")] {
            assert_eq!(spoken(t), Some(k), "{t}");
        }
        for t in [
            "hoàn tất", "hoàn tác đoạn vừa dán rồi lưu lại", "undo the last three changes", "không hoàn tác", "đừng hoàn tác", "don't undo", "how do I undo this", "hoàn tác là gì", "undo and save", "copy the title", "sao chép tiêu đề", "dán vào ghi chú", "type hello", "press return", "open Notes", "nút hoàn tác ở đâu",
            "undo, undo", "", "đi",
        ] {
            assert_eq!(spoken(t), None, "{t}");
        }
    }

    #[test]
    fn tasks_go_to_the_planner() {
        for t in ["open Notes and write a list", "mở Safari rồi tìm thời tiết", "scroll down to the comments, then like it", "open the settings for Wi-Fi in System Settings", "what is on my screen", "click Send"] {
            assert!(parse(t).is_none(), "{t}");
        }
    }
}
