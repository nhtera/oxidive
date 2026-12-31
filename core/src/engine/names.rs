//! Lists of on-screen control names given to the planner.

/// Named controls of the frontmost app that are on screen, for the model to
/// pick from by name. Capped so a busy app does not flood the context.
pub(super) fn visible_names(all: &[crate::target::Element], screen: (f64, f64), n: usize) -> String {
    let mut names: Vec<String> = Vec::new();
    for e in all {
        let (cx, cy) = e.center();
        let on = cx >= 0.0 && cy >= 0.0 && cx <= screen.0 && cy <= screen.1 && e.w >= 4.0 && e.h >= 4.0;
        let name = e.name.trim();
        if on && !name.is_empty() && name.chars().count() <= 40 && !names.iter().any(|x| x == name || x.starts_with(&format!("{name} ="))) {
            let v = e.value.trim();
            names.push(if v.is_empty() || v.len() > 30 { name.to_string() } else { format!("{name} = {v}") });
        }
        if names.len() >= n {
            break;
        }
    }
    names.join(" | ")
}

/// The controls on screen as a numbered list, "[1] Save | [2] Wi-Fi = 1",
/// and the elements behind the numbers: the planner can click a row by its
/// number (cua-driver's rows). Names that repeat keep each their own row,
/// which is where a number helps most (two "Open" buttons).
pub(super) fn visible_rows(all: &[crate::target::Element], screen: (f64, f64), n: usize) -> (String, Vec<crate::target::Element>) {
    let mut rows: Vec<crate::target::Element> = Vec::new();
    let mut text: Vec<String> = Vec::new();
    for e in all {
        let (cx, cy) = e.center();
        let on = cx >= 0.0 && cy >= 0.0 && cx <= screen.0 && cy <= screen.1 && e.w >= 4.0 && e.h >= 4.0;
        let name = e.name.trim();
        if on && !name.is_empty() && name.chars().count() <= 40 && !rows.iter().any(|r| r.name == e.name && r.x == e.x && r.y == e.y) {
            let v = e.value.trim();
            let n = rows.len() + 1;
            text.push(if crate::target::area_text(e) { format!("[{n}] {name} (area, not a control)") } else if v.is_empty() || v.len() > 30 { format!("[{n}] {name}") } else { format!("[{n}] {name} = {v}") });
            rows.push(e.clone());
        }
        if rows.len() >= n {
            break;
        }
    }
    // Six “Turn on” in a list cannot be told apart: each says what it is by.
    let by: Vec<Option<String>> = rows.iter().enumerate().map(|(i, e)| stands_by(all, &rows, i, e)).collect();
    for (t, b) in text.iter_mut().zip(by) {
        if let Some(b) = b {
            t.push_str(&format!(" (by “{b}”)"));
        }
    }
    (text.join(" | "), rows)
}

/// What tells a control from the others of the same name: the text or heading
/// on its line to the left, or else above it, that lies nearer to it than to
/// any of the others.
fn stands_by(all: &[crate::target::Element], rows: &[crate::target::Element], i: usize, e: &crate::target::Element) -> Option<String> {
    let control = |r: &crate::target::Element| matches!(r.role.as_str(), "AXButton" | "AXCheckBox" | "AXSwitch" | "AXRadioButton" | "AXLink" | "AXPopUpButton" | "AXMenuButton" | "AXTextField" | "AXSlider");
    let same: Vec<_> = rows.iter().enumerate().filter(|(j, r)| *j != i && r.name == e.name && control(r)).map(|(_, r)| r).collect();
    if !control(e) || same.is_empty() {
        return None;
    }
    // How far the text is from a control: left of it on its line, or above.
    let far = |t: &crate::target::Element, c: &crate::target::Element| {
        let (tx, ty) = t.center();
        if ty >= c.y && ty <= c.y + c.h && tx < c.center().0 {
            Some((c.x - t.x - t.w).max(0.0))
        } else if ty < c.y && t.x < c.x + c.w && c.x < t.x + t.w {
            Some((c.y - t.y - t.h).max(0.0))
        } else {
            None
        }
    };
    all.iter()
        .filter(|t| matches!(t.role.as_str(), "AXStaticText" | "AXHeading"))
        .filter(|t| { let n = t.name.trim(); n != e.name.trim() && n.chars().count() <= 40 && n.chars().filter(|c| c.is_alphabetic()).count() > 1 })
        .filter_map(|t| far(t, e).filter(|d| *d <= 400.0 && !same.iter().any(|o| far(t, o).is_some_and(|f| f <= *d))).map(|d| (d, t)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, t)| t.name.trim().to_string())
}

/// The names of the controls closest to a point, nearest first, without repeats.
pub(super) fn nearby_names(all: &[crate::target::Element], aim: (f64, f64), n: usize) -> String {
    let mut v: Vec<&crate::target::Element> = all.iter().filter(|e| !e.name.trim().is_empty() && !crate::target::area_text(e)).collect();
    let d = |e: &crate::target::Element| {
        let (cx, cy) = e.center();
        (cx - aim.0).powi(2) + (cy - aim.1).powi(2)
    };
    v.sort_by(|a, b| d(a).total_cmp(&d(b)));
    let mut names: Vec<String> = Vec::new();
    for e in v {
        let name = e.name.trim().to_string();
        if !names.contains(&name) {
            names.push(name);
        }
        if names.len() >= n {
            break;
        }
    }
    if names.is_empty() { "none found".into() } else { names.join(", ") }
}

/// Whether clicking this control may change something Undo cannot reach.
/// Labels, rows, tabs, links and menu titles only navigate; buttons and menu
/// commands may act, except the few that only move around or close.
pub(super) fn changes_something(role: &str, name: &str) -> bool {
    const NAV: [&str; 9] = ["back", "forward", "done", "ok", "cancel", "close", "search", "show all", "new"];
    match role {
        "AXStaticText" | "AXRow" | "AXCell" | "AXMenuBarItem" | "AXLink" | "AXTab" | "AXOutlineRow" | "AXImage" | "AXGroup" => false,
        "AXButton" | "AXMenuItem" | "AXMenuButton" | "AXPopUpButton" => !NAV.contains(&name.trim().to_lowercase().as_str()),
        _ => true,
    }
}

pub(super) fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}


/// A key as a planner names it for a game: it sometimes sends the space bar as
/// the character itself.
pub(super) fn game_key(k: &str) -> String {
    if k.trim().is_empty() { "space".into() } else { k.to_string() }
}

/// What the bar says while a local game reflex plays.
pub(super) fn game_caption(tool: &str) -> &'static str {
    match tool {
        "flyer" => "Playing: flying through each gap",
        "platformer" => "Playing: planning each jump over the path ahead",
        "steer" => "Playing: steering from cell to cell",
        "aim" => "Playing: aiming each shot",
        "stack" => "Playing: bringing each piece to its place",
        _ => "Playing: pressing each note on time",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::target::Element;

    fn at(role: &str, name: &str, r: [f64; 4]) -> Element {
        Element { role: role.into(), name: name.into(), x: r[0], y: r[1], w: r[2], h: r[3], ..Default::default() }
    }

    #[test]
    fn controls_of_the_same_name_say_what_they_are_by() {
        // Cards side by side, listed column by column; the title is by none.
        let mut all = vec![at("AXHeading", "Office settings", [0.0, 0.0, 900.0, 20.0])];
        for (n, x, y) in [("Main network", 0.0, 50.0), ("Hall lights", 0.0, 200.0), ("Guest network", 300.0, 50.0)] {
            all.push(at("AXHeading", n, [x, y, 250.0, 20.0]));
            all.push(at("AXButton", "Turn on", [x, y + 30.0, 80.0, 30.0]));
        }
        all.push(at("AXButton", "Save", [0.0, 400.0, 80.0, 30.0]));
        let text = visible_rows(&all, (1000.0, 600.0), 40).0;
        for want in ["[3] Turn on (by “Main network”)", "[5] Turn on (by “Hall lights”)", "[7] Turn on (by “Guest network”)", "[8] Save"] {
            assert!(text.contains(want), "{text}");
        }
        assert!(text.ends_with("[8] Save"), "{text}");
        // A list with the text at the left of each button.
        let all: Vec<Element> = ["Rent", "Water"].iter().enumerate().flat_map(|(i, n)| [at("AXStaticText", n, [0.0, 40.0 * i as f64 + 45.0, 60.0, 18.0]), at("AXButton", "Pay", [300.0, 40.0 * i as f64 + 40.0, 60.0, 28.0])]).collect();
        assert_eq!(visible_rows(&all, (1000.0, 600.0), 40).0, "[1] Rent | [2] Pay (by “Rent”) | [3] Water | [4] Pay (by “Water”)");
        // One text over both, or none: nothing is made up.
        let all = [at("AXStaticText", "Prices", [0.0, 0.0, 700.0, 18.0]), at("AXButton", "Buy", [0.0, 30.0, 60.0, 28.0]), at("AXButton", "Buy", [300.0, 30.0, 60.0, 28.0])];
        assert!(!visible_rows(&all, (1000.0, 600.0), 40).0.contains("(by"));
    }
}
