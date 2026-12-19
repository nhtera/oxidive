//! Acting while the user is still speaking: a finished clause of a spoken
//! task that is a plain command ("open Calculator, then...", "click Wi-Fi
//! and...") runs at once, before the talk key comes up. Only when the next
//! words have started and are not a correction ("no, wait", "không"): "click
//! A. No, wait, click B" must not click A. Nothing that sends, pays, deletes
//! or closes runs early; that is left to the planner and its holds.

use serde_json::{Value, json};

use crate::instant;
use crate::safety;
use crate::target::{Element, match_score};

/// Words that end a clause inside a spoken request.
const JOINS: [&str; 9] = [" then ", " and then ", " after that ", " next ", " rồi ", " sau đó ", " xong ", " tiếp theo ", " và "];
/// Words at the start of the next clause that take the last one back.
const CORRECTIONS: [&str; 14] = [
    "no", "wait", "actually", "sorry", "scratch that", "not that", "i mean", "không", "à không", "nhầm", "thôi", "khoan", "ý tôi là", "hủy",
];

/// The clauses of what was heard so far: (clause, words heard after it).
pub fn clauses(heard: &str) -> Vec<(String, String)> {
    // Punctuation the transcriber adds counts as a break too.
    let mut s = format!(" {} ", heard.to_lowercase());
    for p in [".", ",", ";", "!", "?"] {
        s = s.replace(p, " | ");
    }
    for j in JOINS {
        s = s.replace(j, " | ");
    }
    let parts: Vec<String> = s.split('|').map(|p| p.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|p| !p.is_empty()).collect();
    (0..parts.len()).map(|i| (parts[i].clone(), parts[i + 1..].join(" "))).collect()
}

/// Whether the words after a clause take it back.
pub fn corrected(after: &str) -> bool {
    let a = after.trim();
    CORRECTIONS.iter().any(|c| a == *c || a.starts_with(&format!("{c} ")))
}

/// The action a finished clause stands for, if it is safe to run before the
/// user has finished: an instant command, or a click on a control whose
/// whole name was said and is on screen once.
pub fn action(clause: &str, controls: &[Element], points: (f64, f64)) -> Option<Vec<(String, Value)>> {
    if let Some(list) = instant::parse(clause) {
        let safe = list.iter().all(|(name, args)| match name.as_str() {
            "key" => {
                let c = args["combo"].as_str().unwrap_or("");
                !safety::risky_key(c) && !c.contains("return") && !c.contains("enter") && c != "cmd+w"
            }
            "type_text" => false,
            _ => true,
        });
        return safe.then_some(list);
    }
    let rest = click_target(clause)?;
    let rest = rest.as_str();
    let hits: Vec<&Element> = controls.iter().filter(|e| e.w > 0.0 && e.h > 0.0 && match_score(rest, &e.name) == 2).collect();
    match hits.as_slice() {
        [e] if !safety::risky(&e.name) && !safety::is_secure(&e.role) => {
            let (x, y) = e.center();
            let g = |v: f64, n: f64| (v / n * 1000.0).round();
            Some(vec![("click".into(), json!({"label": e.name, "x": g(x, points.0), "y": g(y, points.1)}))])
        }
        _ => None,
    }
}

/// The control named by a plain "click <name>" clause, if it is not one
/// that sends, pays, deletes or commits.
pub fn click_target(clause: &str) -> Option<String> {
    let clause = clause.trim().to_lowercase();
    let clause = clause.trim_end_matches(['.', '!', '?']).trim();
    let rest = ["click on ", "click ", "press the ", "tap ", "bấm vào ", "bấm nút ", "bấm ", "nhấn vào ", "nhấn nút ", "nhấn ", "chọn "].iter().find_map(|p| clause.strip_prefix(p))?;
    let rest = rest.trim().trim_start_matches("the ").trim_start_matches("nút ").trim_end_matches(" button").trim_end_matches(" nút").trim();
    if rest.is_empty() || safety::risky(rest) || safety::plain_commit(rest) {
        return None;
    }
    Some(rest.to_string())
}

/// Roles a spoken name may click straight away: controls, never a plain
/// text (a label beside a control, a paragraph).
pub const INTERACTIVE: [&str; 15] = [
    "AXButton", "AXLink", "AXMenuItem", "AXMenuBarItem", "AXTab", "AXCheckBox", "AXRadioButton", "AXTextField", "AXSearchField", "AXPopUpButton",
    "AXMenuButton", "AXComboBox", "AXDisclosureTriangle", "AXRow", "AXCell",
];

/// The strict instant click (idea from a rival's "tier 0"): the whole
/// request is "click <name>", exactly one interactive control in the front
/// app has that name, the walk saw the whole window (no twin missed), and
/// the control's centre is inside the window or on the menu bar.
pub fn strict_click(clause: &str, controls: &[Element], window: Option<&Element>, truncated: bool) -> Option<Element> {
    if truncated {
        return None;
    }
    let rest = click_target(clause)?;
    let inside = |e: &Element| {
        let (x, y) = e.center();
        e.role == "AXMenuBarItem" || window.is_none_or(|w| x >= w.x && x <= w.x + w.w && y >= w.y && y <= w.y + w.h)
    };
    let hits: Vec<&Element> = controls.iter().filter(|e| e.w > 0.0 && e.h > 0.0 && INTERACTIVE.contains(&e.role.as_str()) && match_score(&rest, &e.name) == 2).collect();
    match hits.as_slice() {
        [e] if inside(e) && !safety::risky(&e.name) && !safety::plain_commit(&e.name) && !safety::is_secure(&e.role) => Some((*e).clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(name: &str) -> Element {
        Element { role: "AXButton".into(), name: name.into(), x: 10.0, y: 10.0, w: 40.0, h: 20.0, ..Default::default() }
    }

    #[test]
    fn a_clause_is_finished_only_when_more_words_follow() {
        let c = clauses("Click Wi-Fi then open Bluetooth");
        assert_eq!(c[0].0, "click wi-fi");
        assert_eq!(c[0].1, "open bluetooth");
        assert_eq!(c[1].1, "", "the last clause may still be growing");
    }

    #[test]
    fn a_correction_cancels_the_clause_before_it() {
        let c = clauses("Click Wi-Fi. No, wait, click Bluetooth");
        assert_eq!(c[0].0, "click wi-fi");
        assert!(corrected(&c[0].1), "{:?}", c);
        assert!(!corrected(&clauses("Click Wi-Fi, then open Notes")[0].1));
        assert!(corrected(&clauses("Bấm Wi-Fi, à không, bấm Bluetooth")[0].1));
    }

    #[test]
    fn strict_click_needs_one_visible_control_and_a_whole_read() {
        let win = Element { role: "AXWindow".into(), name: "W".into(), x: 0.0, y: 0.0, w: 500.0, h: 500.0, ..Default::default() };
        let text = Element { role: "AXStaticText".into(), name: "Wi-Fi".into(), x: 10.0, y: 60.0, w: 40.0, h: 20.0, ..Default::default() };
        let far = Element { role: "AXButton".into(), name: "Downloads".into(), x: 10.0, y: 900.0, w: 40.0, h: 20.0, ..Default::default() };
        let controls = [el("Wi-Fi"), text, el("Bluetooth"), el("Bluetooth"), el("Send"), far];
        assert_eq!(strict_click("click Wi-Fi", &controls, Some(&win), false).unwrap().role, "AXButton", "the label beside it does not count");
        assert!(strict_click("bấm nút Wi-Fi", &controls, Some(&win), false).is_some());
        assert!(strict_click("click wi-fi", &controls, Some(&win), true).is_none(), "a cut-short read may have missed a twin");
        assert!(strict_click("click bluetooth", &controls, Some(&win), false).is_none(), "two of them");
        assert!(strict_click("click send", &controls, Some(&win), false).is_none(), "sends wait for the planner");
        assert!(strict_click("click downloads", &controls, Some(&win), false).is_none(), "outside the window: scrolled away or hidden");
        assert!(strict_click("click wi-fi and then open notes", &controls, Some(&win), false).is_none(), "more than a click");
    }

    #[test]
    fn only_safe_named_controls_run_early() {
        let controls = [el("Wi-Fi"), el("Send"), el("OK"), el("Bluetooth"), el("Bluetooth")];
        assert!(action("click wi-fi", &controls, (1000.0, 1000.0)).is_some());
        assert!(action("click send", &controls, (1000.0, 1000.0)).is_none(), "sends: left to the planner and its hold");
        assert!(action("click ok", &controls, (1000.0, 1000.0)).is_none(), "a plain OK may commit");
        assert!(action("click bluetooth", &controls, (1000.0, 1000.0)).is_none(), "two of them: ambiguous");
        assert!(action("click turbo", &controls, (1000.0, 1000.0)).is_none(), "not on screen");
        assert!(action("close tab", &controls, (1000.0, 1000.0)).is_none());
        assert!(action("type hello", &controls, (1000.0, 1000.0)).is_none(), "the text may still be growing");
        assert!(action("scroll down", &controls, (1000.0, 1000.0)).is_some());
    }
}
