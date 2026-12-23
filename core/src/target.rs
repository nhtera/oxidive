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
        // Names with no letter or digit at all ("★", "+", "−") are compared
        // as they are; anything less than the same name is no match.
        let symbol = |s: &str| !s.is_empty() && !s.chars().any(char::is_alphanumeric);
        let (l, n) = (label.trim(), name.trim());
        if symbol(l) && l == n { 2 } else { 0 }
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

/// A field that takes typed text.
pub fn editable(e: &Element) -> bool {
    matches!(e.role.as_str(), "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox")
}

/// A text field of the page or window itself, on screen: not a browser's
/// address bar.
pub fn page_field(e: &Element) -> bool {
    editable(e) && e.w > 0.0 && e.h > 0.0 && e.x >= 0.0 && e.y >= 0.0 && !e.name.to_lowercase().contains("address")
}

/// How far (points) the aim may be outside a field's frame and still mean it.
const FIELD_NEAR: f64 = 24.0;

/// Distance from a point to a frame's edge (0 inside).
fn gap(e: &Element, p: (f64, f64)) -> f64 {
    let dx = (e.x - p.0).max(p.0 - (e.x + e.w)).max(0.0);
    let dy = (e.y - p.1).max(p.1 - (e.y + e.h)).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

/// Whether a label speaks of a text field, in English or Vietnamese.
fn field_words(label: &str) -> bool {
    let l = format!(" {} ", label.to_lowercase());
    [" field", " box", " input", "textbox", " entry", " search", " bar ", " text area", " ô ", " ô nhập", " khung", " hộp", " nhập", " tìm kiếm", " thanh tìm"].iter().any(|w| l.contains(w))
}

/// How a click was placed on a page that names nothing on it, though the
/// label asked for something by name.
pub const BY_PICTURE: &str = "aim only, the page names none of its controls";

/// Whether the web page in view names nothing that is on it. Some pages hide
/// all of themselves from Accessibility while a dialog or menu is open.
pub fn silent_page(all: &[Element]) -> bool {
    let Some(page) = all.iter().filter(|e| e.role == "AXWebArea" && e.w * e.h >= 40_000.0).max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h))) else { return false };
    // The window around it, and Chrome's group in that, carry the page's title.
    let holds = |e: &Element| e.x <= page.x && e.y <= page.y && e.x + e.w >= page.x + page.w && e.y + e.h >= page.y + page.h;
    !all.iter().any(|e| {
        let (x, y) = e.center();
        e.role != "AXWebArea" && !holds(e) && e.w > 0.0 && e.h > 0.0 && !(norm(&e.name).is_empty() && norm(&e.value).is_empty()) && x > page.x && x < page.x + page.w && y > page.y && y < page.y + page.h
    })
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
    // No control has that name, but the aim is on a text field: the
    // planner named the field in its own words ("move box", "ô nhập nước
    // đi") instead of its label, often a long sentence. Clicking a field
    // only puts the cursor in it, so it is safe to take.
    if let Some(u) = under.filter(|u| editable(u)) {
        return Resolved::Click { x: aim.0, y: aim.1, what: u.describe(), how: "the text field at the aim (named in other words)", verified: true, el: Some(u.clone()) };
    }
    // Just beside a field (the aim slid off its edge) with a label that says
    // it is one: the single field that close is the one meant.
    if field_words(label) {
        let near: Vec<&Element> = all.iter().filter(|e| editable(e) && e.w > 0.0 && e.h > 0.0 && gap(e, aim) <= FIELD_NEAR).collect();
        if let [e] = near.as_slice() {
            let (x, y) = e.center();
            return Resolved::Click { x, y, what: e.describe(), how: "the text field next to the aim (named in other words)", verified: true, el: Some((*e).clone()) };
        }
        // Farther off, but the page has only one field (besides a browser's
        // address bar): that is the field the label speaks of.
        let fields: Vec<&Element> = all.iter().filter(|e| page_field(e)).collect();
        if let [e] = fields.as_slice() {
            let (x, y) = e.center();
            return Resolved::Click { x, y, what: e.describe(), how: "the only text field here (named in other words)", verified: true, el: Some((*e).clone()) };
        }
    }
    match under {
        // The page tells nothing of what is on it: the picture is all there is.
        Some(u) if !norm(&u.name).is_empty() && !norm(label).is_empty() && u.role == "AXWebArea" && silent_page(all) => Resolved::Click { x: aim.0, y: aim.1, what: "unknown".into(), how: BY_PICTURE, verified: false, el: None },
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

/// Whether the control now at a point is the chosen one under another name
/// ("Send" became "Delete"). Only two named controls of one kind are compared,
/// and a count in the name may change ("Inbox (3)" to "Inbox (4)").
pub fn renamed(now: &Element, chosen: &Element) -> bool {
    let words = |t: &str| norm(&t.chars().map(|c| if c.is_ascii_digit() { ' ' } else { c }).collect::<String>());
    if now.role != chosen.role || editable(now) || norm(&now.name).is_empty() || norm(&chosen.name).is_empty() {
        return false;
    }
    let (a, b) = (words(&now.name), words(&chosen.name));
    if a.is_empty() && b.is_empty() {
        return norm(&now.name) != norm(&chosen.name);
    }
    a != b && match_score(&now.name, &chosen.name) == 0 && match_score(&chosen.name, &now.name) == 0
}

fn letters(t: &str) -> String {
    t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Whether `expect` is a smaller part of the typed text.
pub fn part_of(expect: &str, typed: &str) -> bool {
    let (e, t) = (letters(expect), letters(typed));
    !e.is_empty() && e != t && t.contains(&e)
}

/// Whether `shown` still shows `expect` once the typed texts are taken out.
pub fn shows_beyond(shown: &str, expect: &str, typed: &[String]) -> bool {
    let mut rest = letters(shown);
    for t in typed.iter().map(|t| letters(t)).filter(|t| !t.is_empty()) {
        rest = rest.replace(&t, " ");
    }
    rest.contains(&letters(expect))
}

#[cfg(test)]
mod tests {
    fn field(name: &str, x: f64, y: f64, w: f64, h: f64) -> Element {
        Element { role: "AXTextField".into(), name: name.into(), x, y, w, h, ..Default::default() }
    }
    const LONG: &str = "Click a piece, then its square. Or type a move (e2e4, Nf3, O-O) and press Enter:";

    #[test]
    fn a_renamed_control_is_told_from_a_changed_count() {
        let b = |name: &str| Element { role: "AXButton".into(), name: name.into(), w: 80.0, h: 20.0, ..Default::default() };
        for (was, now, changed) in [("Send", "Delete", true), ("Play", "Pause", true), ("Gửi", "Xóa", true), ("7", "8", true), ("Inbox (3)", "Inbox (4)", false), ("Save", "Save", false), ("Save", "Save As…", false), ("Send", "", false), ("Like 12", "Like 13", false)] {
            assert_eq!(renamed(&b(now), &b(was)), changed, "{was} -> {now}");
        }
        assert!(!renamed(&Element { role: "AXGroup".into(), ..b("Delete") }, &b("Send")));
    }

    #[test]
    fn a_field_named_in_other_words_under_the_aim_is_clicked() {
        let f = field(LONG, 771.0, 357.0, 264.0, 40.0);
        for label in ["move box", "ô nhập nước đi", "Move input"] {
            match resolve(label, (889.0, 377.0), Some(&f), &[f.clone()]) {
                Resolved::Click { how, el: Some(e), .. } => {
                    assert_eq!(how, "the text field at the aim (named in other words)");
                    assert_eq!(e.role, "AXTextField");
                }
                r => panic!("{label}: {r:?}"),
            }
        }
    }

    #[test]
    fn just_below_a_field_a_label_that_says_field_snaps_to_it_and_others_do_not() {
        let f = field(LONG, 771.0, 357.0, 264.0, 40.0);
        let page = Element { role: "AXWebArea".into(), name: "Chess vs Computer".into(), x: 40.0, y: 147.0, w: 1100.0, h: 673.0, ..Default::default() };
        // 1 pt below the field's bottom edge, on the page.
        match resolve("move box", (900.0, 398.0), Some(&page), &[f.clone(), page.clone()]) {
            Resolved::Click { how, x, y, .. } => {
                assert_eq!(how, "the text field next to the aim (named in other words)");
                assert_eq!((x, y), (903.0, 377.0));
            }
            r => panic!("{r:?}"),
        }
        // No field word: not taken as the field.
        assert!(!matches!(resolve("Nf3", (900.0, 398.0), Some(&page), &[f.clone(), page.clone()]), Resolved::Click { verified: true, .. }));
        // Two fields that close: unclear, not taken.
        let g = field("Notes", 771.0, 402.0, 264.0, 30.0);
        assert!(!matches!(resolve("move box", (900.0, 399.0), Some(&page), &[f, g, page.clone()]), Resolved::Click { verified: true, .. }));
    }

    #[test]
    fn far_off_a_field_named_in_other_words_the_page_s_only_field_is_taken() {
        // Run a4: "move box" aimed 60 pt below the box, on the move list.
        let f = field(LONG, 771.0, 357.0, 264.0, 40.0);
        let list = Element { role: "AXStaticText".into(), name: " e4 Nc6".into(), x: 780.0, y: 440.0, w: 200.0, h: 20.0, ..Default::default() };
        let bar = Element { role: "AXTextField".into(), name: "Address and search bar".into(), x: 300.0, y: 110.0, w: 800.0, h: 30.0, ..Default::default() };
        match resolve("move box", (892.0, 450.0), Some(&list), &[f.clone(), list.clone(), bar.clone()]) {
            Resolved::Click { how, x, y, .. } => {
                assert_eq!(how, "the only text field here (named in other words)");
                assert_eq!((x, y), (903.0, 377.0));
            }
            r => panic!("{r:?}"),
        }
        // Two fields on the page: unclear, refused as before.
        let g = field("Notes", 771.0, 600.0, 264.0, 30.0);
        assert!(matches!(resolve("move box", (892.0, 450.0), Some(&list), &[f, g, list.clone(), bar]), Resolved::Refuse { .. }));
    }

    #[test]
    fn a_named_button_under_the_aim_still_refuses_another_name() {
        let b = Element { role: "AXButton".into(), name: "Delete".into(), x: 100.0, y: 100.0, w: 40.0, h: 20.0, ..Default::default() };
        assert_eq!(resolve("move box", (110.0, 110.0), Some(&b), &[b.clone()]), Resolved::Refuse { there: "AXButton \"Delete\"".into() });
    }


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
        // A name that is only a symbol is still a name.
        assert_eq!(match_score("★", " ★"), 2);
        assert_eq!(match_score("+", "−"), 0);
        assert_eq!(match_score("", " "), 0);
        assert_eq!(match_score("★", "★ Favorites"), 0);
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
