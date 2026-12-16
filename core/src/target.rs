//! Turn "the model wants to click <label> near (x, y)" into a point that is
//! known to be on that control. The model names well and aims badly, so the
//! name decides and the aim only breaks ties.
//!
//! Rules: the element under the aim has the label ->
//! click there; else the nearest element with the label, within `SNAP` or
//! anywhere in the app; else, if something else with a name is under the
//! aim, refuse and say what is there; else click the aim, unverified.

/// One on-screen control, in screen points.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Element {
    pub role: String,
    pub name: String,
    /// The state of a slider, switch, checkbox or pop-up, as text.
    pub value: String,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Element {
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    pub fn describe(&self) -> String {
        format!("{} {:?}", self.role, self.name)
    }
}

/// A named element this close to the aim is the one that was meant.
pub const SNAP: f64 = 160.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Resolved {
    /// Click here. `verified` is false when nothing could confirm the target.
    Click { x: f64, y: f64, what: String, how: &'static str, verified: bool, el: Option<Element> },
    /// Do not click: something else is there.
    Refuse { there: String },
}

fn norm(s: &str) -> String {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && *w != "the" && *w != "button" && *w != "menu" && *w != "icon").collect::<Vec<_>>().join(" ")
}

/// 2 = same name, 1 = one contains the other, 0 = no match.
/// Whether `part`'s words appear, in order and next to each other, in `whole`.
fn has_words(whole: &str, part: &str) -> bool {
    let (w, p): (Vec<&str>, Vec<&str>) = (whole.split(' ').collect(), part.split(' ').collect());
    !p.is_empty() && w.windows(p.len()).any(|win| win == p.as_slice())
}

pub fn match_score(label: &str, name: &str) -> u8 {
    let (l, n) = (norm(label), norm(name));
    if l.is_empty() || n.is_empty() {
        0
    } else if l == n {
        2
    } else if (has_words(&n, &l) && n.split(' ').count() <= l.split(' ').count() + 5) || has_words(&l, &n) {
        // ...and not a word buried in a paragraph: "Done" must not match an
        // article text that happens to contain "done".
        // Whole words only: "Play" must not match "Playlists - YouTube".
        1
    } else {
        0
    }
}

pub fn resolve(label: &str, aim: (f64, f64), under: Option<&Element>, all: &[Element]) -> Resolved {
    if let Some(u) = under {
        if match_score(label, &u.name) > 0 {
            return Resolved::Click { x: aim.0, y: aim.1, what: u.describe(), how: "on target", verified: true, el: Some(u.clone()) };
        }
    }
    let dist = |e: &Element| {
        let (cx, cy) = e.center();
        ((cx - aim.0).powi(2) + (cy - aim.1).powi(2)).sqrt()
    };
    // Best name first, then nearest to the aim.
    let best = all
        .iter()
        .filter(|e| e.w > 0.0 && e.h > 0.0)
        .map(|e| (match_score(label, &e.name), e))
        .filter(|(s, _)| *s > 0)
        .min_by(|(sa, a), (sb, b)| sb.cmp(sa).then(dist(a).total_cmp(&dist(b))));
    if let Some((_, e)) = best {
        let (x, y) = e.center();
        let how = if dist(e) <= SNAP { "snapped to the named control nearby" } else { "found by name elsewhere in the app" };
        return Resolved::Click { x, y, what: e.describe(), how, verified: true, el: Some(e.clone()) };
    }
    match under {
        Some(u) if !norm(&u.name).is_empty() && !norm(label).is_empty() => Resolved::Refuse { there: u.describe() },
        _ => Resolved::Click { x: aim.0, y: aim.1, what: "unknown".into(), how: "aim only, could not be confirmed", verified: false, el: None },
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn names_match_whole_words_only() {
        assert_eq!(match_score("Play", "Playlists - YouTube - Google Chrome"), 0);
        assert_eq!(match_score("Play", "Play"), 2);
        assert!(match_score("Open File", "Open File…") > 0);
        assert!(match_score("Bluetooth", "Bluetooth settings") > 0);
        assert_eq!(match_score("Done", "Micron Technology and Apple said the work is done after years of planning together"), 0);
    }

    use super::*;

    fn el(name: &str, x: f64, y: f64) -> Element {
        Element { role: "AXButton".into(), name: name.into(), x, y, w: 40.0, h: 20.0, ..Default::default() }
    }

    #[test]
    fn names_match_loosely_but_not_emptily() {
        assert_eq!(match_score("the Save button", "Save"), 2);
        assert_eq!(match_score("Save", "Save As…"), 1);
        assert_eq!(match_score("Wi-Fi icon", "Wi‑Fi, connected"), 1);
        assert_eq!(match_score("Save", "Cancel"), 0);
        assert_eq!(match_score("the button", "Save"), 0);
        assert_eq!(match_score("Save", ""), 0);
    }

    #[test]
    fn on_target_keeps_the_aim() {
        let u = el("Save", 100.0, 100.0);
        let r = resolve("Save", (110.0, 105.0), Some(&u), &[]);
        assert_eq!(r, Resolved::Click { x: 110.0, y: 105.0, what: "AXButton \"Save\"".into(), how: "on target", verified: true, el: Some(u.clone()) });
    }

    #[test]
    fn a_bad_aim_snaps_to_the_named_control() {
        let all = [el("Cancel", 300.0, 100.0), el("Save", 200.0, 100.0)];
        let under = el("Cancel", 300.0, 100.0);
        // Aim sits on Cancel, 100 pt from Save: the name wins.
        let Resolved::Click { x, y, how, verified, .. } = resolve("Save", (320.0, 110.0), Some(&under), &all) else { panic!() };
        assert_eq!((x, y, verified), (220.0, 110.0, true));
        assert_eq!(how, "snapped to the named control nearby");
    }

    #[test]
    fn a_far_match_is_still_used_and_says_so() {
        let all = [el("Save", 1000.0, 600.0)];
        let Resolved::Click { how, .. } = resolve("Save", (10.0, 10.0), None, &all) else { panic!() };
        assert_eq!(how, "found by name elsewhere in the app");
    }

    #[test]
    fn an_exact_name_beats_a_nearer_partial_one() {
        let all = [el("Save As…", 100.0, 100.0), el("Save", 400.0, 100.0)];
        let Resolved::Click { x, .. } = resolve("Save", (110.0, 110.0), None, &all) else { panic!() };
        assert_eq!(x, 420.0);
    }

    #[test]
    fn the_wrong_named_element_is_refused() {
        let u = el("Delete", 100.0, 100.0);
        assert_eq!(resolve("Save", (110.0, 110.0), Some(&u), &[]), Resolved::Refuse { there: "AXButton \"Delete\"".into() });
    }

    #[test]
    fn with_nothing_to_check_against_the_click_is_unverified() {
        let Resolved::Click { verified, x, .. } = resolve("Save", (5.0, 6.0), None, &[]) else { panic!() };
        assert_eq!((verified, x), (false, 5.0));
        // An unnamed element under the aim cannot contradict the label.
        let u = el("", 0.0, 0.0);
        assert!(matches!(resolve("Save", (5.0, 6.0), Some(&u), &[]), Resolved::Click { verified: false, .. }));
    }
}
