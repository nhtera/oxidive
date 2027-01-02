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

/// Chrome tells of the items of a list a second time, as slivers on the head
/// of the closed list itself: the chosen one always, all of them while the
/// list is open. A press there reaches another item, and a closed list looks
/// open. A sliver has the list's own left, top and width and a small part of
/// its height. Anything else stays: an open list may lie over the next one.
pub fn drop_slivers(all: &mut Vec<Element>) {
    let lists: Vec<[f64; 4]> = all.iter().filter(|e| e.role == "AXPopUpButton" && e.w > 0.0 && e.h > 0.0).map(|e| [e.x, e.y, e.w, e.h]).collect();
    let same = |a: f64, b: f64| (a - b).abs() <= 1.0;
    all.retain(|e| e.role != "AXMenuItem" || !lists.iter().any(|[x, y, w, h]| same(e.x, *x) && same(e.y, *y) && same(e.w, *w) && e.h * 2.0 < *h));
}

/// The fields and lists whose whole name is the label.
pub fn takes_text<'a>(label: &str, all: &'a [Element]) -> Vec<&'a Element> {
    all.iter().filter(|e| (editable(e) || matches!(e.role.as_str(), "AXPopUpButton" | "AXMenuButton")) && e.w > 0.0 && e.h > 0.0 && match_score(label, &e.name) == 2).collect()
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
pub const FIELD_NEAR: f64 = 24.0;

/// Distance from a point to a frame's edge (0 inside).
pub fn gap(e: &Element, p: (f64, f64)) -> f64 {
    let dx = (e.x - p.0).max(p.0 - (e.x + e.w)).max(0.0);
    let dy = (e.y - p.1).max(p.1 - (e.y + e.h)).max(0.0);
    (dx * dx + dy * dy).sqrt()
}

/// Whether a text pressed at `p` is the name of a radio button or tick box
/// that stands right beside it on its line, and of no button there.
pub fn names_a_choice(name: &str, p: (f64, f64), all: &[Element]) -> bool {
    let name = norm(name);
    let same = |e: &&Element| norm(&e.name) == name;
    let Some(text) = all.iter().filter(same).find(|e| e.role == "AXStaticText" && gap(e, p) <= 0.0) else { return false };
    let beside = |e: &Element| {
        let middle = e.center().1;
        middle >= text.y && middle <= text.y + text.h && (text.x - (e.x + e.w)).max(e.x - (text.x + text.w)) <= 16.0
    };
    !name.is_empty()
        && all.iter().filter(same).any(|e| matches!(e.role.as_str(), "AXRadioButton" | "AXCheckBox" | "AXSwitch") && beside(e))
        && !all.iter().any(|e| matches!(e.role.as_str(), "AXButton" | "AXLink") && gap(e, p) <= 0.0)
}

/// Whether a label speaks of a text field, in English or Vietnamese.
pub fn field_words(label: &str) -> bool {
    let l = format!(" {} ", label.to_lowercase());
    [" field", " box", " input", "textbox", " entry", " search", " bar ", " text area", " ô ", " ô nhập", " khung", " hộp", " nhập", " tìm kiếm", " thanh tìm"].iter().any(|w| l.contains(w))
}

/// How a click was placed on a page that names nothing on it, though the
/// label asked for something by name.
/// Nothing at the aim, and nothing in the window, has the label's name.
pub const BY_NOTHING: &str = "aim only, could not be confirmed";
pub const BY_PICTURE: &str = "aim only, the page names none of its controls";

/// How a click was placed by words that the picture shows at the aim and no
/// control there has for its name.
pub const BY_WORDS: &str = "the words are drawn there, read from the picture";

/// The same for a number the user would type over.
pub const BY_NUMBER: &str = "a number is drawn there, read from the picture";

/// How a click was kept: the label is in other words than the control at the
/// aim, and only a text elsewhere has a part of it.
pub const BY_AIM: &str = "the control at the aim (named in other words)";

/// The same for a small sign that closes a window: a cross, or the red dot of
/// a Mac window.
pub const BY_SIGN: &str = "the close sign drawn beside the aim";

/// How far (points) a sign that closes a window may lie from the aim.
pub const CLOSE_NEAR: f64 = 28.0;

/// Which of an app's windows, the front one first, is a smaller one that lies
/// at a point over a larger window of the app.
pub fn window_over(windows: &[[f64; 4]], (x, y): (f64, f64)) -> Option<usize> {
    let i = windows.iter().position(|w| x >= w[0] && y >= w[1] && x <= w[0] + w[2] && y <= w[1] + w[3])?;
    let size = |w: &[f64; 4]| w[2] * w[3];
    windows[i + 1..].iter().any(|w| size(w) > size(&windows[i]) * 1.5).then_some(i)
}

/// The web page in view.
pub fn web_page(all: &[Element]) -> Option<&Element> {
    all.iter().filter(|e| e.role == "AXWebArea" && e.w * e.h >= 40_000.0).max_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
}

/// Whether the web page in view names nothing that is on it. Some pages hide
/// all of themselves from Accessibility while a dialog or menu is open.
pub fn silent_page(all: &[Element]) -> bool {
    let Some(page) = web_page(all) else { return false };
    // The window around it, and Chrome's group in that, carry the page's title.
    let holds = |e: &Element| e.x <= page.x && e.y <= page.y && e.x + e.w >= page.x + page.w && e.y + e.h >= page.y + page.h;
    !all.iter().any(|e| {
        let (x, y) = e.center();
        e.role != "AXWebArea" && !holds(e) && e.w > 0.0 && e.h > 0.0 && !(norm(&e.name).is_empty() && norm(&e.value).is_empty()) && x > page.x && x < page.x + page.w && y > page.y && y < page.y + page.h
    })
}

/// A large area that is no control: whatever is drawn on it has no name.
pub fn silent_area(e: &Element) -> bool {
    e.w * e.h >= 40_000.0 && matches!(e.role.as_str(), "AXStaticText" | "AXGroup" | "AXScrollArea" | "AXSplitGroup" | "AXImage" | "AXLayoutArea" | "AXUnknown" | "")
}

/// An area a thing is pulled along: a large one, or a long strip of one.
pub fn lane(e: &Element) -> bool {
    silent_area(e) || (e.w.max(e.h) >= 300.0 && e.w.min(e.h) >= 8.0 && silent_area(&Element { w: 200.0, h: 200.0, ..e.clone() }))
}

/// A large area, a page or a window, at which a click was aimed by a label
/// that is not its name: nothing here tells what is drawn at that spot. Words
/// in the label ("paper plane", "clipboard") do not tell it either.
pub fn unread_area(label: &str, e: &Element) -> bool {
    (silent_area(e) || e.w * e.h >= 40_000.0 && matches!(e.role.as_str(), "AXCanvas" | "AXWebArea" | "AXWindow")) && match_score(label, &e.name) < 2
}

/// How a click on such an area by its row or name was placed.
pub const ON_AREA: &str = "aim on the area";

/// A plain text far larger than its few words, that holds nothing: it lies
/// behind what is drawn on it. A field, or a page to write on, has another
/// role or holds text.
pub fn area_text(e: &Element) -> bool {
    e.role == "AXStaticText" && e.w * e.h >= 40_000.0 && e.h >= 100.0 && e.value.trim().is_empty() && e.name.chars().count() <= 40
}

/// Whether two names are the same words, whatever marks stand between them.
pub fn same_words(a: &str, b: &str) -> bool {
    !norm(a).is_empty() && norm(a) == norm(b)
}

/// Whether a plain text has only a part of the label ("Basket" for "Add to
/// basket"), or, far from the aim, the label among other words.
fn only_a_text(label: &str, e: &Element, far: bool) -> bool {
    e.role == "AXStaticText" && match_score(label, &e.name) == 1 && (far || !has_words(&norm(&e.name), &norm(label)))
}

/// Whether the control at the aim is what the label speaks of, in other words:
/// it has all of `part`, the text with a part of the label, which is two words
/// or more, or a long number. Another number is another thing, and what may do harm or
/// cost money is only meant by a label that says so.
fn meant_by(label: &str, part: &str, u: &Element) -> bool {
    const PRESSED: [&str; 11] = ["AXButton", "AXLink", "AXCheckBox", "AXRadioButton", "AXSwitch", "AXPopUpButton", "AXMenuButton", "AXMenuItem", "AXTab", "AXDisclosureTriangle", "AXComboBox"];
    let (l, n, p) = (norm(label), norm(&u.name), norm(part));
    let numbers = |s: &str| s.split(' ').filter(|w| w.contains(|c: char| c.is_ascii_digit())).map(String::from).collect::<Vec<_>>();
    let (asked, there) = (numbers(&l), numbers(&n));
    let harm = |t: &str| crate::engine::may_harm(t) || crate::pay::costs(t);
    PRESSED.contains(&u.role.as_str())
        && u.w * u.h < 40_000.0
        && has_words(&n, &p)
        && (p.contains(' ') || p.len() >= 4 && p.bytes().all(|b| b.is_ascii_digit()))
        && (there.is_empty() || asked.iter().all(|w| there.contains(w)))
        && (!harm(&u.name) || harm(label))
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
    let named = |texts: bool| {
        all.iter()
            .filter(|e| e.w > 0.0 && e.h > 0.0)
            .map(|e| (match_score(label, &e.name), e))
            .filter(|(s, e)| *s > 0 && (texts || !only_a_text(label, e, aim.0 >= 0.0 && dist(e) > SNAP)))
            .min_by(|(sa, a), (sb, b)| sb.cmp(sa).then(dist(a).total_cmp(&dist(b))))
    };
    // A text with a part of the label is not what a click is for: the control
    // at the aim keeps it, or it goes on as if the text were not there.
    if let Some(u) = under
        && let Some((1, t)) = named(true)
        && t.role == "AXStaticText"
        && meant_by(label, &t.name, u)
    {
        return Resolved::Click { x: aim.0, y: aim.1, what: u.describe(), how: BY_AIM, verified: true, el: Some(u.clone()) };
    }
    let best = named(false);
    // Only a text far away has a part of it, and the aim is on a large area
    // that names nothing at that spot: the aim is all there is, as before.
    if best.is_none()
        && let Some((1, t)) = named(true)
        && dist(t) > SNAP
        && let Some(u) = under.filter(|u| u.w * u.h >= 40_000.0)
    {
        return Resolved::Click { x: aim.0, y: aim.1, what: u.describe(), how: "aim on the area (the name matched only part of a control elsewhere)", verified: true, el: Some(u.clone()) };
    }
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
        // The hit test names nothing yet, on a page that names nothing.
        _ if silent_page(all) && web_page(all).is_some_and(|p| gap(p, aim) <= 0.0) => Resolved::Click { x: aim.0, y: aim.1, what: "unknown".into(), how: BY_PICTURE, verified: false, el: None },
        _ => Resolved::Click { x: aim.0, y: aim.1, what: "unknown".into(), how: BY_NOTHING, verified: false, el: None },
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
    fn field(name: &str, x: f64, y: f64, w: f64, h: f64) -> Element {
        Element { role: "AXTextField".into(), name: name.into(), x, y, w, h, ..Default::default() }
    }
    const LONG: &str = "Click a piece, then its square. Or type a move (e2e4, Nf3, O-O) and press Enter:";

    #[test]
    fn the_second_telling_of_a_list_is_dropped_and_its_items_stay() {
        let e = |role: &str, name: &str, r: [f64; 4]| Element { role: role.into(), name: name.into(), x: r[0], y: r[1], w: r[2], h: r[3], ..Default::default() };
        // Places as Chrome told them.
        let (oven, tray) = (e("AXPopUpButton", "Oven", [77.0, 412.0, 83.0, 34.0]), e("AXPopUpButton", "Tray", [207.0, 412.0, 75.0, 34.0]));
        let real = [e("AXMenuItem", "Oven 1", [69.0, 416.0, 90.0, 25.0]), e("AXMenuItem", "Oven 2", [69.0, 441.0, 90.0, 25.0])];
        let second = [e("AXMenuItem", "Oven 1", [77.0, 412.0, 83.0, 5.0]), e("AXMenuItem", "Oven 2", [77.0, 412.0, 83.0, 5.0]), e("AXMenuItem", "White", [207.0, 412.0, 75.0, 5.0])];
        let mut all = [&[oven.clone()][..], &second, &[tray.clone()], &real].concat();
        drop_slivers(&mut all);
        assert_eq!(all, [&[oven, tray][..], &real].concat());
        // An open list lies over the next one: its item falls wholly inside it.
        let (ship, colour) = (e("AXPopUpButton", "Shipping", [101.0, 217.0, 112.0, 35.0]), e("AXPopUpButton", "Colour", [86.0, 274.0, 122.0, 35.0]));
        let open = [e("AXMenuItem", "Standard", [93.0, 221.0, 114.0, 26.0]), e("AXMenuItem", "Express", [93.0, 273.0, 114.0, 26.0])];
        let second = [e("AXMenuItem", "Express", [101.0, 217.0, 112.0, 5.0]), e("AXMenuItem", "Blue", [86.0, 274.0, 122.0, 5.0])];
        let mut all = [&[ship.clone(), colour.clone()][..], &second, &open].concat();
        drop_slivers(&mut all);
        assert_eq!(all, [&[ship, colour][..], &open].concat());
        // A menu of an app, and an item without a list, stay.
        let mut menu = vec![e("AXMenuItem", "Copy", [20.0, 30.0, 200.0, 22.0]), e("AXButton", "Go", [77.0, 412.0, 20.0, 5.0])];
        drop_slivers(&mut menu);
        assert_eq!(menu.len(), 2);
    }

    #[test]
    fn the_words_beside_a_choice_are_no_button() {
        let el = |role: &str, name: &str, x: f64, y: f64, w: f64, h: f64| Element { role: role.into(), name: name.into(), x, y, w, h, ..Default::default() };
        let page = |more: Vec<Element>| [vec![el("AXRadioButton", "Buy", 100.0, 100.0, 13.0, 13.0), el("AXStaticText", "Buy", 120.0, 98.0, 30.0, 16.0)], more].concat();
        assert!(names_a_choice("Buy", (130.0, 105.0), &page(vec![])));
        // Another place, a button under it, or no choice beside it.
        assert!(!names_a_choice("Buy", (130.0, 305.0), &page(vec![])));
        assert!(!names_a_choice("Buy", (130.0, 105.0), &page(vec![el("AXButton", "Buy", 110.0, 90.0, 60.0, 30.0)])));
        assert!(!names_a_choice("Buy", (130.0, 105.0), &[el("AXRadioButton", "Buy", 100.0, 300.0, 13.0, 13.0), el("AXStaticText", "Buy", 120.0, 98.0, 30.0, 16.0)]));
        assert!(!names_a_choice("Sell", (130.0, 105.0), &page(vec![])));
    }

    #[test]
    fn only_a_smaller_window_over_another_is_one_to_close() {
        let (big, small) = ([0.0, 30.0, 1500.0, 900.0], [500.0, 270.0, 360.0, 400.0]);
        assert_eq!(window_over(&[small, big], (510.0, 280.0)), Some(0));
        assert_eq!(window_over(&[small, big], (20.0, 40.0)), None, "the app's own window");
        assert_eq!(window_over(&[small], (510.0, 280.0)), None, "the only window");
        assert_eq!(window_over(&[big, small], (510.0, 280.0)), None);
        assert_eq!(window_over(&[[0.0, 30.0, 1400.0, 900.0], big], (20.0, 40.0)), None, "two documents");
    }

    #[test]
    fn the_whole_dialog_under_a_control_does_not_cover_it_and_what_lies_on_it_does() {
        let of = |role: &str, name: &str, r: [f64; 4]| Element { role: role.into(), name: name.into(), x: r[0], y: r[1], w: r[2], h: r[3], ..Default::default() };
        let path = of("AXStaticText", "PathInput", [860.0, 242.0, 210.0, 24.0]);
        // The hit test names the dialog the field is drawn in.
        assert!(hit_matches(&of("AXStaticText", "ExportDialog", [396.0, 116.0, 720.0, 662.0]), &path));
        for (role, name) in [("AXButton", "Replace"), ("AXPopUpButton", "Format"), ("AXMenuItem", "Copy"), ("AXSheet", "Save"), ("AXTextField", "Name")] {
            assert!(!hit_matches(&of(role, name, [700.0, 200.0, 400.0, 200.0]), &path), "{role}");
        }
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


    fn part(role: &str, name: &str, x: f64, y: f64, w: f64, h: f64) -> Element {
        Element { role: role.into(), name: name.into(), x, y, w, h, ..Default::default() }
    }

    #[test]
    fn the_control_at_the_aim_keeps_a_click_that_a_part_of_the_label_would_take() {
        // A table row: a box to tick, and its number as a text beside it.
        let tick = part("AXCheckBox", "Select Evening class (48213-2)", 270.0, 560.0, 16.0, 16.0);
        let number = part("AXStaticText", "48213-2", 400.0, 556.0, 60.0, 20.0);
        for label in ["Add to basket 48213-2", "48213-2 checkbox", "select 48213-2"] {
            match resolve(label, (277.0, 567.0), Some(&tick), &[number.clone(), tick.clone()]) {
                Resolved::Click { x, y, how, el: Some(e), verified: true, .. } => assert_eq!(((x, y), how, e.role.as_str()), ((277.0, 567.0), BY_AIM, "AXCheckBox"), "{label}"),
                r => panic!("{label}: {r:?}"),
            }
        }
        let row = part("AXButton", "Invoice 48213 of May", 270.0, 560.0, 90.0, 20.0);
        let r = resolve("open 48213", (277.0, 567.0), Some(&row), &[part("AXStaticText", "48213", 400.0, 556.0, 60.0, 20.0), row.clone()]);
        assert!(matches!(r, Resolved::Click { how: BY_AIM, .. }), "{r:?}");
        // The box of another row, one that says nothing of the label, one
        // that may do harm the label does not speak of: named, not pressed.
        let other = part("AXCheckBox", "Select Evening class (48213-4)", 270.0, 560.0, 16.0, 16.0);
        let delete = part("AXButton", "Delete 48213-2", 270.0, 560.0, 90.0, 20.0);
        let price = part("AXButton", "Get 48213-2 for $20", 270.0, 560.0, 90.0, 20.0);
        let plain = part("AXCheckBox", "Subscribe", 270.0, 560.0, 16.0, 16.0);
        for u in [other, delete, price, plain] {
            let r = resolve("Add to basket 48213-2", (277.0, 567.0), Some(&u), &[number.clone(), u.clone()]);
            assert_eq!(r, Resolved::Refuse { there: u.describe() });
        }
    }

    #[test]
    fn a_text_with_a_part_of_the_label_never_takes_the_click() {
        let page = part("AXWebArea", "Classes", 0.0, 0.0, 1000.0, 600.0);
        let basket = part("AXStaticText", "Basket", 300.0, 300.0, 60.0, 20.0);
        // Near or far, with or without an aim.
        for aim in [(330.0, 360.0), (700.0, 500.0), (-1.0, -1.0)] {
            let under = (aim.0 > 0.0).then_some(&page);
            let r = resolve("Add to basket", aim, under, &[page.clone(), basket.clone()]);
            assert!(!matches!(&r, Resolved::Click { el: Some(e), .. } if e.role == "AXStaticText"), "{aim:?} {r:?}");
        }
        // Another control with a part of it is taken as before.
        let button = part("AXButton", "Basket", 600.0, 300.0, 60.0, 20.0);
        assert!(matches!(resolve("Open basket", (620.0, 340.0), Some(&page), &[page.clone(), basket, button]), Resolved::Click { el: Some(e), .. } if e.role == "AXButton"));
        // A text that holds the whole label takes it nearby, not from afar.
        let modes = part("AXStaticText", "Away, Home, Night", 860.0, 170.0, 100.0, 20.0);
        assert!(matches!(resolve("Night", (900.0, 200.0), Some(&page), &[page.clone(), modes.clone()]), Resolved::Click { el: Some(_), .. }));
        assert!(matches!(resolve("Night", (330.0, 560.0), Some(&page), &[page.clone(), modes.clone()]), Resolved::Click { x: 330.0, y: 560.0, .. }));
        assert!(matches!(resolve("Night", (-1.0, -1.0), None, &[page, modes]), Resolved::Click { el: Some(_), .. }));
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
