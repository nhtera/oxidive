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

/// A label that names a drawing surface rather than a control.
fn drawing_surface(label: &str) -> bool {
    let l = label.to_lowercase();
    ["canvas", "drawing", "whiteboard", "board", "picture area", "paper"].iter().any(|w| l.contains(w))
}

pub fn resolve(label: &str, aim: (f64, f64), under: Option<&Element>, all: &[Element]) -> Resolved {
    if let Some(u) = under {
        // A part of the name ("Docs" for "Search the docs") under the aim
        // gives way to a control whose whole name is the label: the heading
        // above a search box once took every click meant for the box.
        let sc = match_score(label, &u.name);
        let exact_elsewhere = sc == 1 && all.iter().any(|e| e.w > 0.0 && e.h > 0.0 && e.role != "AXStaticText" && match_score(label, &e.name) == 2);
        if sc > 0 && !exact_elsewhere {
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
        // A name that matches only a plain text far away, while the aim is
        // on a large area (a drawing canvas, a picture): the label described
        // the area ("Drawing canvas"), whose hidden caption sits elsewhere.
        // Clicking that caption would miss the spot entirely.
        if dist(e) > SNAP && e.role == "AXStaticText" && drawing_surface(label) {
            if let Some(u) = under.filter(|u| u.w * u.h >= 40_000.0) {
                return Resolved::Click { x: aim.0, y: aim.1, what: u.describe(), how: "aim on the area (the name matched only a text elsewhere)", verified: true, el: Some(u.clone()) };
            }
        }
        // Part of the label matching something far from the aim ("2048"
        // in a browser tab for "2048 game board") while the aim is on a
        // large area: the label described the area, so use the aim.
        if dist(e) > SNAP && match_score(label, &e.name) == 1 {
            if let Some(u) = under.filter(|u| u.w * u.h >= 40_000.0) {
                return Resolved::Click { x: aim.0, y: aim.1, what: u.describe(), how: "aim on the area (the name matched only part of a control elsewhere)", verified: true, el: Some(u.clone()) };
            }
        }
        let (x, y) = e.center();
        let how = if dist(e) <= SNAP { "snapped to the named control nearby" } else { "found by name elsewhere in the app" };
        return Resolved::Click { x, y, what: e.describe(), how, verified: true, el: Some(e.clone()) };
    }
    // A label for a drawing surface ("Drawing canvas", "board", "unnamed
    // picture area") on a large area whose own name differs (a web page
    // named after the site): the aim is the spot to use.
    if let Some(u) = under.filter(|u| u.w * u.h >= 40_000.0) {
        if drawing_surface(label) {
            return Resolved::Click { x: aim.0, y: aim.1, what: u.describe(), how: "aim on the area (a drawing surface)", verified: true, el: Some(u.clone()) };
        }
    }
    match under {
        Some(u) if !norm(&u.name).is_empty() && !norm(label).is_empty() => Resolved::Refuse { there: u.describe() },
        _ => Resolved::Click { x: aim.0, y: aim.1, what: "unknown".into(), how: "aim only, could not be confirmed", verified: false, el: None },
    }
}

/// Whether the element a hit test found stands for `el`: the same control,
/// a part of it (text inside a button), a control with its name, or a
/// container (a scroll area, a group: the hit test often stops there).
/// Only another control on top (a "Don't Save" over "Save", a sheet's
/// button) does not.
pub fn hit_matches(hit: &Element, el: &Element) -> bool {
    const CONTROLS: [&str; 16] = ["AXButton", "AXLink", "AXCheckBox", "AXRadioButton", "AXPopUpButton", "AXMenuButton", "AXTextField", "AXTextArea", "AXSearchField", "AXComboBox", "AXSlider", "AXSwitch", "AXDisclosureTriangle", "AXTab", "AXIncrementor", "AXMenuItem"];
    let inside = hit.x >= el.x - 1.0 && hit.y >= el.y - 1.0 && hit.x + hit.w <= el.x + el.w + 1.0 && hit.y + hit.h <= el.y + el.h + 1.0;
    inside || (!el.name.is_empty() && match_score(&el.name, &hit.name) == 2) || !(CONTROLS.contains(&hit.role.as_str()) || hit.role == "AXSheet")
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_hit_on_a_part_or_twin_counts_a_cover_does_not() {
        let el = |role: &str, name: &str, x: f64, y: f64, w: f64, h: f64| Element { role: role.into(), name: name.into(), x, y, w, h, ..Default::default() };
        let save = el("AXButton", "Save", 100.0, 100.0, 80.0, 30.0);
        assert!(hit_matches(&save, &save));
        assert!(hit_matches(&el("AXStaticText", "Save", 110.0, 105.0, 40.0, 20.0), &save));
        assert!(!hit_matches(&el("AXButton", "Don't Save", 60.0, 90.0, 200.0, 50.0), &save));
        assert!(hit_matches(&el("AXScrollArea", "", 0.0, 0.0, 600.0, 400.0), &save));
        assert!(!hit_matches(&el("AXButton", "Cancel", 90.0, 95.0, 100.0, 40.0), &save));
        assert!(!hit_matches(&el("AXSheet", "", 0.0, 0.0, 600.0, 400.0), &save));
    }


    #[test]
    fn a_part_of_the_name_far_away_does_not_pull_a_click_off_a_large_area() {
        let el = |role: &str, name: &str, x: f64, y: f64, w: f64, h: f64| Element { role: role.into(), name: name.into(), x, y, w, h, ..Default::default() };
        let board = el("AXGroup", "", 300.0, 200.0, 400.0, 400.0);
        let all = vec![el("AXRadioButton", "2048", 600.0, 10.0, 150.0, 25.0), board.clone()];
        match resolve("2048 game board", (500.0, 400.0), Some(&board), &all) {
            Resolved::Click { x, y, .. } => assert_eq!((x, y), (500.0, 400.0)),
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn a_whole_name_elsewhere_beats_a_part_of_it_under_the_aim() {
        let el = |role: &str, name: &str, y: f64| Element { role: role.into(), name: name.into(), x: 0.0, y, w: 200.0, h: 30.0, ..Default::default() };
        let heading = el("AXHeading", "Docs", 100.0);
        let all = vec![heading.clone(), el("AXTextField", "Search the docs", 160.0)];
        match resolve("Search the docs", (50.0, 110.0), Some(&heading), &all) {
            Resolved::Click { what, .. } => assert_eq!(what, "AXTextField \"Search the docs\""),
            r => panic!("{r:?}"),
        }
    }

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
    fn a_caption_elsewhere_does_not_pull_a_click_off_a_canvas() {
        let caption = Element { role: "AXStaticText".into(), name: "Drawing canvas".into(), x: 400.0, y: 70.0, w: 90.0, h: 14.0, ..Default::default() };
        let canvas = Element { role: "AXGroup".into(), name: String::new(), x: 0.0, y: 100.0, w: 1500.0, h: 800.0, ..Default::default() };
        let r = resolve("Drawing canvas", (275.0, 375.0), Some(&canvas), &[caption.clone(), canvas.clone()]);
        assert!(matches!(r, Resolved::Click { x, y, .. } if x == 275.0 && y == 375.0), "{r:?}");
        // A real control far away still wins over a small spot.
        let save = el("Save", 900.0, 600.0);
        let spot = Element { role: "AXGroup".into(), name: String::new(), x: 0.0, y: 0.0, w: 50.0, h: 50.0, ..Default::default() };
        let r = resolve("Save", (20.0, 20.0), Some(&spot), &[save]);
        assert!(matches!(r, Resolved::Click { x, .. } if x == 920.0), "{r:?}");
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
