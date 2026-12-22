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
            let words = words.trim_matches('"').trim_matches('“').trim_matches('”');
            if !words.is_empty() {
                return Some(vec![("type_text".into(), json!({"text": words}))]);
            }
        }
    }
    let combo = match s.as_str() {
        "page down" | "trang sau" | "xuống một trang" => "pagedown",
        "page up" | "trang trước" | "lên một trang" => "pageup",
        "next tab" | "tab tiếp" | "tab sau" | "tab kế" => "ctrl+tab",
        "previous tab" | "prev tab" | "tab trước" => "ctrl+shift+tab",
        "new tab" | "tab mới" | "mở tab mới" => "cmd+t",
        "close tab" | "đóng tab" => "cmd+w",
        "zoom in" | "phóng to" => "cmd+=",
        "zoom out" | "thu nhỏ" => "cmd+-",
        "go back" | "back" | "quay lại" | "trở lại" => "cmd+[",
        "go forward" | "forward" | "tiến tới" => "cmd+]",
        "reload" | "refresh" | "tải lại" | "làm mới" => "cmd+r",
        "find" | "find on page" | "tìm trên trang" => "cmd+f",
        "undo" | "hoàn tác" => "cmd+z",
        "copy" | "sao chép" => "cmd+c",
        "paste" | "dán" => "cmd+v",
        "select all" | "chọn tất cả" => "cmd+a",
        _ => "",
    };
    if !combo.is_empty() {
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
            let k = k.trim().replace(' ', "");
            if !k.is_empty() && k.len() <= 24 {
                return Some(key(&k));
            }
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
        assert_eq!(first("please zoom in"), Some(("key".into(), json!({"combo": "cmd+="}))));
    }

    #[test]
    fn tasks_go_to_the_planner() {
        for t in ["open Notes and write a list", "mở Safari rồi tìm thời tiết", "scroll down to the comments, then like it", "open the settings for Wi-Fi in System Settings", "what is on my screen", "click Send"] {
            assert!(parse(t).is_none(), "{t}");
        }
    }
}
