//! Text for a control goes into that control or nowhere. A list, a tick box
//! and a button take no text: typed there, it went into the field that had
//! the keyboard before, or into the page's only field ("4" guests replaced
//! the name, and the form was sent so). A list gets the item with that name
//! chosen. What was filled in is read again before a button is pressed.
use super::*;
use crate::target::editable;

/// The last thing clicked, when nothing but looking came after it.
#[derive(Clone)]
pub(super) struct Aimed {
    pub label: String,
    pub el: Option<Element>,
    /// What had the keyboard before the click.
    pub before: Option<Element>,
    pub for_typing: bool,
}

/// A value clicked in a list, and the button that opened the list.
pub(super) struct Picked {
    app: String,
    of: Element,
    item: Element,
}

/// A field or list that was filled in, and what it read then.
pub(super) struct Filled {
    app: String,
    el: Element,
    reads: String,
    pressed: bool,
}

fn list(e: &Element) -> bool {
    matches!(e.role.as_str(), "AXPopUpButton" | "AXMenuButton")
}

fn one_line(e: &Element) -> bool {
    editable(e) && e.role != "AXTextArea"
}

pub(super) fn same(a: &Element, b: &Element) -> bool {
    a.role == b.role && a.name == b.name && (a.x - b.x).abs() < 4.0 && (a.y - b.y).abs() < 4.0
}

/// Whether the field with the keyboard is the one that was clicked, though it
/// reads otherwise now: in its place and without a name, or under its name,
/// which no other field has, where a page drew it anew or moved it.
fn same_field(now: &Element, clicked: &Element, shown: &[Element]) -> bool {
    let named = |e: &Element| !e.name.trim().is_empty() && e.name == clicked.name;
    let in_place = (now.x - clicked.x).abs() < 4.0 && (now.y - clicked.y).abs() < 4.0;
    editable(now) && editable(clicked) && if in_place { named(now) || now.name.trim().is_empty() } else { named(now) && shown.iter().filter(|e| editable(e) && named(e)).count() == 1 }
}

fn plain(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// What a page draws on a list to show that it opens.
const ARROWS: &str = "▾▼▿▽⌄⏷🔽▴▲△⌃⏶";

fn letters(t: &str) -> String {
    t.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// A plain number without what does not count: "20.00" and "20" are both
/// "20", "0,50" is "0.5". None for anything else, and where a mark may stand
/// for thousands ("1.000").
fn plain_number(t: &str) -> Option<String> {
    let t = t.trim().replace('−', "-");
    let (sign, t) = t.strip_prefix('-').map_or(("", t.as_str()), |t| ("-", t));
    let (whole, part) = t.split_once(['.', ',']).unwrap_or((t, ""));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if whole.is_empty() || !digits(whole) || !digits(part) || whole.len() > 1 && whole.starts_with('0') || part.len() == 3 && whole != "0" {
        return None;
    }
    let part = part.trim_end_matches('0');
    Some(if part.is_empty() { format!("{sign}{whole}") } else { format!("{sign}{whole}.{part}") })
}

/// Whether a field that reads `now` holds what was put into it.
fn holds(now: &str, put: &str) -> bool {
    match (plain_number(now), plain_number(put)) {
        (Some(a), Some(b)) => a == b,
        _ => letters(now) == letters(put),
    }
}

fn words_of(e: &Element) -> &str {
    if e.name.trim().is_empty() { &e.value } else { &e.name }
}

/// How many controls of this name are shown.
fn standing(shown: &[Element], name: &str) -> usize {
    shown.iter().filter(|e| e.name == name && !matches!(e.role.as_str(), "AXStaticText" | "AXHeading")).count()
}

/// The field or list that a plain text on a page stands before or right
/// above, where the page did not tie the two together: one without a name of
/// its own. "Topping" and then a list with no name.
fn beside(text: &Element, all: &[Element]) -> Option<Element> {
    let mid = text.y + text.h / 2.0;
    let free: Vec<&Element> = all.iter().filter(|e| (editable(e) || list(e)) && e.name.trim().is_empty() && e.w > 0.0 && e.h > 0.0).collect();
    let next = free.iter().filter(|e| e.y < mid && mid < e.y + e.h && (-4.0..=80.0).contains(&(e.x - text.x - text.w))).min_by(|a, b| a.x.total_cmp(&b.x));
    let under = || free.iter().filter(|e| (-2.0..=20.0).contains(&(e.y - text.y - text.h)) && (e.x - text.x).abs() <= 14.0).min_by(|a, b| a.y.total_cmp(&b.y));
    next.or_else(under).map(|e| (*e).clone())
}

/// The items a value may mean: those of that name, else those that have it
/// as whole words ("4" for "4 guests").
fn meant(items: &[Element], v: &str) -> Vec<Element> {
    let v = plain(v);
    if v.is_empty() {
        return Vec::new();
    }
    let words = |t: &str| format!(" {} ", t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let exact: Vec<Element> = items.iter().filter(|e| plain(&e.name) == v).cloned().collect();
    if !exact.is_empty() || words(&v).trim().is_empty() {
        return exact;
    }
    items.iter().filter(|e| words(&plain(&e.name)).contains(&words(&v))).cloned().collect()
}

impl Run<'_> {
    /// Before typing: the answer instead of it, when what was clicked takes
    /// no text or did not get the keyboard. None: type.
    pub(super) fn not_there(&mut self, v: &str, entry: &mut Value) -> Result<Option<Next>> {
        let nothing = |why: String| Ok(Some(Next::Failed(json!({"ok": false, "error": format!("nothing was typed: {why}")}))));
        self.typing_for = None;
        // The field was never clicked: the text would go wherever the
        // keyboard is, or nowhere. Told once, in case it is there already.
        if let Some(before) = self.field_missed.take() {
            let moved = self.d.focused().is_some_and(|n| editable(&n) && !before.is_some_and(|b| same(&n, &b)));
            if !moved {
                return nothing("the click on the field before this was not made, so the keyboard may be somewhere else. Look at the picture: click the field once more, right on the text or number in it, then type. When the picture shows the cursor in that field already, send the text again".into());
            }
        }
        let Some(aim) = self.aimed.take() else { return Ok(None) };
        let name = safety::short(if aim.label.trim().is_empty() { aim.el.as_ref().map_or("", |e| &e.name) } else { &aim.label }).to_string();
        let mut target = aim.el.clone();
        if aim.for_typing {
            self.typing_for = Some((name.clone(), aim.el.clone()));
        }
        // The label next to a control: the control is what is meant.
        if target.as_ref().is_none_or(|e| matches!(e.role.as_str(), "AXStaticText" | "AXGroup")) {
            let names = [Some(aim.label.clone()), target.as_ref().map(|e| e.name.clone())];
            let named = |e: &Element| names.iter().flatten().any(|n| !n.trim().is_empty() && plain(n) == plain(&e.name));
            let all: Vec<Element> = self.d.window_elements().into_iter().filter(|e| (editable(e) || list(e) || e.role == "AXCheckBox") && named(e)).collect();
            if let [one] = all.as_slice() {
                target = Some(one.clone());
                if editable(one) {
                    self.into_field(one)?;
                }
            } else if let Some(text) = target.clone().filter(|e| e.role == "AXStaticText" && all.is_empty()) {
                let shown = self.d.window_elements();
                if let Some(e) = beside(&text, &shown) {
                    entry["field_beside_the_text"] = json!(e.describe());
                    if editable(&e) {
                        self.into_field(&e)?;
                    }
                    target = Some(e);
                }
            }
        }
        let Some(target) = target else { return Ok(None) };
        let mut now = self.d.focused();
        let stayed = |now: &Option<Element>| matches!((now, &aim.before), (Some(n), Some(b)) if one_line(n) && same(n, b));
        // A list or a button may open a field of its own to type into.
        let opened = |now: &Option<Element>| now.as_ref().is_some_and(editable) && !matches!((now, &aim.before), (Some(n), Some(b)) if same(n, b));
        if editable(&target) {
            let inside = |now: &Option<Element>| now.as_ref().is_some_and(|n| same(n, &target));
            if stayed(&now) && !inside(&now) {
                let (x, y) = target.center();
                let _ = self.d.focus_field(x, y);
                // A page may tell of the new focus a moment late.
                let t = Instant::now();
                loop {
                    now = self.d.focused();
                    if inside(&now) || !stayed(&now) || t.elapsed() > Duration::from_millis(400) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                let shown = self.d.window_elements();
                if stayed(&now) && !inside(&now) && !now.as_ref().is_some_and(|n| same_field(n, &target, &shown)) {
                    // A done that follows is not taken without this text.
                    self.typed_missing = Some(v.trim().to_string()).filter(|t| !t.is_empty());
                    return nothing(format!("the keyboard stayed in “{}” and did not go to “{name}”. Click “{name}” itself and look before typing", now.map(|n| n.name).unwrap_or_default()));
                }
            }
            return Ok(None);
        }
        if list(&target) {
            let (x, y) = target.center();
            if let Some(names) = self.d.list_items(x, y) {
                return self.choose_unseen(&target, names, v, entry).map(Some);
            }
            if opened(&now) {
                return Ok(None);
            }
            return self.choose(&target, v, entry).map(Some);
        }
        if matches!(target.role.as_str(), "AXCheckBox" | "AXRadioButton" | "AXSwitch") && (aim.for_typing || stayed(&now)) && !opened(&now) {
            return nothing(format!("“{name}” is a tick box and takes no text. Set it with click"));
        }
        if aim.for_typing && matches!(target.role.as_str(), "AXButton" | "AXLink" | "AXMenuItem" | "AXTab" | "AXSlider") && !opened(&now) {
            // A button that shows its field a moment later.
            let t = Instant::now();
            while !opened(&now) && t.elapsed() < Duration::from_millis(500) {
                std::thread::sleep(Duration::from_millis(60));
                now = self.d.focused();
            }
            let fields: Vec<Element> = self.d.window_elements().into_iter().filter(crate::target::page_field).collect();
            let its_own = matches!(fields.as_slice(), [f] if crate::target::match_score(&aim.label, &f.name) > 0);
            if !opened(&now) && !its_own && (now.as_ref().is_some_and(one_line) || !fields.is_empty()) {
                return nothing(format!("“{name}” takes no text. Click the field the text is for, by its name"));
            }
        }
        Ok(None)
    }

    /// The keyboard into a field whose label was clicked: a text that a page
    /// did not tie to its field passes no focus on.
    fn into_field(&mut self, e: &Element) -> Result<()> {
        let (x, y) = e.center();
        let within = |n: &Element| editable(n) && crate::target::gap(e, n.center()) <= 0.0;
        if !self.d.focused().is_some_and(|n| within(&n)) {
            if !self.d.focus_field(x, y).unwrap_or(false) {
                self.go_on()?;
                self.d.click(x.round() as i32, y.round() as i32)?;
                self.own_click();
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        Ok(())
    }

    /// Texts that came up around a list or field since `before`: the items of
    /// a list the page draws itself.
    fn came_up(&mut self, of: &Element, before: &[Element]) -> Vec<Element> {
        let near = |e: &Element| e.x < of.x + of.w + 60.0 && e.x + e.w > of.x - 60.0 && e.y > of.y - 420.0 && e.y < of.y + of.h + 420.0;
        // The text inside the field itself.
        let own = |e: &Element| e.x >= of.x - 1.0 && e.y >= of.y - 1.0 && e.x + e.w <= of.x + of.w + 1.0 && e.y + e.h <= of.y + of.h + 1.0;
        let mut out: Vec<Element> = Vec::new();
        let mut all = self.d.window_elements();
        all.extend(self.d.window_texts());
        for e in all {
            let text = words_of(&e).trim().to_string();
            let item = matches!(e.role.as_str(), "AXStaticText" | "AXMenuItem" | "AXRow" | "AXCell" | "AXButton" | "AXGroup" | "AXRadioButton");
            let old = before.iter().any(|b| words_of(b).trim() == text && (b.x - e.x).abs() < 4.0 && (b.y - e.y).abs() < 4.0);
            let twin = |o: &Element| o.name == text && (o.center().1 - e.center().1).abs() < 8.0;
            if item && !text.is_empty() && e.w > 0.0 && e.h > 0.0 && near(&e) && !own(&e) && !old && !out.iter().any(twin) {
                out.push(Element { name: text, ..e });
            }
        }
        out
    }

    /// An item of a list that this desktop cannot show open, and what the
    /// list reads after it.
    fn choose_unseen(&mut self, of: &Element, names: Vec<String>, v: &str, entry: &mut Value) -> Result<Next> {
        let name = safety::short(&of.name).to_string();
        let items: Vec<Element> = names.iter().enumerate().map(|(i, n)| Element { role: "AXMenuItem".into(), name: n.clone(), x: i as f64, ..Default::default() }).collect();
        let found = meant(&items, v);
        let [one] = found.as_slice() else {
            return Ok(Next::Failed(json!({"ok": false, "error": format!("nothing was typed or chosen: “{name}” is a list, and not exactly one of its items is “{}”", safety::short(v)), "items": names.iter().take(30).collect::<Vec<_>>()})));
        };
        let ((x, y), n) = (of.center(), one.x as usize);
        let (changed, settle) = self.act((-9999, -9999), self.policy, |d| d.choose_item(x, y, n))?;
        entry["settle_ms"] = json!(settle.round());
        entry["chose_in_list"] = json!(one.name);
        self.t.undo_partial = true;
        self.reads_chosen(of, &one.name, &name, changed)
    }

    /// Whether a list shows the item that was chosen in it.
    fn reads_chosen(&mut self, of: &Element, one: &str, name: &str, changed: f64) -> Result<Next> {
        let (cx, cy) = of.center();
        let t = Instant::now();
        let mut now = None;
        while t.elapsed() < Duration::from_millis(900) {
            now = self.d.field_at(cx, cy).filter(|e| e.role == of.role).map(|e| words_of(&Element { name: e.value.clone(), value: e.name.clone(), ..e }).to_string()).filter(|t| !t.trim().is_empty());
            // A list drawn by the page may tell its choice in its name only.
            // So may the arrow of the list stand with it: "Express ▾".
            let bare = |t: &str| plain(t.trim_matches(|c: char| c.is_whitespace() || ARROWS.contains(c)));
            if now.as_deref().is_some_and(|n| plain(n) == plain(one) || !bare(n).is_empty() && bare(n) == bare(one) || of.name.trim() != n.trim() && plain(n).ends_with(&plain(one))) {
                self.typed_missing = None;
                self.filled_in(of, now.as_deref().unwrap_or(one));
                return Ok(Next::Ok(json!({"ok": true, "chosen": one, "screen_changed_percent": round1(changed), "note": format!("“{name}” is a list: the item was chosen, nothing was typed")})));
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        match now {
            Some(now) => {
                self.typed_missing = Some(one.to_string());
                Ok(Next::Failed(json!({"ok": false, "field_now_reads": safety::short(&now), "error": format!("“{name}” still does not show “{}”. Open it with click and click the item", safety::short(one))})))
            }
            None => Ok(Next::Ok(json!({"ok": true, "chosen": one, "note": format!("“{name}” is a list: “{}” was clicked in it. What it shows now could not be read: check the picture", safety::short(one))}))),
        }
    }

    /// After typing into a field that offers items for what is typed: the
    /// text alone is no choice there. Chooses the one item it names. None:
    /// nothing was offered.
    pub(super) fn pick_offered(&mut self, field: &Element, before: &[Element], v: &str) -> Result<Option<Next>> {
        let t = Instant::now();
        let mut offered;
        let one = loop {
            offered = self.came_up(field, before);
            let found = self.the_one(&offered, v);
            let waited = t.elapsed();
            // What is offered while a page still looks for more is no answer.
            if found.is_some() && waited > Duration::from_millis(150) {
                break found;
            }
            if waited > Duration::from_millis(if offered.is_empty() { 700 } else { 2500 }) || self.ctl.stopped() {
                break None;
            }
            std::thread::sleep(Duration::from_millis(80));
        };
        let Some(one) = one else {
            if offered.is_empty() {
                return Ok(None);
            }
            self.typed_missing = Some(v.trim().to_string());
            let mut names: Vec<String> = offered.iter().take(30).map(|e| safety::short(&e.name)).collect();
            names.dedup();
            return Ok(Some(Next::Failed(json!({"ok": false, "error": format!("the text was typed, and the field offers items to choose from, but not exactly one of them is “{}”. Click the right one before anything else", safety::short(v)), "items": names}))));
        };
        let (x, y) = (one.center().0 / self.points.0 * 1000.0, one.center().1 / self.points.1 * 1000.0);
        let done = self.execute(&FnCall { id: String::new(), name: "click".into(), args: json!({"label": one.name, "x": x, "y": y}) }, 0.0)?;
        self.aimed = None;
        Ok(Some(match done {
            Next::Ok(_) => Next::Ok(json!({"ok": true, "chosen": one.name})),
            other => other,
        }))
    }

    /// The items of an open list. Never the menu bar's.
    fn items(&mut self, of: &Element) -> Vec<Element> {
        let near = |e: &Element| e.role == "AXMenuItem" && !e.name.trim().is_empty() && e.w > 0.0 && e.h > 0.0 && e.y > 24.0 && e.x < of.x + of.w + 60.0 && e.x + e.w > of.x - 60.0;
        self.d.elements().into_iter().filter(near).collect()
    }

    fn wait_items(&mut self, of: &Element) -> Vec<Element> {
        let t = Instant::now();
        loop {
            let found = self.items(of);
            if !found.is_empty() || t.elapsed() > Duration::from_millis(700) || self.ctl.stopped() {
                return found;
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }

    /// The one item a value names. Chrome lists each item twice, the second
    /// time at a place where another one is: what a click there would reach
    /// decides.
    fn the_one(&mut self, items: &[Element], v: &str) -> Option<Element> {
        let all = meant(items, v);
        let mut there: Vec<Element> = all.iter().filter(|e| self.d.element_at(e.center().0, e.center().1).is_some_and(|h| h.role == e.role && h.name == e.name && (h.y - e.y).abs() < 4.0)).cloned().collect();
        there.dedup_by(|a, b| same(a, b));
        match (there.as_slice(), all.as_slice()) {
            ([one], _) | ([], [one]) => Some(one.clone()),
            _ => None,
        }
    }

    /// Choose the item a value names in a list.
    fn choose(&mut self, of: &Element, v: &str, entry: &mut Value) -> Result<Next> {
        let grid = |e: &Element, points: (f64, f64)| (e.center().0 / points.0 * 1000.0, e.center().1 / points.1 * 1000.0);
        let name = safety::short(&of.name).to_string();
        let mut items = self.wait_items(of);
        // Not a menu of the system's: texts of the page that were not there at
        // the last look. A click may have closed such a list again.
        let mut before = self.cached.clone();
        for _ in 0..2 {
            if items.is_empty() && !before.is_empty() {
                items = self.came_up(of, &before);
                // A number that went on is no item: the list is closed.
                if self.the_one(&items, v).is_none() {
                    items.clear();
                }
            }
            if !items.is_empty() {
                break;
            }
            before = self.d.window_elements();
            before.extend(self.d.window_texts());
            if of.name.trim().is_empty() {
                // Nothing to name it by; opening a list changes nothing yet.
                let (x, y) = of.center();
                self.act((-9999, -9999), self.policy, |d| d.click(x.round() as i32, y.round() as i32))?;
                self.pointer = self.d.cursor();
                items = self.wait_items(of);
            } else {
                let (x, y) = grid(of, self.points);
                match self.execute(&FnCall { id: String::new(), name: "click".into(), args: json!({"label": of.name, "x": x, "y": y}) }, 0.0)? {
                    Next::Ok(_) => items = self.wait_items(of),
                    other => return Ok(other),
                }
            }
            self.aimed = None;
            if items.is_empty() {
                items = self.came_up(of, &before);
            }
        }
        if items.is_empty() {
            return Ok(Next::Failed(json!({"ok": false, "error": format!("nothing was typed: “{name}” is a list and takes no text, and its items could not be read. Look at the picture, open it with click and click the item")})));
        }
        let Some(one) = self.the_one(&items, v) else {
            let _ = self.d.key("escape");
            let mut names: Vec<String> = Vec::new();
            for e in &items {
                let n = safety::short(&e.name).to_string();
                if names.len() < 30 && !names.contains(&n) {
                    names.push(n);
                }
            }
            return Ok(Next::Failed(json!({"ok": false, "error": format!("nothing was typed or chosen: “{name}” is a list, and not exactly one of its items is “{}”", safety::short(v)), "items": names})));
        };
        let (x, y) = grid(&one, self.points);
        match self.execute(&FnCall { id: String::new(), name: "click".into(), args: json!({"label": one.name, "x": x, "y": y}) }, 0.0)? {
            Next::Ok(_) => {}
            other => {
                if !self.items(of).is_empty() {
                    let _ = self.d.key("escape");
                }
                return Ok(other);
            }
        }
        self.aimed = None;
        entry["chose_in_list"] = json!(one.name);
        self.reads_chosen(of, &one.name, &name, 0.0)
    }

    /// Remember what a field or list reads now that it is filled in.
    pub(super) fn filled_in(&mut self, el: &Element, reads: &str) {
        // Without a name it cannot be told from its neighbours later. A list
        // is told by its place.
        if el.name.trim().is_empty() && !list(el) || el.role == "AXTextArea" || reads.len() > 2000 || el.name.to_lowercase().contains("address and search") {
            return;
        }
        let app = self.d.front_app().unwrap_or_default();
        self.filled.retain(|f| !(f.app == app && f.el.role == el.role && f.el.name == el.name && (f.el.x - el.x).abs() < 4.0 && (!el.name.trim().is_empty() || (f.el.y - el.y).abs() < 4.0)));
        self.filled.push(Filled { app, el: el.clone(), reads: reads.to_string(), pressed: false });
        if self.filled.len() > 40 {
            self.filled.remove(0);
        }
    }

    /// The text a key left in the field with the keyboard is meant.
    pub(super) fn edited_here(&mut self) {
        let Some(e) = self.d.focused().filter(|e| one_line(e)) else { return };
        let same = |f: &Filled| f.el.role == e.role && f.el.name == e.name;
        let mut at = self.filled.iter().position(|f| same(f) && (f.el.x - e.x).abs() < 4.0);
        // The one filled last may have moved with this key: its text is not
        // where it was.
        if at.is_none()
            && let Some(f) = self.filled.last().filter(|f| same(f) && !e.name.trim().is_empty())
        {
            let (x, y) = f.el.center();
            let stays = self.d.field_at(x, y).is_some_and(|n| n.role == e.role && n.name == e.name && holds(&n.value, &f.reads));
            at = (!stays).then_some(self.filled.len() - 1);
        }
        if let (Some(i), Some(now)) = (at, self.d.focused_value()) {
            self.filled[i].reads = now;
            if (self.filled[i].el.x - e.x).abs() >= 4.0 {
                self.filled[i].el = e;
            }
        }
    }

    /// Fields that no longer read what was put into them, each told once.
    /// Right after typing (`moved` false) they still stand where they did.
    pub(super) fn changed_fields(&mut self, moved: bool) -> Vec<String> {
        if self.filled.is_empty() {
            return Vec::new();
        }
        let app = self.d.front_app().unwrap_or_default();
        let shown = if moved { self.d.window_elements() } else { Vec::new() };
        let typed_in = if moved { None } else { self.d.focused() };
        let mut wrong = Vec::new();
        let mut filled = std::mem::take(&mut self.filled);
        filled.retain_mut(|f| {
            if f.app != app {
                return true;
            }
            let twins: Vec<&Element> = shown.iter().filter(|e| e.role == f.el.role && e.name == f.el.name).collect();
            let place = match twins.as_slice() {
                [one] if !f.el.name.trim().is_empty() => one.center(),
                _ => f.el.center(),
            };
            let Some(now) = self.d.field_at(place.0, place.1).filter(|e| e.role == f.el.role && e.name == f.el.name) else { return true };
            if holds(&now.value, &f.reads) {
                return true;
            }
            // The field just typed into, which moved since: a page puts each
            // entry before it. It is no other field.
            let (x, y) = now.center();
            if typed_in.as_ref().is_some_and(|t| t.role == now.role && t.name == now.name && x >= t.x && x <= t.x + t.w && y >= t.y && y <= t.y + t.h) {
                return false;
            }
            // A page empties its fields once it took them.
            if f.pressed && now.value.trim().is_empty() {
                return false;
            }
            wrong.push(format!("“{}” now reads “{}”, it was filled with “{}”", safety::short(&f.el.name), safety::short(&now.value), safety::short(&f.reads)));
            f.reads = now.value;
            true
        });
        self.filled = filled;
        wrong
    }

    /// Before a button that saves, sends or books: text that is known not to
    /// be in its field holds it back, once.
    pub(super) fn still_missing(&mut self) -> Option<Next> {
        let t = self.typed_missing.clone().filter(|t| self.missing_told.as_ref() != Some(t))?;
        // Its item was clicked in the list instead, and the page shows it.
        let one = crate::nav::fold(&t);
        if self.pressed_names.iter().rev().take(6).any(|n| crate::nav::fold(n) == one)
            && self.d.window_elements().iter().any(|e| crate::nav::fold(&e.name) == one || crate::nav::fold(&e.value) == one)
        {
            self.typed_missing = None;
            return None;
        }
        self.missing_told = Some(t.clone());
        Some(Next::Failed(json!({"ok": false, "error": format!("not pressed yet: “{}” is not in its field, so this would go out without it. Put it in first and check that the field shows it. If it is as it should be, press again", safety::short(&t))})))
    }

    /// At a look, with what the open dialog says: remembers what it was
    /// opened from, and tells when that has left the page since.
    pub(super) fn opened_from(&mut self, dialog: &[String]) -> Option<String> {
        if dialog.is_empty() {
            self.behind = None;
            return None;
        }
        if self.behind.is_some() {
            return self.left_the_page();
        }
        // The dialog came up with this look: what was pressed before it. Its
        // title often has the same words as the button.
        let shown = self.d.window_elements();
        let last = self.pressed_names.iter().rev().take(3).map(|n| (n.clone(), standing(&shown, n)));
        self.behind = Some(last.filter(|(_, count)| *count > 0).collect());
        None
    }

    /// An order that was filled, a job that ran, a seat that was sold while
    /// its dialog stood open: a change to it goes nowhere. Told once.
    fn left_the_page(&mut self) -> Option<String> {
        let behind = self.behind.as_ref().filter(|b| !b.is_empty())?;
        let shown = self.d.window_elements();
        let gone = behind.iter().find(|(n, was)| standing(&shown, n) < *was)?;
        let name = safety::short(&gone.0).to_string();
        // Closed by a press since the last look: its opener holds nothing back.
        if self.d.dialog_text().is_empty() {
            self.behind = None;
            return None;
        }
        self.behind = Some(Vec::new());
        Some(format!("“{name}”, which this dialog was opened from, has left the page while the dialog was open. It may be done, filled, sold or removed as it was, and a change made here now would go nowhere. Close the dialog, look what became of it, then do what is still missing of the task, such as a new one for the rest"))
    }

    /// Right before a button that saves or sends is pressed in a dialog.
    pub(super) fn left_before_the_press(&mut self) -> Option<Next> {
        self.left_the_page().map(|t| Next::Failed(json!({"ok": false, "error": format!("not pressed: {t}")})))
    }

    /// After a click: a value picked in the list that the button pressed before
    /// it opened. Such a button reads one of the values of its list, and has no
    /// name besides.
    pub(super) fn picked_in(&mut self, e: &Element) {
        if matches!(e.role.as_str(), "AXButton" | "AXPopUpButton" | "AXMenuButton" | "AXComboBox") {
            self.opener = Some(e.clone());
            return;
        }
        let Some(of) = self.opener.clone().filter(|o| o.value.trim().is_empty() && !same_words(&o.name, &e.name) && !e.name.trim().is_empty()) else { return };
        let apart = |i: &Element| crate::target::gap(&of, i.center()) > 0.0;
        if apart(e) && self.cached.iter().any(|i| i.role == e.role && same_words(&i.name, &of.name) && (i.x - e.x).abs() < 4.0 && apart(i)) {
            let app = self.d.front_app().unwrap_or_default();
            self.picked = Some(Picked { app, of, item: e.clone() });
        }
    }

    /// Before the next button, or the end: a value that was clicked in a list
    /// which has closed since, while its button still reads the old one. Told
    /// once. `at` is where the press goes: the button itself opens the list
    /// again.
    pub(super) fn not_taken(&mut self, at: Option<(f64, f64)>) -> Option<Next> {
        let p = self.picked.as_ref()?;
        if at.is_some_and(|at| crate::target::gap(&p.of, at) <= 0.0) {
            self.picked = None;
            return None;
        }
        if self.d.front_app().as_deref() != Some(&p.app) {
            return None;
        }
        let shown = self.d.window_elements();
        // Still open: it may wait for its own button (Apply).
        if shown.iter().any(|i| i.role == p.item.role && same_words(&i.name, &p.item.name)) {
            return None;
        }
        let p = self.picked.take()?;
        let old = shown.iter().any(|e| e.role == p.of.role && same_words(&e.name, &p.of.name) && crate::target::gap(e, p.of.center()) <= 0.0);
        // A field keeps its own name whatever is chosen: what it holds tells.
        let (x, y) = p.of.center();
        let old = old && (!crate::target::editable(&p.of) || self.d.text_at(x, y).is_some_and(|t| same_words(&t, &p.of.name)));
        old.then(|| Next::Failed(json!({"ok": false, "error": format!("not done yet: “{}” was clicked in a list, but the button that opened it still reads “{}”, so the choice was not taken. Open the list again, scroll until the item shows, choose it and check that the button reads it. If it is as it should be, do this again", safety::short(&p.item.name), safety::short(&p.of.name))})))
    }

    /// Right before a button is pressed.
    pub(super) fn form_changed(&mut self) -> Option<Next> {
        let wrong = self.changed_fields(true);
        for f in &mut self.filled {
            f.pressed = wrong.is_empty();
        }
        (!wrong.is_empty()).then(|| Next::Failed(json!({"ok": false, "error": format!("not pressed yet: {}. Put it right first. If it is as it should be, press again", wrong.join("; "))})))
    }
}

fn same_words(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_that_reads_back_equal_is_right() {
        for (now, put) in [("20.00", "20"), ("20,0", "20"), ("0.50", "0,5"), ("-3.10", "−3.1"), ("1,000", "1000"), ("1.000", "1000"), ("090 123 4567", "0901234567"), ("Ann ", "ann")] {
            assert!(holds(now, put), "{now} {put}");
        }
        for (now, put) in [("2.0", "20"), ("20.01", "20"), ("200", "20"), ("-20", "20"), ("1.000", "1"), ("901234567", "0901234567"), ("", "20"), ("Bob", "Ann")] {
            assert!(!holds(now, put), "{now} {put}");
        }
    }

    #[test]
    fn a_field_drawn_anew_is_the_one_that_was_clicked() {
        let f = |role: &str, name: &str, y: f64| Element { role: role.into(), name: name.into(), x: 40.0, y, w: 300.0, h: 30.0, ..Default::default() };
        let clicked = f("AXSearchField", "Find a book", 100.0);
        let twice = [f("AXTextField", "Find a book", 130.0), f("AXTextField", "Find a book", 300.0)];
        for (now, shown, same) in [
            (f("AXTextField", "Find a book", 100.0), &[][..], true),
            (f("AXTextField", "", 100.0), &[][..], true),
            (f("AXTextField", "Find a book", 130.0), &twice[..1], true),
            (f("AXTextField", "Find a book", 130.0), &twice[..], false),
            (f("AXTextField", "", 130.0), &twice[..1], false),
            (f("AXTextField", "Full name", 100.0), &[][..], false),
            (f("AXButton", "Find a book", 100.0), &[][..], false),
        ] {
            assert_eq!(same_field(&now, &clicked, shown), same, "{} {} {}", now.role, now.name, now.y);
        }
    }
}
