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
    (text.join(" | "), rows)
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
        _ => "Playing: pressing each note on time",
    }
}
