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

fn same(a: &Element, b: &Element) -> bool {
    a.role == b.role && a.name == b.name && (a.x - b.x).abs() < 4.0 && (a.y - b.y).abs() < 4.0
}

fn plain(t: &str) -> String {
    t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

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
        // The label next to a control: the control is what is meant.
        if target.as_ref().is_none_or(|e| matches!(e.role.as_str(), "AXStaticText" | "AXGroup")) {
            let names = [Some(aim.label.clone()), target.as_ref().map(|e| e.name.clone())];
            let named = |e: &Element| names.iter().flatten().any(|n| !n.trim().is_empty() && plain(n) == plain(&e.name));
            let all: Vec<Element> = self.d.window_elements().into_iter().filter(|e| (editable(e) || list(e) || e.role == "AXCheckBox") && named(e)).collect();
            if let [one] = all.as_slice() {
                target = Some(one.clone());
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
                if stayed(&now) && !inside(&now) {
                    // A done that follows is not taken without this text.
                    self.typed_missing = Some(v.trim().to_string()).filter(|t| !t.is_empty());
                    return nothing(format!("the keyboard stayed in “{}” and did not go to “{name}”. Click “{name}” itself and look before typing", now.map(|n| n.name).unwrap_or_default()));
                }
            }
            return Ok(None);
        }
        if list(&target) {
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

    /// Choose the item a value names in a list.
    fn choose(&mut self, of: &Element, v: &str, entry: &mut Value) -> Result<Next> {
        let grid = |e: &Element, points: (f64, f64)| (e.center().0 / points.0 * 1000.0, e.center().1 / points.1 * 1000.0);
        let name = safety::short(&of.name).to_string();
        let mut items = self.wait_items(of);
        if items.is_empty() {
            let (x, y) = grid(of, self.points);
            match self.execute(&FnCall { id: String::new(), name: "click".into(), args: json!({"label": of.name, "x": x, "y": y}) }, 0.0)? {
                Next::Ok(_) => items = self.wait_items(of),
                other => return Ok(other),
            }
            self.aimed = None;
        }
        if items.is_empty() {
            return Ok(Next::Failed(json!({"ok": false, "error": format!("nothing was typed: “{name}” is a list and takes no text, and its items could not be read. Look at the picture, open it with click and click the item")})));
        }
        // Chrome lists each item twice, the second time at a place where
        // another one is: what a click there would reach decides.
        let all = meant(&items, v);
        let mut there: Vec<Element> = all.iter().filter(|e| self.d.element_at(e.center().0, e.center().1).is_some_and(|h| h.role == e.role && h.name == e.name && (h.y - e.y).abs() < 4.0)).cloned().collect();
        there.dedup_by(|a, b| same(a, b));
        let one = match (there.as_slice(), all.as_slice()) {
            ([one], _) | ([], [one]) => Some(one.clone()),
            _ => None,
        };
        let Some(one) = one else {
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
        let (cx, cy) = of.center();
        let t = Instant::now();
        let mut now = None;
        while t.elapsed() < Duration::from_millis(900) {
            now = self.d.field_at(cx, cy).filter(|e| e.role == of.role).map(|e| e.value).filter(|t| !t.trim().is_empty());
            if now.as_deref().is_some_and(|n| plain(n) == plain(&one.name)) {
                self.filled_in(of, &one.name);
                return Ok(Next::Ok(json!({"ok": true, "chosen": one.name, "note": format!("“{name}” is a list: the item was chosen, nothing was typed")})));
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        match now {
            Some(now) => Ok(Next::Failed(json!({"ok": false, "field_now_reads": safety::short(&now), "error": format!("“{name}” still does not show “{}”. Open it with click and click the item", safety::short(&one.name))}))),
            None => Ok(Next::Ok(json!({"ok": true, "chosen": one.name, "note": format!("“{name}” is a list: “{}” was clicked in it. What it shows now could not be read: check the picture", safety::short(&one.name))}))),
        }
    }

    /// Remember what a field or list reads now that it is filled in.
    pub(super) fn filled_in(&mut self, el: &Element, reads: &str) {
        // Without a name it cannot be told from its neighbours later.
        if el.name.trim().is_empty() || el.role == "AXTextArea" || reads.len() > 2000 || el.name.to_lowercase().contains("address and search") {
            return;
        }
        let app = self.d.front_app().unwrap_or_default();
        self.filled.retain(|f| !(f.app == app && f.el.role == el.role && f.el.name == el.name && (f.el.x - el.x).abs() < 4.0));
        self.filled.push(Filled { app, el: el.clone(), reads: reads.to_string(), pressed: false });
        if self.filled.len() > 40 {
            self.filled.remove(0);
        }
    }

    /// The text a key left in the field with the keyboard is meant.
    pub(super) fn edited_here(&mut self) {
        if let Some(e) = self.d.focused().filter(|e| one_line(e))
            && let Some(f) = self.filled.iter_mut().find(|f| f.el.role == e.role && f.el.name == e.name && (f.el.x - e.x).abs() < 4.0)
            && let Some(now) = self.d.focused_value()
        {
            f.reads = now;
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
        let mut wrong = Vec::new();
        let mut filled = std::mem::take(&mut self.filled);
        filled.retain_mut(|f| {
            if f.app != app {
                return true;
            }
            let twins: Vec<&Element> = shown.iter().filter(|e| e.role == f.el.role && e.name == f.el.name).collect();
            let place = match twins.as_slice() {
                [one] => one.center(),
                _ => f.el.center(),
            };
            let Some(now) = self.d.field_at(place.0, place.1).filter(|e| e.role == f.el.role && e.name == f.el.name) else { return true };
            if holds(&now.value, &f.reads) {
                return true;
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

    /// Right before a button is pressed.
    pub(super) fn form_changed(&mut self) -> Option<Next> {
        let wrong = self.changed_fields(true);
        for f in &mut self.filled {
            f.pressed = wrong.is_empty();
        }
        (!wrong.is_empty()).then(|| Next::Failed(json!({"ok": false, "error": format!("not pressed yet: {}. Put it right first. If it is as it should be, press again", wrong.join("; "))})))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_number_that_reads_back_equal_is_right() {
        for (now, put) in [("20.00", "20"), ("20,0", "20"), ("0.50", "0,5"), ("-3.10", "−3.1"), ("1,000", "1000"), ("1.000", "1000"), ("090 123 4567", "0901234567"), ("Ann ", "ann")] {
            assert!(super::holds(now, put), "{now} {put}");
        }
        for (now, put) in [("2.0", "20"), ("20.01", "20"), ("200", "20"), ("-20", "20"), ("1.000", "1"), ("901234567", "0901234567"), ("", "20"), ("Bob", "Ann")] {
            assert!(!super::holds(now, put), "{now} {put}");
        }
    }
}
