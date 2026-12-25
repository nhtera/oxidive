//! For a request about something still to come ("once each shows Open"): what
//! every page showed when it was first seen, and what has changed on it since.
//! Only what was read from the screen, never a guess at what is meant.
use std::time::Instant;

use crate::target::Element;

/// Told with the first look at a page.
pub const FIRST: &str = "The request speaks of something still to come, and this is the first look at this page: everything on it was already so. If the request announces things on their way (the user or someone else is opening, sending, adding or expecting them), one that is already in the awaited state here was so before them and is not one of them. Wait for one that changes, as long as another one that fits the words can still change; each of several needs its own change. If only this one can be meant, use it.";
/// Told with the changes.
pub const SINCE: &str = "changed_since_first_seen: rows of this page that are new or different since the first look at it, read by Oxidive; every other row is as it was then";

const MOST: usize = 12;

/// Whether the request names a condition or something still to come.
pub fn waits(request: &str) -> bool {
    let t = format!(" {} ", request.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    ["once", "when", "whenever", "if", "until", "as soon as", "after", "unless", "khi", "nếu", "neu", "đợi", "chờ", "đến lúc", "cho den khi"].iter().any(|w| t.contains(&format!(" {w} ")))
}

/// Whether the user wants Oxidive to stay with it: a condition as above, or
/// plain words for waiting and watching.
pub fn stays(request: &str) -> bool {
    let t = format!(" {} ", request.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    waits(request) || ["wait", "waiting", "keep", "stay", "watch", "monitor", "till", "eye on", "theo dõi", "canh", "trông", "đến khi", "tới khi", "đến lúc", "tới lúc"].iter().any(|w| t.contains(&format!(" {w} ")))
}

#[derive(Debug, Clone)]
struct Row {
    cells: Vec<(f64, String)>,
}

impl Row {
    fn name(&self) -> &str {
        &self.cells[0].1
    }
    fn said(&self) -> String {
        self.cells.iter().map(|c| c.1.as_str()).collect::<Vec<_>>().join(" | ")
    }
}

/// Without its digits, so that a clock or a countdown is the same text.
fn plain(t: &str) -> String {
    t.chars().filter(|c| !c.is_ascii_digit()).collect::<String>().to_lowercase()
}

fn rows(els: &[Element], screen: (f64, f64)) -> Vec<Row> {
    let mut at: Vec<(&Element, String)> = els
        .iter()
        .filter(|e| {
            let (x, y) = e.center();
            x >= 0.0 && y >= 0.0 && x <= screen.0 && y <= screen.1 && e.w >= 4.0 && (4.0..=80.0).contains(&e.h) && !e.role.starts_with("AXMenu") && !crate::safety::is_secure(&e.role)
        })
        .map(|e| (e, crate::notebook::line(if e.value.is_empty() || e.role == "AXStaticText" { e.name.clone() } else { format!("{} = {}", e.name, e.value) }.as_str(), 80)))
        .filter(|(_, t)| t.chars().any(char::is_alphanumeric))
        .collect();
    at.sort_by(|a, b| a.0.center().1.total_cmp(&b.0.center().1));
    let mut out: Vec<(f64, Row)> = Vec::new();
    for (e, t) in at {
        let y = e.center().1;
        match out.last_mut().filter(|(ry, _)| (y - ry).abs() <= 9.0) {
            // The same words twice at one place: a text inside its control.
            Some((_, r)) if r.cells.iter().any(|(x, o)| (x - e.x).abs() < 40.0 && *o == t) => {}
            Some((_, r)) => r.cells.push((e.x, t)),
            None => out.push((y, Row { cells: vec![(e.x, t)] })),
        }
    }
    for (_, r) in &mut out {
        r.cells.sort_by(|a, b| a.0.total_cmp(&b.0));
    }
    out.into_iter().map(|(_, r)| r).collect()
}

#[derive(Debug)]
struct Page {
    window: String,
    rows: Vec<Row>,
    /// Whether its first look was told.
    told: bool,
}

#[derive(Debug, Default)]
pub struct Awaited {
    pages: Vec<Page>,
    began: Option<Instant>,
}

/// What to tell with a look.
#[derive(Debug, PartialEq)]
pub enum Told {
    FirstSeen,
    Changed(Vec<String>),
    Nothing,
}

impl Awaited {
    /// `tell`: whether the request is known to wait for something. A spoken one
    /// may still be on its way when the first page is seen; the page is kept.
    pub fn look(&mut self, window: &str, els: &[Element], screen: (f64, f64), tell: bool) -> Told {
        self.began.get_or_insert_with(Instant::now);
        let now = rows(els, screen);
        if now.is_empty() {
            return Told::Nothing;
        }
        let cells = |r: &[Row]| r.iter().flat_map(|r| r.cells.iter().map(|c| plain(&c.1))).collect::<Vec<_>>();
        let here = cells(&now);
        // The same page: most of what it showed first is still there.
        let alike = |p: &Page| {
            let was = cells(&p.rows);
            was.iter().filter(|c| here.contains(c)).count() as f64 / was.len().max(here.len()).max(1) as f64
        };
        let best = self.pages.iter().enumerate().filter(|(_, p)| p.window == window).map(|(i, p)| (alike(p), i)).max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, i)) = best.filter(|b| b.0 >= 0.6) else {
            if self.pages.len() < 40 {
                self.pages.push(Page { window: window.into(), rows: now, told: tell });
            }
            return if tell { Told::FirstSeen } else { Told::Nothing };
        };
        if !tell {
            return Told::Nothing;
        }
        let page = &mut self.pages[i];
        let told = std::mem::replace(&mut page.told, true);
        let mut left: Vec<&Row> = page.rows.iter().collect();
        let mut out = Vec::new();
        // A row that is exactly as it was takes its old self first.
        let mut open: Vec<&Row> = Vec::new();
        for r in &now {
            match left.iter().position(|o| plain(&o.said()) == plain(&r.said())) {
                Some(i) => {
                    left.remove(i);
                }
                None => open.push(r),
            }
        }
        for r in open {
            // The old self keeps its name and at least one more cell in common, or its place in a two-part row.
            let i = left.iter().position(|o| plain(o.name()) == plain(r.name()) && o.cells.len().abs_diff(r.cells.len()) <= 1);
            let line = match i.map(|i| left.remove(i)) {
                Some(o) => format!("{} (first seen as: {})", r.said(), o.said()),
                None => format!("{} (not there at first)", r.said()),
            };
            if out.len() < MOST {
                out.push(line);
            }
        }
        match out.is_empty() {
            false => Told::Changed(out),
            true if told => Told::Nothing,
            true => Told::FirstSeen,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(rows: &[&[&str]]) -> Vec<Element> {
        let el = |(y, x, t): (usize, usize, &str)| Element { role: "AXStaticText".into(), name: t.into(), x: 60.0 + 260.0 * x as f64, y: 100.0 + 40.0 * y as f64, w: 90.0, h: 20.0, ..Default::default() };
        rows.iter().enumerate().flat_map(|(y, r)| r.iter().enumerate().map(move |(x, t)| (y, x, *t))).map(el).collect()
    }

    #[test]
    fn it_tells_what_was_so_at_first_from_what_came() {
        let mut a = Awaited::default();
        let s = (1000.0, 600.0);
        let list = |b: &str, left: &str| page(&[&["Boat", "Pier", "State"], &["Alma", "East", "Docked"], &["Bird", "East", b], &["Cora", "West", "At sea"], &["Fog in", left]]);
        assert_eq!(a.look("Port", &list("At sea", "90"), s, true), Told::FirstSeen);
        assert_eq!(a.look("Port", &list("At sea", "71"), s, true), Told::Nothing, "a countdown is no news");
        assert_eq!(a.look("Port", &page(&[&["Alma", "No flag", "Edit Alma"], &["Bird", "No flag", "Edit Bird"], &["Cora", "No flag", "Edit Cora"]]), s, true), Told::FirstSeen, "another page");
        assert_eq!(a.look("Port", &list("Docked", "60"), s, true), Told::Changed(vec!["Bird | East | Docked (first seen as: Bird | East | At sea)".into()]));
        // A second notice with the same words is one that was not there.
        let mut a = Awaited::default();
        a.look("Port", &page(&[&["Notices"], &["Ferry late"], &["Bridge up"], &["Tide low"]]), s, true);
        assert_eq!(a.look("Port", &page(&[&["Notices"], &["Ferry late"], &["Ferry late"], &["Bridge up"], &["Tide low"]]), s, true), Told::Changed(vec!["Ferry late (not there at first)".into()]));
    }

    #[test]
    fn a_page_seen_before_the_words_came_keeps_its_first_state() {
        let s = (1000.0, 600.0);
        let list = |b: &str| page(&[&["Boat", "State"], &["Alma", "Docked"], &["Bird", b], &["Cora", "At sea"]]);
        let mut a = Awaited::default();
        assert_eq!(a.look("Port", &list("At sea"), s, false), Told::Nothing);
        assert_eq!(a.look("Port", &list("At sea"), s, true), Told::FirstSeen, "told once the words are there");
        assert_eq!(a.look("Port", &list("At sea"), s, true), Told::Nothing);
        let mut a = Awaited::default();
        a.look("Port", &list("At sea"), s, false);
        assert_eq!(a.look("Port", &list("Docked"), s, true), Told::Changed(vec!["Bird | Docked (first seen as: Bird | At sea)".into()]), "what came while the user spoke is a change");
    }

    #[test]
    fn only_a_request_that_waits_for_something() {
        for r in ["Once each lane shows Open, set its board", "If Ann declines, ask Bo", "Khi bạn ấy trả lời thì báo tôi", "Đợi tải xong rồi bấm Công bố", "Nếu quán từ chối thì đặt quán khác"] {
            assert!(waits(r), "{r}");
        }
        for r in ["Turn on Quiet mode.", "Gửi báo cáo tháng 5 cho Hà.", "Book a table for 4 guests", "Open the Afterglow album", "Đặt lịch hẹn lúc 7 giờ"] {
            assert!(!waits(r), "{r}");
        }
    }
}
