//! Off by default: what a click chose from, for training and testing a small
//! local model that picks controls. One JSON line per click: the task, the
//! planner's label, the named controls at the last look and the one clicked.
//! It is kept apart from the run logs because those are shown to other
//! agents (MCP receipts); these lines stay in a folder only the user can read.
use std::io::Write as _;
use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};

use crate::target::Element;

/// Most controls kept per click.
const MAX_CONTROLS: usize = 400;
/// A day's file stops growing here.
const MAX_FILE: u64 = 20_000_000;

/// Names only: values (what a field holds) are left out, and so are password
/// fields. Keys, tokens and card numbers in a name are hidden.
fn clean(s: &str) -> String {
    crate::redact::text(s).0.chars().take(120).collect()
}

/// One line for the log. `chosen` is the control's place in `controls`,
/// null when the click matched none of them.
pub fn row(task: &str, app: &str, seen: &[Element], screen: (f64, f64), entry: &Value) -> Value {
    let on: Vec<&Element> = seen
        .iter()
        .filter(|e| {
            let (cx, cy) = e.center();
            !e.name.trim().is_empty() && e.role != "AXSecureTextField" && e.w >= 4.0 && e.h >= 4.0 && cx >= 0.0 && cy >= 0.0 && cx <= screen.0 && cy <= screen.1
        })
        .take(MAX_CONTROLS)
        .collect();
    let t = &entry["target"];
    let chosen = match (t["x"].as_f64(), t["y"].as_f64(), t["what"].as_str()) {
        // The smallest control with that name under the point.
        (Some(x), Some(y), Some(what)) => on
            .iter()
            .enumerate()
            .filter(|(_, e)| e.describe() == what && x >= e.x - 1.0 && y >= e.y - 1.0 && x <= e.x + e.w + 1.0 && y <= e.y + e.h + 1.0)
            .min_by(|(_, a), (_, b)| (a.w * a.h).total_cmp(&(b.w * b.h)))
            .map(|(i, _)| i),
        _ => None,
    };
    let controls: Vec<Value> = on.iter().map(|e| json!([e.role, clean(&e.name), e.x.round(), e.y.round(), e.w.round(), e.h.round()])).collect();
    json!({
        "at": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        "task": crate::redact::text(task).0,
        "app": app,
        "label": clean(entry["args"]["label"].as_str().unwrap_or("")),
        "chosen": chosen,
        "clicked": t["what"].as_str().map(clean),
        "how": t["how"],
        "ok": entry["result"]["ok"],
        "changed": entry["result"]["screen_changed_percent"],
        "controls": controls,
    })
}

/// Add a line to today's file in `dir`, readable by the user only.
pub fn append(dir: &Path, row: &Value) -> Result<()> {
    use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    let day = row["at"].as_u64().unwrap_or(0) / 86_400;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(dir.join(format!("day-{day}.jsonl")))?;
    if f.metadata()?.len() < MAX_FILE {
        f.write_all(format!("{row}\n").as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn el(role: &str, name: &str, x: f64) -> Element {
        Element { role: role.into(), name: name.into(), value: "typed by the user".into(), x, y: 10.0, w: 40.0, h: 20.0 }
    }

    #[test]
    fn a_line_has_names_and_the_choice_but_no_values_passwords_or_keys() {
        let key = format!("sk-ant-{}", "a1".repeat(20));
        let seen = [el("AXTextField", "Name", 0.0), el("AXSecureTextField", "Password", 50.0), el("AXButton", "", 100.0), el("AXButton", &key, 150.0), el("AXButton", "Save", 200.0), el("AXButton", "Save", 5000.0)];
        let entry = json!({"args": {"label": "Save"}, "target": {"x": 220.0, "y": 20.0, "what": "AXButton \"Save\"", "how": "row"}, "result": {"ok": true}});
        let r = row("save it", "Notes", &seen, (1000.0, 600.0), &entry);
        assert_eq!(r["controls"].as_array().unwrap().len(), 3);
        assert_eq!(r["chosen"], json!(2));
        assert_eq!(r["controls"][2][1], json!("Save"));
        let text = r.to_string();
        assert!(!text.contains("typed by the user") && !text.contains("Password") && !text.contains(&key), "{text}");
    }
}
