//! Voice navigation in a web page over the Chrome link: page_nav.js finds
//! the parts, the words and the ends and scrolls there; which part a name
//! means is decided here (`nav::pick`), the same way as without the link.
use anyhow::Result;
use serde_json::{Value, json};

use crate::chrome::Cdp;
use crate::nav::{Edge, Part, pick};

const JS: &str = include_str!("page_nav.js");

fn run(c: &mut Cdp, page: &str, expr: &str) -> Result<Value> {
    c.evaluate(page, &format!("{JS};\n{expr}"))
}

/// Go to the part called `name`. None when no part is surely meant or it
/// could not be brought into view.
pub fn section(c: &mut Cdp, page: &str, name: &str, full: &str) -> Result<Option<(String, Value)>> {
    let v = run(c, page, "window.__oxNav.parts()")?;
    let parts: Vec<Part> = v
        .as_array()
        .into_iter()
        .flatten()
        .map(|p| Part { text: p["text"].as_str().unwrap_or("").into(), kind: p["kind"].as_str().unwrap_or("").into(), y: p["y"].as_f64().unwrap_or(0.0) })
        .collect();
    let Some(i) = pick(&parts, name, full) else { return Ok(None) };
    let r = run(c, page, &format!("window.__oxNav.go({i})"))?;
    Ok((r["ok"] == true).then(|| (parts[i].text.clone(), r)))
}

/// Find words: `step` 0 starts a search, 1 and -1 go to the next and the
/// previous match. None when the page does not have them.
pub fn find(c: &mut Cdp, page: &str, words: &str, step: i32) -> Result<Option<Value>> {
    let r = run(c, page, &format!("window.__oxNav.look({}, {step})", json!(words)))?;
    Ok((r["ok"] == true).then_some(r))
}

pub fn edge(c: &mut Cdp, page: &str, to: Edge) -> Result<Option<Value>> {
    let w = match to {
        Edge::Top => "top",
        Edge::Middle => "middle",
        Edge::Bottom => "bottom",
    };
    let r = run(c, page, &format!("window.__oxNav.edge('{w}')"))?;
    Ok((r["ok"] == true).then_some(r))
}

/// One smooth scroll by a share of the visible height; negative goes up.
pub fn page(c: &mut Cdp, page: &str, share: f64) -> Result<Option<Value>> {
    let r = run(c, page, &format!("window.__oxNav.page({share})"))?;
    Ok((r["ok"] == true).then_some(r))
}

/// Whether the page is Google Slides, and whether it is presenting.
pub fn slides(c: &mut Cdp, page: &str) -> Result<Option<bool>> {
    Ok(run(c, page, "window.__oxNav.slides()")?["presenting"].as_bool())
}
