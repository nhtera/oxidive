//! Pressing a button that orders, pays, sends or deletes. The planner's word
//! that it is done is not enough: a click can miss, and a page can do
//! nothing. "Done" stands only when the window shows an answer; if it shows
//! none, the user is told so and the button is not pressed a second time,
//! since that could order twice.
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::protocol::Event;
use super::another::{self, Goods};
use super::{Next, Run, ms};
use crate::again::{self, Said};
use crate::protocol::Outcome;
use crate::safety;
use crate::target::{Element, Resolved};
use crate::vision;

/// A window being read beside a press: what was pressed, what lies over the
/// window, and every control that had the same words.
pub(super) struct Beside {
    read: std::sync::mpsc::Receiver<Vec<([f64; 4], String)>>,
    pressed: Element,
    over: Vec<[f64; 4]>,
    named: Vec<Element>,
}

/// Where a control's own words are drawn once more with no control there that
/// has them, in points. `named`: every control with the same words.
fn twins(e: &Element, lines: &[([f64; 4], String)], over: &[[f64; 4]], named: &[Element]) -> Vec<(f64, f64)> {
    // Without marks: the reading takes one for another ("Tăt").
    let name = crate::nav::fold(&e.name);
    lines
        .iter()
        .filter(|(_, t)| t.chars().filter(|c| c.is_alphanumeric()).count() > 1 && crate::target::match_score(&name, &crate::nav::fold(t)) == 2)
        .map(|(r, _)| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0))
        .filter(|c| crate::target::gap(e, *c) > 8.0 && !safety::inside(over, c.0, c.1) && !named.iter().any(|o| crate::target::gap(o, *c) <= 8.0))
        .take(3)
        .collect()
}

/// What in the planner's list already names a place with these words: another
/// control (a field that shows them as its value) or a text that has them. A
/// row, a group or a window around it names nothing.
fn known_there(rows: &[Element], words: &str, (x, y): (f64, f64)) -> Option<String> {
    rows.iter().filter(|r| x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h).find(|r| match r.role.as_str() {
        "AXTextField" | "AXTextArea" | "AXSearchField" | "AXComboBox" | "AXPopUpButton" | "AXMenuButton" | "AXButton" | "AXCheckBox" | "AXSwitch" | "AXRadioButton" | "AXLink" | "AXTab" | "AXMenuItem" | "AXSlider" | "AXIncrementor" => true,
        "AXStaticText" | "AXHeading" => crate::target::match_score(words, &crate::nav::fold(&r.name)) > 0,
        _ => false,
    }).map(|r| r.role.clone())
}

/// Its words, its place and the other places, as the planner is told them: on
/// the grid of the picture it sees (`look_points`).
pub(super) fn places(e: &Element, others: &[(f64, f64)], (sw, sh): (f64, f64)) -> (String, String, String) {
    let grid = |(x, y): (f64, f64)| format!("x {:.0}, y {:.0}", x / sw * 1000.0, y / sh * 1000.0);
    (safety::short(&e.name), grid(e.center()), others.iter().map(|c| grid(*c)).collect::<Vec<_>>().join(" and at "))
}

impl Beside {
    fn elsewhere(&self, lines: &[([f64; 4], String)], points: (f64, f64)) -> Option<String> {
        let others = twins(&self.pressed, lines, &self.over, &self.named);
        if others.is_empty() {
            return None;
        }
        let (name, here, others) = places(&self.pressed, &others, points);
        Some(format!(
            "this pressed the “{name}” at {here}. The picture shows “{name}” also at {others}, which is not in visible_controls. Check in the picture which of them the request means. If it is the one pressed, go on. If not, the wrong one was pressed, and it did act, even if the screen shows no change: undo that where one press undoes it (press a switch back), then click the right one by label, x and y, and say in the summary of done that the wrong one was pressed first."
        ))
    }
}

/// The words of the picture the planner was sent, read while it thinks.
pub(super) struct Ahead {
    read: std::sync::mpsc::Receiver<Vec<([f64; 4], String)>>,
    lines: Option<Vec<([f64; 4], String)>>,
    picture: std::sync::Arc<vision::Frame>,
    part: [f64; 4],
    over: Vec<[f64; 4]>,
}

/// A click never waits for that reading: without it, it goes on.
const AHEAD: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 0 });

/// How long a finished press waits at most for the reading beside it.
const READING: Duration = Duration::from_millis(if cfg!(test) { 2000 } else { 80 });

/// How long a page may take to answer before "nothing changed" is said.
const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 900 } else { 6000 });
/// Points around the pressed spot that do not count: the button's own
/// highlight and the pointer over it.
const AROUND: f64 = 40.0;
/// Where a wider button's colour is read, and the tallest shape taken for a
/// button: anything taller is a panel of the page.
const BESIDE: f64 = 54.0;
const TALL: f64 = 130.0;

/// What a window showed at one moment.
pub(super) struct Shown {
    app: String,
    title: String,
    windows: Vec<[f64; 4]>,
    /// Names and values without their digits, sorted: a clock or a countdown
    /// is no answer. Each as often as it shows, so that one file fewer among
    /// "Scan 1", "Scan 2" is seen.
    texts: Vec<String>,
    /// The same with their digits, for a button nothing told the use of: a
    /// quantity that goes up answers its "+".
    exact: Vec<String>,
    /// The texts of a web page and where they are.
    lines: Vec<again::Line>,
    all: Vec<Element>,
    frame: vision::Frame,
}

pub(super) struct Commit {
    what: String,
    at: Option<(f64, f64)>,
    /// The button was found by its name, not only by its place.
    sure: bool,
    /// Only the task says that it may commit something: nothing could read
    /// the button. It counts when it is the last thing done.
    weak: bool,
    acted_since: bool,
    /// How many tools that change something came after it.
    tools: usize,
    before: Shown,
    /// What the window showed when the first of those began.
    rest: Option<Shown>,
    /// One of those steps may have done something the window does not show.
    did: bool,
    /// Where the page was, with no private window over it. None: its picture
    /// is not read.
    page: Option<[f64; 4]>,
    /// Parts of the screen that moved by themselves before the press.
    moving: Vec<bool>,
    when: Instant,
    answered: Option<bool>,
    /// Its time to answer is over and it was judged.
    closed: bool,
    by: Option<String>,
}

impl Commit {
    /// The last thing done, and sure to order, pay, send or delete.
    pub(super) fn last_and_strict(&self) -> bool {
        !self.acted_since && !self.weak
    }
}

/// A press that may not be repeated yet: nothing answered it, or it pays and
/// the page has not said how that ended.
pub(super) struct Open {
    what: String,
    deed: &'static str,
    at: Option<(f64, f64)>,
    app: String,
    /// The titles of its page, and of the pages the press itself led to.
    pages: Vec<String>,
    /// What the page showed before the press.
    texts: Vec<String>,
    /// What it orders, and the words of the page then.
    goods: Goods,
    exact: Vec<String>,
    /// Only the task spoke of ordering: the picture before the press, to see
    /// whether anything has happened since.
    weak: Option<(vision::Frame, Vec<String>)>,
    /// Something else was done since: a new page is no longer its answer.
    acted: bool,
    /// The page changed after it, without saying that it went through.
    answered: bool,
    /// The page said that it went through; `says` while it still does.
    went: bool,
    says: bool,
    /// The page says that it is still at it.
    busy: bool,
    /// A second press was refused, so the user hears of the doubt.
    refused: bool,
    /// The user, told of the doubt, wants one more press.
    allowed: bool,
    /// What the page showed against the planner's "done".
    against: Option<String>,
    /// A "done" after it was sent back, so the planner may try it again.
    /// True once something else was done since: then it is another press.
    held: Option<bool>,
    /// What came into view after it that may be its answer.
    shows: Option<String>,
}

/// Between the role, the name and the value of a text; no page writes it.
const SPLIT: &str = "\u{1f}";

impl Open {
    /// Nobody can tell the user how it ended.
    fn doubtful(&self) -> bool {
        self.against.is_some() || !self.went && (!self.answered || self.refused || self.busy)
    }

    /// For a planner that takes over: what shows by now is not its answer.
    pub(super) fn carried(open: Vec<Open>) -> Vec<Open> {
        open.into_iter().map(|o| Open { acted: true, ..o }).collect()
    }
}

/// A press that orders, sends, books or deletes, and that did not happen.
pub(super) struct Missed {
    what: String,
    /// What the window showed then.
    texts: Vec<String>,
}

/// A text of the page as it is compared: a clock ticking changes nothing.
fn plain(e: &Element) -> String {
    let still = |t: &str| t.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    [&e.role, &still(&e.name), &still(&e.value)].map(|t| t.as_str()).join(SPLIT)
}

/// A button pressed before, and what the fields held then.
pub(super) struct Tried {
    name: String,
    title: String,
    fields: Vec<String>,
    /// How often it was pressed with something else entered.
    times: u32,
    /// How many spots had been pressed before it.
    spots: usize,
    /// What the page says ever since: no answer to a code entered here.
    stood: Vec<String>,
}

fn exact(e: &Element) -> String {
    [&e.role, &e.name, &e.value].map(|t| t.as_str()).join(SPLIT)
}

fn name_in(text: &str) -> &str {
    text.split(SPLIT).nth(1).unwrap_or("")
}

/// The texts on a web page, for `again::against`. Empty where there is none.
fn page_lines(els: &[Element]) -> Vec<again::Line> {
    let Some(page) = crate::target::web_page(els).map(|p| [p.x, p.y, p.w, p.h]) else { return Vec::new() };
    let inside = |e: &Element| e.x >= page[0] && e.y >= page[1] && e.x + e.w <= page[0] + page[2] && e.y + e.h <= page[1] + page[3];
    let mut out: Vec<again::Line> = Vec::new();
    for e in els.iter().filter(|e| matches!(e.role.as_str(), "AXStaticText" | "AXHeading" | "AXCell") && e.h <= 80.0 && inside(e)) {
        let text = if e.name.trim().is_empty() { &e.value } else { &e.name };
        // A cell or a heading and the text in it are one line.
        let twice = out.iter().any(|(r, t)| t == text && (r[0] - e.x).abs() < 40.0 && (r[1] - e.y).abs() < 20.0);
        if !text.trim().is_empty() && !twice {
            out.push(([e.x, e.y, e.w, e.h], text.clone()));
        }
    }
    out
}

/// Whether all that is new since `before` is a menu near `at`: two or more
/// buttons in a column, and no word around them that the page did not show
/// already (the number of a new order, "Working"). `exact`: `before` with its
/// digits.
fn menu_only(before: &[String], exact_before: &[String], now: &[Element], at: (f64, f64)) -> bool {
    let shown: Vec<String> = now.iter().map(plain).collect();
    if before.iter().any(|t| !shown.contains(t)) {
        return false;
    }
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let fresh: Vec<&Element> = now.iter().filter(|e| !exact_before.contains(&exact(e))).filter(|e| !words(&e.name).is_empty() || !words(&e.value).is_empty()).collect();
    let (mut items, rest): (Vec<&Element>, Vec<&Element>) = fresh.into_iter().partition(|e| matches!(e.role.as_str(), "AXButton" | "AXMenuItem" | "AXLink"));
    items.sort_by(|a, b| a.y.total_cmp(&b.y));
    let column = items.len() > 1 && items.windows(2).all(|p| (p[0].x - p[1].x).abs() <= 12.0 && p[1].y >= p[0].y + p[0].h - 4.0 && p[1].y - (p[0].y + p[0].h) <= 40.0);
    if !column {
        return false;
    }
    let edge = |f: fn(&Element) -> f64, max: bool| items.iter().map(|e| f(e)).reduce(if max { f64::max } else { f64::min }).unwrap_or(0.0);
    let (left, top, right, bottom) = (edge(|e| e.x, false), edge(|e| e.y, false), edge(|e| e.x + e.w, true), edge(|e| e.y + e.h, true));
    let off = |v: f64, a: f64, b: f64| (a - v).max(v - b).max(0.0);
    if off(at.0, left, right) > 80.0 || off(at.1, top, bottom) > 80.0 {
        return false;
    }
    let known: std::collections::HashSet<String> = exact_before.iter().flat_map(|t| words(t)).collect();
    rest.iter().all(|e| {
        let (x, y) = e.center();
        // A button's own words, or a line of the menu that names what it is for.
        items.iter().any(|i| x >= i.x && x <= i.x + i.w && y >= i.y && y <= i.y + i.h)
            || x >= left - 12.0 && x <= right + 12.0 && y >= top - 60.0 && y <= bottom + 12.0 && [&e.name, &e.value].iter().all(|t| words(t).iter().all(|w| known.contains(w)))
    })
}

/// Whether what is new since `before` is an empty order form: a field to fill
/// in, on a page that had none, a button left to order with, and no word or
/// number that an order was made.
fn form_only(exact_before: &[String], now: &[Element]) -> bool {
    let field = |t: &str| ["AXTextField", "AXTextArea", "AXComboBox"].iter().any(|r| t.starts_with(r));
    let looks_up = |t: &str| ["search", "find", "address", "filter"].iter().any(|w| t.to_lowercase().contains(w));
    if exact_before.iter().any(|t| field(t) && !looks_up(t)) {
        return false;
    }
    let orders = |n: &str| (again::commits(n) || safety::plain_commit(n) || ["transmit", "submit", "place"].iter().any(|w| n.trim().to_lowercase().starts_with(w))) && !again::opens_a_menu(n) && !again::opens_a_form(n);
    let fresh: Vec<&Element> = now.iter().filter(|e| !exact_before.contains(&exact(e))).collect();
    if !fresh.iter().any(|e| field(&e.role) && !looks_up(&e.name)) || !now.iter().any(|e| e.role == "AXButton" && orders(&e.name)) {
        return false;
    }
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '-').filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let known: std::collections::HashSet<String> = exact_before.iter().flat_map(|t| words(t)).collect();
    const MADE: [&str; 24] = ["placed", "confirmed", "confirmation", "thank", "thanks", "received", "accepted", "submitted", "working", "filled", "executed", "sent", "successful", "successfully", "success", "completed", "ordered", "purchased", "paid", "processing", "transmitted", "queued", "pending", "live"];
    fresh.iter().filter(|e| e.role != "AXButton").flat_map(|e| [&e.name, &e.value]).flat_map(|t| words(t)).filter(|w| !known.contains(w)).all(|w| {
        // "A-13": letters and digits in one are the number of something new.
        let number = w.chars().any(char::is_alphabetic) && w.chars().filter(char::is_ascii_digit).count() >= 2;
        !MADE.contains(&w.as_str()) && !number
    })
}

/// Tools that change nothing on the screen: what shows after them is still
/// the answer to the press before.
pub(super) fn only_looks(tool: &str) -> bool {
    matches!(tool, "wait" | "watch_lights" | "read_text" | "zoom" | "done" | "ask_user")
}

impl Run<'_> {
    /// Whether pressing this commits something: by its names, or a plain
    /// "Confirm" in a task that orders, pays, sends or deletes.
    pub(super) fn commits(&self, names: &[&str]) -> bool {
        names.iter().any(|n| again::commits(n)) || self.task_commits() && names.iter().any(|n| safety::plain_commit(n) && !again::puts_away(n))
    }

    /// A button that books, pressed again in one reply, before anybody saw what
    /// the first press did, and with nothing else picked or typed in between.
    /// The planner need not have marked either of them.
    pub(super) fn books_again(&self, call: &crate::live::FnCall, ran: &[(crate::live::FnCall, Value)]) -> bool {
        let label = call.args["label"].as_str().unwrap_or("");
        if call.name != "click" || !self.task_commits() || !crate::pay::books(again::shown_name(label)) {
            return false;
        }
        let same = |a: &Value, b: &Value| ["label", "row", "x", "y"].iter().all(|k| a[k] == b[k]);
        let clicked = |c: &crate::live::FnCall, r: &Value| c.name == "click" && r["ok"] == true;
        let Some(i) = ran.iter().rposition(|(c, r)| clicked(c, r) && same(&c.args, &call.args)) else { return false };
        ran[i + 1..].iter().all(|(c, r)| r["ok"] != true || only_looks(&c.name) || clicked(c, r) && ran[..i].iter().any(|(b, q)| clicked(b, q) && same(&b.args, &c.args)))
    }

    /// Whether the task itself orders, pays, sends or deletes.
    pub(super) fn task_commits(&self) -> bool {
        safety::commits(&self.cfg.task) || crate::pay::orders(&self.cfg.task)
    }

    fn shown_now(&mut self, app: &str) -> Option<Shown> {
        let front = self.d.front_app().unwrap_or_default();
        let els = if front == app { self.d.window_texts() } else { Vec::new() };
        let (mut texts, exact) = (els.iter().map(plain).collect::<Vec<_>>(), els.iter().map(exact).collect());
        let lines = page_lines(&els);
        texts.sort();
        Some(Shown { title: self.d.window_title().unwrap_or_default(), windows: self.d.app_windows(app), texts, exact, lines, all: els, frame: self.d.grab().ok()?, app: front })
    }

    /// Right before the press, once every card is gone.
    pub(super) fn before_commit(&mut self, what: &str, at: Option<(f64, f64)>, sure: bool, weak: bool) -> Option<Commit> {
        let app = self.d.front_app().unwrap_or_default();
        self.hand_in(what);
        let first = self.d.grab().ok()?;
        let before = self.shown_now(&app)?;
        let moving = vision::changed_tiles(&first, &before.frame);
        // A page that is about paying needs no words of its button.
        let weak = weak && !again::pay_page(&before.title);
        // Only what lies over the page counts: a password app's icon in the
        // menu bar is there all day.
        let page = self.page_area().filter(|p| self.d.lying_over(*p, &self.cfg.excluded_apps).is_some());
        Some(Commit { what: what.into(), at, sure, weak, acted_since: false, tools: 0, before, rest: None, did: false, page, moving, when: Instant::now(), answered: None, closed: false, by: None })
    }

    /// Right after the press. The planner reads what is known so far.
    pub(super) fn after_commit(&mut self, c: Option<Commit>, result: &mut Value) {
        let Some(mut c) = c else { return };
        // The one that was refused before is made up for, unless this button
        // does something else.
        let deed = |n: &str| safety::deed(again::shown_name(n));
        if !c.weak && self.missed.as_ref().is_some_and(|m| deed(&m.what) == deed(&c.what) || deed(&m.what).is_empty() || deed(&c.what).is_empty()) {
            self.missed = None;
        }
        c.when = Instant::now();
        self.commit = Some(c);
        let seen = self.commit_shows();
        result["answer_on_screen"] = json!(seen);
        if let Some(by) = self.commit.as_ref().and_then(|c| c.by.clone()) {
            result["answered_by"] = json!(by);
        }
        if !seen && !self.commit.as_ref().is_some_and(|c| c.weak) {
            result["note"] = json!("nothing in the window shows yet that this worked. Never press it again: it could order, pay or send twice. Wait, look at the screen, then call done and say only what the screen shows");
        }
    }

    /// Whether the window has answered the last press by now.
    fn commit_shows(&mut self) -> bool {
        let Some(c) = self.commit.take() else { return true };
        let by = if c.answered.is_some() { c.by.clone() } else { self.shown_now(&c.before.app).and_then(|now| self.answers(&c, &now)) };
        // A longer text than those that are listed answers it, too.
        let by = by.or_else(|| (c.answered.is_none() && c.sure && self.page_answered()).then(|| "the page's words".into()));
        let yes = c.answered.unwrap_or(by.is_some());
        self.commit = Some(Commit { answered: c.answered.or(yes.then_some(true)), by, ..c });
        yes
    }

    /// What in the window answered the press, for the log. `None`: nothing.
    fn answers(&self, c: &Commit, now: &Shown) -> Option<String> {
        let was = &c.before;
        if was.windows.len() != now.windows.len() {
            return Some(format!("{} windows, {} before", now.windows.len(), was.windows.len()));
        }
        // Another app came to the front: that says nothing about this window.
        if now.app != was.app {
            return None;
        }
        if was.title != now.title {
            return Some("the title".into());
        }
        if c.sure && was.texts != now.texts {
            return Some("the texts".into());
        }
        // Only a number went up: that answers a button that adds, no other.
        if c.sure && again::adds(&c.what) && !again::pay_page(&was.title) {
            let only = |a: &[String], b: &[String]| a.iter().filter(|t| !b.contains(t)).map(|t| name_in(t).to_string()).collect::<Vec<_>>();
            let (gone, came) = (only(&was.exact, &now.exact), only(&now.exact, &was.exact));
            if again::counted_up(&gone.iter().map(String::as_str).collect::<Vec<_>>(), &came.iter().map(String::as_str).collect::<Vec<_>>()) {
                return Some("a count".into());
            }
        }
        if c.weak && was.exact != now.exact {
            return Some("the texts".into());
        }
        let holds = |r: &&[f64; 4]| c.at.is_none_or(|(x, y)| x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3]);
        let w = was.windows.iter().find(holds).or(was.windows.first())?;
        let px = |r: [f64; 4]| {
            let at = |v: f64| (v.max(0.0) * self.scale) as usize;
            (at(r[0]), at(r[1]), at(r[2]), at(r[3]))
        };
        let mut skip: Vec<_> = self.ctl.own_rects().into_iter().map(px).collect();
        skip.extend(c.at.map(|(x, y)| px([x - AROUND, y - AROUND, 2.0 * AROUND, 2.0 * AROUND])));
        // The whole button lights up under the pointer and when pressed: that
        // says the press landed, not that the page answered.
        if let Some((x, y)) = c.at {
            // Oxidive's own aim mark is on the spot itself, so the button's
            // colour is read beside it.
            let p = |v: f64| (v.max(0.0) * self.scale) as usize;
            let edge = p(8.0);
            for side in [-BESIDE, BESIDE] {
                let shape = vision::shape_at(&was.frame, (p(x + side), p(y)), px(*w));
                skip.extend(shape.filter(|s| s.3 <= p(TALL) && s.0 <= p(x) && p(x) <= s.0 + s.2 && s.1 <= p(y) && p(y) <= s.1 + s.3).map(|s| (s.0.saturating_sub(edge), s.1.saturating_sub(edge), s.2 + 2 * edge, s.3 + 2 * edge)));
            }
        }
        // A button found by name is on a page that can be read, so its texts
        // are the better witness; the picture then has to change clearly.
        let part = vision::changed_outside(&was.frame, &now.frame, px(*w), &skip, &c.moving);
        (part >= if c.sure { 0.03 } else { 0.004 }).then(|| format!("{:.1}% of the window outside {:?}", part * 100.0, &skip[skip.len().saturating_sub(2)..]))
    }

    /// Whether the last press, on a button named after a thing ("Order actions
    /// for ...") or one that the page itself marks as opening a menu, opened a
    /// menu beside it and changed nothing else, or the empty form of an order
    /// ("Order ticket"). The name alone proves nothing:
    /// anything more on the page, or gone from it, and the press counts.
    fn only_opened_a_menu(&mut self) -> bool {
        let Some(c) = self.commit.as_ref().filter(|c| c.sure && !c.weak) else { return false };
        let Some(at) = c.at else { return false };
        let popup = |t: &String| again::same_name(name_in(t), &c.what).then(|| t.starts_with("AXPopUpButton") || t.starts_with("AXMenuButton"));
        let marked: Vec<bool> = c.before.texts.iter().filter_map(popup).collect();
        let form = again::opens_a_form(&c.what);
        if !form && !again::opens_a_menu(&c.what) && (marked.is_empty() || marked.contains(&false)) {
            return false;
        }
        let (app, title, windows) = (c.before.app.clone(), c.before.title.clone(), c.before.windows.len());
        if self.d.front_app().unwrap_or_default() != app || self.d.window_title().unwrap_or_default() != title || self.d.app_windows(&app).len() != windows {
            return false;
        }
        let els = self.d.window_texts();
        let Some(c) = &self.commit else { return false };
        menu_only(&c.before.texts, &c.before.exact, &els, at) || form && form_only(&c.before.exact, &els)
    }

    /// Give the window its time to answer, then keep the verdict: what
    /// changes after the next action is that action's doing.
    fn close_commit(&mut self) {
        let Some(c) = self.commit.as_ref().filter(|c| !c.closed) else { return };
        let until = c.when + PATIENCE;
        let t = Instant::now();
        let mut seen = self.commit_shows();
        while !seen && Instant::now() < until && !self.ctl.stopped() {
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 30 } else { 200 }));
            seen = self.commit_shows();
        }
        self.t.settle += ms(t.elapsed());
        // It opened a menu and did nothing else: no order, and what was
        // pressed before it stays as it was.
        if seen && self.only_opened_a_menu() {
            self.commit = None;
            return;
        }
        let mut opened = false;
        if let Some(c) = &mut self.commit {
            (c.answered, c.closed) = (Some(seen), true);
            self.t.unread |= seen && !c.sure;
            let deed = if again::pay_page(&c.before.title) && !c.sure { "pay" } else { safety::deed(again::shown_name(&c.what)) };
            if !seen || deed == "pay" {
                let b = &c.before;
                let weak = c.weak.then(|| vision::Frame { w: b.frame.w, h: b.frame.h, data: b.frame.data.clone(), bgra: b.frame.bgra }).map(|f| (f, b.exact.clone()));
                if deed == "pay" {
                    // "Buy now", then "Place order": the last step guards.
                    self.t.open.retain(|o| o.deed != "pay" || !o.answered || o.went || o.app != b.app || again::same_name(&o.what, &c.what));
                }
                self.t.open.push(Open {
                    what: c.what.clone(),
                    deed,
                    at: c.at,
                    app: b.app.clone(),
                    pages: vec![b.title.clone()],
                    texts: b.texts.clone(),
                    goods: Goods::of(if self.cfg.spoken { &self.heard } else { &self.cfg.task }, &b.all, c.at),
                    exact: b.exact.clone(),
                    weak,
                    acted: false,
                    answered: seen,
                    went: false,
                    says: false,
                    busy: false,
                    refused: false,
                    allowed: false,
                    against: None,
                    held: None,
                    shows: None,
                });
                opened = true;
            }
        }
        if opened {
            self.read_open();
        }
    }

    /// The answer of a page's own tool to the call that ordered or sent.
    pub(super) fn tool_answered(&mut self, ok: bool, text: &str) {
        let Some(c) = &mut self.commit else { return };
        if ok {
            c.answered = Some(true);
            c.by = Some("the tool's own answer".into());
        }
        let what = c.what.clone();
        self.close_commit();
        if self.t.open.last().is_some_and(|o| o.what == what) {
            match again::said(text) {
                Some(Said::Failed) => drop(self.t.open.pop()),
                Some(Said::Went) => {
                    if let Some(o) = self.t.open.last_mut() {
                        (o.answered, o.went, o.says) = (true, true, true);
                    }
                }
                _ => {}
            }
        }
        self.name_unsure();
    }

    /// "Done" while an order, a payment, a send or a delete had no answer when
    /// the planner last looked: wait for it, and if it came, look again, or
    /// the summary would tell of the screen before it.
    pub(super) fn answered_late(&mut self) -> bool {
        let waiting = self.commit.as_ref().is_some_and(|c| c.answered.is_none() && !c.acted_since);
        if waiting {
            self.close_commit();
        }
        waiting && self.commit.as_ref().is_some_and(|c| c.answered == Some(true))
    }

    /// Before a tool acts.
    pub(super) fn before_tool(&mut self, tool: &str) {
        if only_looks(tool) {
            return;
        }
        if tool != "scroll" {
            if let Some(c) = &mut self.commit {
                c.tools += 1;
            }
            // A press refused already stays refused until the user is told.
            self.t.open.retain(|o| o.held != Some(true) || o.refused);
            self.t.open.iter_mut().filter(|o| o.held.is_some()).for_each(|o| o.held = Some(true));
        }
        match &mut self.commit {
            Some(c) if c.weak => c.acted_since = true,
            _ => {
                self.close_commit();
                if let Some(c) = &mut self.commit {
                    c.acted_since = true;
                }
            }
        }
        // What the planner does from here on may be for the next item, or
        // change nothing at all: `at_once` compares.
        if tool != "scroll"
            && let Some(app) = self.commit.as_ref().filter(|c| c.tools == 1 && !c.weak && c.answered == Some(true)).map(|c| c.before.app.clone())
        {
            let rest = self.shown_now(&app);
            if let Some(c) = &mut self.commit {
                c.rest = rest;
            }
        }
        if self.t.open.iter().any(|o| !o.acted) {
            self.read_open();
            self.t.open.iter_mut().for_each(|o| o.acted = true);
        }
    }

    /// The page's answer to a press came into view only later. `sure`: it
    /// speaks of what was sent; else it may have stood there before.
    pub(super) fn answer_came(&mut self, what: &str, words: &str, sure: bool) {
        for o in self.t.open.iter_mut().filter(|o| o.against.is_none() && !o.went && again::same_name(&o.what, what)) {
            o.answered |= sure && o.deed != "pay";
            o.shows = Some(words.to_string());
        }
        self.name_unsure();
    }

    /// What the user is told of at the end: a press without an answer, or one
    /// whose end the page left open and that was asked for again.
    fn name_unsure(&mut self) {
        self.t.unsure = self.t.open.iter().find(|o| o.doubtful()).map(|o| o.what.clone());
    }

    /// Read the page once more for the presses still open. Only the page they
    /// were made on, or one the press itself led to, can say how they ended:
    /// an order list or another tab also tells of other payments.
    fn read_open(&mut self) -> Option<(String, String, Vec<Element>)> {
        if self.t.open.is_empty() {
            return None;
        }
        let app = self.d.front_app().unwrap_or_default();
        let title = self.d.window_title().unwrap_or_default();
        let now = self.d.window_texts();
        let shown: Vec<String> = now.iter().map(plain).collect();
        let picture = if self.t.open.iter().any(|o| o.weak.is_some()) { self.d.grab().ok() } else { None };
        self.t.open.retain_mut(|o| {
            // Only another look at the user's own row ends this one.
            if o.app != app || o.against.is_some() {
                return true;
            }
            if let (Some((before, texts)), Some(p)) = (&o.weak, &picture) {
                // Nothing told what that button does; the screen moved on.
                return o.pages.contains(&title) && now.iter().map(exact).eq(texts.iter().cloned()) && vision::changed_in(before, p, (0, 0, p.w, p.h)) < 0.03;
            }
            if !o.acted && !o.pages.contains(&title) {
                // It only went into the cart.
                if again::cart_page(&title) {
                    return false;
                }
                o.pages.push(title.clone());
            }
            if !o.pages.contains(&title) {
                o.says = false;
                return true;
            }
            // A text counts when it is new since the press, and not on a
            // link or a button (an advert, a help page, "Order again").
            let fresh = now.iter().zip(&shown).filter(|(e, t)| !o.texts.contains(t) && !matches!(e.role.as_str(), "AXLink" | "AXButton" | "AXMenuItem" | "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" | "AXTab"));
            if o.held.is_some() {
                // Good news may be of another row: the check did not match.
                let says: Vec<&str> = fresh.flat_map(|(e, _)| [e.name.as_str(), e.value.as_str()]).collect();
                return again::said_by(says.iter().copied()) != Some(Said::Failed) && !says.iter().any(|t| again::try_again(t));
            }
            o.busy = now.iter().zip(&shown).any(|(e, t)| !o.texts.contains(t) && again::busy(&e.name));
            match again::said_by(fresh.flat_map(|(e, _)| [e.name.as_str(), e.value.as_str()]).chain((o.pages[0] != title).then_some(title.as_str()))) {
                Some(Said::Failed) => return o.went,
                Some(Said::Went) => (o.answered, o.went, o.says) = (true, true, true),
                _ => o.says = false,
            }
            // What is gone from the page was deleted.
            let gone = o.deed == "delete" && !o.acted && !now.is_empty() && o.texts.iter().any(|t| !again::same_name(name_in(t), &o.what) && !shown.contains(t));
            // A payment stays known; the rest is over once it went through.
            !gone && (!o.went || o.deed == "pay")
        });
        self.name_unsure();
        Some((app, title, now))
    }

    /// The one check for every way to press a button: `Some` is the answer to
    /// the planner when this press could do again what an open one did.
    /// `real`: the control's own name (empty: nothing could read it), `said`:
    /// the planner's words for it. `commits`: it orders, pays, sends or
    /// deletes, or may.
    pub(super) fn again(&mut self, real: &str, said: &[&str], at: Option<(f64, f64)>, commits: bool) -> Option<Value> {
        let code = self.wrong_code(real, said, at);
        code.or_else(|| self.twice(real, said, at, commits))
    }

    /// A page that said that a code was wrong gets another one only if it is
    /// another one, and a few times at most; never where a wrong one too many
    /// can lock something. However many keys were pressed in between.
    fn wrong_code(&mut self, real: &str, said: &[&str], at: Option<(f64, f64)>) -> Option<Value> {
        const MOST: u32 = 3;
        let name = if real.is_empty() { said.iter().copied().find(|n| !n.trim().is_empty())? } else { real };
        if again::puts_away(name) {
            return None;
        }
        // The keys of a pad count as one: some hand a code in by themselves.
        let pad = name.trim().chars().count() < 2;
        let name = if pad { String::new() } else { crate::nav::fold(again::shown_name(name)) };
        let title = self.d.window_title().unwrap_or_default();
        let els = self.d.window_texts();
        let fields: Vec<String> = els.iter().filter(|e| matches!(e.role.as_str(), "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField")).map(exact).collect();
        let is_text = |e: &&Element| !matches!(e.role.as_str(), "AXLink" | "AXButton" | "AXMenuItem" | "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" | "AXTab");
        let no: Vec<String> = els.iter().filter(is_text).flat_map(|e| [&e.name, &e.value]).filter(|t| again::wrong_code(t)).cloned().collect();
        let i = self.tried.iter().position(|t| t.name == name && t.title == title);
        let Some(i) = i else {
            self.tried.push(Tried { name, title, fields, times: 0, spots: self.spots.len(), stood: no });
            return None;
        };
        // A notice ("three wrong tries lock it", "3 tries left") that stood
        // there before the first press says nothing about what was entered.
        let t = &mut self.tried[i];
        t.stood.retain(|s| no.contains(s));
        let no = no.into_iter().find(|n| !t.stood.contains(n) || !pad && again::turned_down(n));
        let locks = no.as_ref().is_some_and(|no| again::locks(no) || again::locks(&title) || els.iter().any(|e| safety::is_secure(&e.role) || again::locks(&e.name)));
        let t = &self.tried[i];
        let other = t.fields != fields || self.playing() && at.or(self.spots.get(t.spots).copied()).is_some_and(|b| again::entered_anew(&self.spots, b));
        if let Some(no) = no.filter(|_| locks || !pad && (!other || t.times >= MOST)) {
            let why = if locks { "a wrong one too many can lock it" } else if other { "that was tried several times" } else { "the same one would be wrong again" };
            return Some(json!({"ok": false, "error": format!("not pressed: the page says “{}” to what was entered, and {why}. Don't try to get it accepted in another way: call done, say that it was not accepted and what the page says, and leave it to the user", safety::short(&no))}));
        }
        let (times, spots) = (t.times + u32::from(other), self.spots.len());
        let stood = std::mem::take(&mut self.tried[i].stood);
        self.tried[i] = Tried { name, title, fields, times, spots, stood };
        None
    }

    /// The button of the last order, pressed for another one that the user
    /// asked for as well. The first is over then, by the page's own words.
    fn is_for_another(&mut self, real: &str, said: &[&str], at: Option<(f64, f64)>) -> bool {
        let app = self.d.front_app().unwrap_or_default();
        let title = self.d.window_title().unwrap_or_default();
        let same = |o: &Open| o.app == app && again::same_name(&o.what, if real.is_empty() { said.first().copied().unwrap_or("") } else { real });
        let mine: Vec<usize> = (0..self.t.open.len()).filter(|i| same(&self.t.open[*i])).collect();
        // One open order, on this very page, and no other in doubt.
        let [i] = mine[..] else { return false };
        let o = &self.t.open[i];
        if self.t.open.len() > 1 || o.deed != "pay" || o.weak.is_some() || o.against.is_some() || o.held.is_some() || !o.pages.contains(&title) {
            return false;
        }
        let els = self.d.window_texts();
        if els.iter().any(|e| again::resubmits(&e.name) || !o.texts.contains(&plain(e)) && again::busy(&e.name)) {
            return false;
        }
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        let fresh: Vec<Element> = els.iter().filter(|e| !o.exact.contains(&exact(e))).cloned().collect();
        let next = Goods::of(task, &els, at);
        if !another::is_another(task, &o.goods, &next, &another::says(&fresh), &self.t.yes.iter().map(String::as_str).collect::<Vec<_>>(), &self.t.had) {
            return false;
        }
        let o = self.t.open.remove(i);
        self.t.had.extend(o.goods.names().iter().filter(|n| !next.names().contains(n)).cloned());
        self.commit = None;
        self.name_unsure();
        true
    }

    fn twice(&mut self, real: &str, said: &[&str], at: Option<(f64, f64)>, commits: bool) -> Option<Value> {
        self.second = false;
        let near = |a: Option<(f64, f64)>| matches!((a, at), (Some(a), Some(b)) if (a.0 - b.0).abs() < AROUND && (a.1 - b.1).abs() < AROUND);
        // Also the press before in a list of keys ("return, return").
        if self.commit.as_ref().is_some_and(|c| !c.weak || near(c.at)) {
            self.close_commit();
        }
        if commits && self.is_for_another(real, said, at) {
            return None;
        }
        if commits && let Some(no) = self.at_once(real, said, at) {
            return no;
        }
        let (app, title, now) = self.read_open()?;
        let names: Vec<&str> = [real].into_iter().chain(said.iter().copied()).filter(|n| !n.trim().is_empty()).collect();
        if !real.is_empty() && again::puts_away(real) {
            return None;
        }
        let deed = names.iter().map(|n| safety::deed(again::shown_name(n))).find(|d| !d.is_empty()).unwrap_or("");
        // "Send the form once more?" of a browser that loads a page again.
        let retry = names.iter().any(|n| again::retries(n)) || now.iter().any(|e| again::resubmits(&e.name));
        let asks = !self.bypass() && !self.hands_free() && names.iter().any(|n| safety::risky(n));
        let shown: Vec<String> = now.iter().map(plain).collect();
        let mut second = false;
        let i = self.t.open.iter().position(|o| {
            if o.app != app {
                // The same shop in another browser.
                return o.weak.is_none() && !o.answered && o.deed == "pay" && deed == "pay" && commits;
            }
            let (here, near) = (o.pages.contains(&title), near(o.at));
            let named = names.iter().any(|n| again::same_name(n, &o.what));
            if o.weak.is_some() {
                return here && near;
            }
            // A button that was not there before the press is the next step,
            // unless it does the same once more.
            let next = !real.is_empty() && !named && !retry && !again::busy(real) && !o.texts.iter().any(|t| again::same_name(name_in(t), real));
            let alike = deed == o.deed || deed.is_empty() || o.deed.is_empty();
            if !o.answered {
                return here && (named || near || retry || commits && alike && !next) || !here && commits && deed == "pay" && o.deed == "pay";
            }
            let hit = if o.held.is_some() {
                here && (named || near && !next || retry)
            } else if o.went {
                // The page from before the press again (Back): the same order.
                let same = title == o.pages[0] && o.texts.iter().filter(|t| shown.contains(t)).count() * 10 >= o.texts.len() * 9
                    // A browser's own rows make its pages alike.
                    && !again::other_thing(&self.cfg.task, &o.texts.iter().map(|t| name_in(t)).collect::<Vec<_>>(), &shown.iter().map(|t| name_in(t)).collect::<Vec<_>>());
                here && (o.says || same) && (named || near && !next || commits && alike && !next)
            } else {
                named || here && (retry || near && !next || commits && alike && !next)
            };
            // The page reacted, and the user is asked on a card that never
            // goes ahead by itself: their decision.
            second |= hit && asks;
            hit && !asks
        });
        self.second = second;
        let i = i?;
        if self.t.open[i].allowed {
            self.t.open.remove(i);
            self.name_unsure();
            return self.twice(real, said, at, commits);
        }
        self.t.open[i].refused = true;
        self.name_unsure();
        let o = &self.t.open[i];
        let what = &o.what;
        Some(json!({"ok": false, "error": if o.went {
            format!("not pressed: “{what}” went through already, the page said so. Pressing now would do it twice. Call done and say what the page shows")
        } else {
            format!("not pressed: “{what}” was pressed before and the page has not said whether it went through, so pressing now could order, pay, send or delete twice. No other way to press it either. Find out what happened: wait and read this page for a confirmation or an error, or look at the list of orders, payments or sent messages. If this page says that it failed, correct what it names and press again. If you cannot tell, ask the user with ask_user, or call done and say that you pressed it and do not know whether it went through")
        }}))
    }

    /// After a tool. A click on plain words and Escape do nothing by
    /// themselves; any other step may have, also where the page is silent.
    pub(super) fn after_tool(&mut self, call: &crate::live::FnCall, result: Option<&Value>) {
        // A click that was not made changed nothing since the press before it.
        if result.is_none() && self.press.is_none() && matches!(call.name.as_str(), "click" | "web_click" | "key" | "type_text") {
            self.press = self.saved.take();
        }
        if only_looks(&call.name) || call.name == "scroll" {
            return;
        }
        if call.name == "click" && result.is_some() && (self.playing() || self.sight.is_some()) {
            let said = self.hear_hand(call.args["moving"] == json!(true));
            if !self.shown_lit.is_empty() {
                self.order_over = said;
            }
        }
        if result.is_some() {
            self.unsaved = None;
        }
        let words = |w: &str| ["AXStaticText", "AXHeading", "AXCell", "AXRow", "AXImage"].iter().any(|r| w.starts_with(r));
        let idle = match call.name.as_str() {
            "click" => result.is_some_and(|r| r["clicked"].as_str().is_some_and(words) || r["role"].as_str().is_some_and(words)),
            "key" => call.args["combo"].as_str().is_some_and(|k| matches!(k.trim().to_lowercase().as_str(), "escape" | "esc")),
            _ => false,
        };
        // The press itself is no step after it.
        if let Some(c) = self.commit.as_mut().filter(|c| c.tools > 0) {
            c.did |= !idle;
        }
    }

    /// Whether the window still shows what it did when the first step after the
    /// press began: then no step since picked, typed or opened anything.
    fn unmoved(&mut self) -> bool {
        let Some(app) = self.commit.as_ref().filter(|c| c.rest.is_some()).map(|c| c.before.app.clone()) else { return false };
        let Some(now) = self.shown_now(&app) else { return false };
        let Some(c) = &self.commit else { return false };
        let Some(rest) = &c.rest else { return false };
        if (&rest.app, &rest.title, rest.windows.len(), &rest.exact) != (&now.app, &now.title, now.windows.len(), &now.exact) {
            return false;
        }
        // A picked row shows in its colour only. The light of the pointer on
        // a button is smaller.
        let holds = |r: &&[f64; 4]| c.at.is_none_or(|(x, y)| x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3]);
        let Some(w) = rest.windows.iter().find(holds).or(rest.windows.first()) else { return true };
        let px = |r: [f64; 4]| {
            let at = |v: f64| (v.max(0.0) * self.scale) as usize;
            (at(r[0]), at(r[1]), at(r[2]), at(r[3]))
        };
        let own: Vec<_> = self.ctl.own_rects().into_iter().map(px).collect();
        vision::changed_outside(&rest.frame, &now.frame, px(*w), &own, &c.moving) < 0.01
    }

    /// The very button of the last press, for the same item, with nothing done
    /// in between that changed the page, on a page that changed but told neither yes nor no: only
    /// the user can say whether to press once more. `None`: not such a press.
    fn at_once(&mut self, real: &str, said: &[&str], at: Option<(f64, f64)>) -> Option<Option<Value>> {
        let name = if real.is_empty() { said.iter().copied().find(|n| !n.trim().is_empty())? } else { real };
        let app = self.d.front_app().unwrap_or_default();
        let title = self.d.window_title().unwrap_or_default();
        // This very press is counted, too.
        let alone = match &self.commit {
            Some(c) if c.tools <= 1 => true,
            Some(c) => !c.did && again::same_name(name, &c.what) && self.unmoved(),
            None => false,
        };
        let c = self.commit.as_ref().filter(|c| alone && !c.weak && c.answered == Some(true) && c.by.as_deref() != Some("the tool's own answer") && again::same_name(name, &c.what))?;
        if c.before.app != app || c.before.title != title || again::puts_away(name) || self.t.open.iter().any(|o| again::same_name(&o.what, &c.what)) {
            return None;
        }
        let (what, was_at, old, texts) = (c.what.clone(), c.at, c.before.lines.clone(), c.before.texts.clone());
        let was = c.before.exact.clone();
        let els = self.d.window_texts();
        let now = page_lines(&els);
        let fresh: Vec<&str> = els
            .iter()
            .filter(|e| !texts.contains(&plain(e)) && !matches!(e.role.as_str(), "AXLink" | "AXButton" | "AXMenuItem" | "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" | "AXTab"))
            .flat_map(|e| [e.name.as_str(), e.value.as_str()])
            .filter(|t| !t.trim().is_empty())
            .collect();
        // It says that it failed, or asks something: then this is no repeat.
        if again::said_by(fresh.iter().copied()) == Some(Said::Failed) || fresh.iter().any(|t| again::try_again(t) || t.contains('?')) {
            return None;
        }
        // What was entered was not accepted: it is entered anew. Not where a
        // press may send, order or pay.
        if !safety::risky(name) && !super::may_harm(name) && !crate::pay::books(name) && !crate::pay::costs(name) && fresh.iter().any(|t| again::turned_down(t)) {
            return None;
        }
        let near = matches!((was_at, at), (Some(a), Some(b)) if (a.0 - b.0).abs() < AROUND && (a.1 - b.1).abs() < AROUND);
        let mut still_there = |p: (f64, f64)| self.d.window_elements().iter().any(|e| e.role == "AXButton" && again::same_name(&e.name, &what) && p.0 >= e.x && p.1 >= e.y && p.0 <= e.x + e.w && p.1 <= e.y + e.h);
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        // Row by row the job gets done: this press is for the next one.
        let word = |t: &&String| !t.starts_with("AXButton") && !t.starts_with("AXWebArea") && !name_in(t).trim().is_empty();
        let shown: Vec<String> = els.iter().map(exact).collect();
        let (had, has): (Vec<&String>, Vec<&String>) = (was.iter().filter(word).collect(), shown.iter().filter(word).collect());
        let gone: Vec<&str> = had.iter().filter(|t| !has.contains(t)).map(|t| name_in(t)).collect();
        let came: Vec<&str> = has.iter().filter(|t| !had.contains(t)).map(|t| name_in(t)).collect();
        let deleted = safety::deed(again::shown_name(&what)) == "delete" && !gone.is_empty() && came.is_empty() && !gone.iter().any(|t| again::of_task(t, task));
        if deleted || again::asks_many(task) && (had.len() != has.len() || again::counted_up(&gone, &came)) {
            return None;
        }
        let done = again::told_done(&what, task, fresh.iter().copied()) || fresh.iter().any(|t| again::speaks_of(&what, t));
        let same = match (was_at, at) {
            (Some(a), Some(b)) if !old.is_empty() && !(again::row_at(&old, a.1).is_empty() && again::row_at(&now, b.1).is_empty()) => again::same_row(&old, a.1, &now, b.1).unwrap_or(near) || near && done,
            // Another button of that name.
            (Some(a), Some(_)) if !near && still_there(a) => false,
            _ => {
                let stay = had.len() - gone.len();
                stay * 2 >= had.len() || done
            }
        };
        if !same {
            return None;
        }
        // The user is about to be asked on a card that waits for them.
        if !self.bypass() && !self.hands_free() && safety::risky(name) {
            self.second = true;
            return Some(None);
        }
        let ask = self.tell(&format!("Tôi đã bấm “{what}” một lần. Trang có thay đổi nhưng không nói rõ đã xong chưa. Bấm lại nhé?"), &format!("I pressed “{what}” once. The page changed but does not say clearly whether it worked. Press it again?"));
        let r = at.map_or([-1.0, -1.0, 0.0, 0.0], |(x, y)| [x - 12.0, y - 12.0, 24.0, 24.0]);
        if self.wait_card("confirm_unchecked", &ask, r) == Some(true) {
            return Some(None);
        }
        let deed = safety::deed(again::shown_name(&what));
        self.t.open.push(Open { what: what.clone(), deed, at: was_at, app, pages: vec![title], texts, goods: Goods::default(), exact: Vec::new(), weak: None, acted: true, answered: true, went: false, says: false, busy: false, refused: true, allowed: false, against: None, held: None, shows: None });
        self.name_unsure();
        Some(Some(json!({"ok": false, "error": format!("not pressed: “{what}” was pressed once already, and the user said no to pressing it again. Look at what the page shows, then call done and say that")})))
    }

    /// The words of a card for a press that may do again what an earlier one
    /// did: without them it would read just like the first card.
    pub(super) fn told_before(&self, text: &str) -> String {
        if self.second { format!("This could happen twice: a button like this was pressed already. {text}") } else { text.to_string() }
    }

    /// Whether a press is open whose end the page has not told.
    pub(super) fn waits_for_word(&self) -> bool {
        self.t.open.iter().any(|o| !o.went)
    }

    /// The doubt in one sentence, for the user.
    fn doubt(&self) -> Option<String> {
        let o = self.t.open.iter().find(|o| o.doubtful())?;
        let what = &o.what;
        if let Some(row) = &o.against {
            return Some(self.tell(&format!("Tôi đã bấm “{what}” một lần, nhưng trang vẫn hiện “{row}”, bạn kiểm tra giúp. Tôi không bấm lại."), &format!("I pressed “{what}” once, but the page still shows “{row}”. Please check it; I did not press again.")));
        }
        if let Some(shows) = o.shows.as_ref().filter(|_| !o.answered) {
            return Some(self.tell(&format!("Tôi đã bấm “{what}” một lần. Trang có dòng “{shows}”, nhưng tôi không chắc đó là câu trả lời cho lần bấm này, bạn kiểm tra giúp. Tôi không bấm lại."), &format!("I pressed “{what}” once. The page shows “{shows}”, but I can't tell whether that is its answer. Please check it; I did not press again.")));
        }
        Some(if o.answered {
            self.tell(&format!("Tôi đã bấm “{what}” một lần nhưng trang không cho biết đã thành công hay chưa, bạn kiểm tra giúp. Tôi không bấm lại."), &format!("I pressed “{what}” once, but the page did not say whether it went through. Please check it; I did not press again."))
        } else {
            self.tell(&format!("Tôi đã bấm “{what}” nhưng không thấy trang thay đổi, bạn kiểm tra giúp. Tôi không bấm lại."), &format!("I pressed “{what}” but did not see the page change. Please check it; I did not press again."))
        })
    }

    /// A question of the planner while a press is in doubt: Oxidive's own
    /// words about it go with it, so an answer is given knowing of it.
    pub(super) fn ask_with_doubt(&mut self, question: &str) -> (String, bool) {
        if self.commit.as_ref().is_some_and(|c| !c.weak) {
            self.close_commit();
        }
        self.read_open();
        match self.doubt() {
            Some(d) => (format!("{question}\n{d}"), true),
            None => (question.to_string(), false),
        }
    }

    /// The user was told of the doubt and answered. Clear words to press
    /// again count once, for the press they were told of.
    pub(super) fn user_answered(&mut self, reply: &str) {
        if again::wants_again(reply)
            && let Some(o) = self.t.open.iter_mut().find(|o| o.doubtful())
        {
            o.allowed = true;
        }
    }

    /// A press of the bare mouse, or a click on the window as a whole, where a
    /// click was refused because no control had the name asked for. What stands
    /// there now decides: the same words go ahead, a named button is pressed by its name, and anything else is
    /// the user's to say. None: go ahead.
    pub(super) fn round_refusal(&mut self, x: f64, y: f64) -> Option<Next> {
        let app = self.d.front_app().unwrap_or_default();
        let near = |p: &(f64, f64)| (p.0 - x).abs() < 24.0 && (p.1 - y).abs() < 24.0;
        let (_, label, _, grave) = self.refused_at.iter().rev().find(|r| near(&r.0) && r.2 == app)?.clone();
        if let Some(e) = self.d.element_at(x, y).filter(|e| matches!(e.role.as_str(), "AXButton" | "AXLink" | "AXMenuItem" | "AXMenuButton") && !e.name.trim().is_empty()) {
            return Some(Next::Failed(json!({"ok": false, "error": format!("not pressed: “{}” is there, not “{}”. If that is the one you want, use click with its name", safety::short(&e.name), safety::short(&label))})));
        }
        let lines = self.lines_at(x, y, 40.0);
        let words: Vec<String> = lines.iter().filter(|(r, _)| near_line(r, x, y)).map(|(_, t)| t.clone()).collect();
        let shown = on_button(lines, x, y).join(" ");
        let harm = grave || super::may_harm(&shown) || crate::pay::costs(&shown);
        if !harm && words.iter().any(|w| crate::target::match_score(&label, w) > 0) {
            return None;
        }
        let what = if shown.trim().is_empty() { safety::short(&label) } else { safety::short(&shown) };
        if self.bypass() {
            if !harm {
                return None;
            }
            return Some(self.left_unsure(&what));
        }
        let ask = if shown.trim().is_empty() {
            self.tell(&format!("Tôi không đọc được chỗ này có phải “{what}” không. Bấm vào đây?"), &format!("I can't read whether this is “{what}”. Press here?"))
        } else {
            self.tell(&format!("Chỗ này ghi “{what}”. Bấm vào đây?"), &format!("This spot says “{what}”. Press here?"))
        };
        match self.wait_hold(&ask, [x - 12.0, y - 12.0, 24.0, 24.0], false) {
            None => Some(Next::End(Outcome::Stopped, "Stopped".into())),
            Some(false) => Some(Next::Failed(json!({"ok": false, "error": "the user said no to this press"}))),
            Some(true) => {
                self.refused_at.retain(|r| !near(&r.0));
                None
            }
        }
    }

    /// Before the bare mouse goes down: a click refused there, and a button
    /// that says it costs money and that nothing names. None: go ahead.
    pub(super) fn bare_mouse(&mut self, x: f64, y: f64) -> Option<Next> {
        let refused = self.refused_at.len();
        if let Some(no) = self.round_refusal(x, y) {
            return Some(no);
        }
        // The user has just read what stands there and said yes.
        if self.refused_at.len() < refused || !self.d.element_at(x, y).as_ref().is_none_or(nameless) {
            return None;
        }
        let words = self.button_words(x, y);
        if !crate::pay::costs(&words) {
            return None;
        }
        if self.bypass() {
            return self.left_unbought(&words);
        }
        let ask = self.ask_to_buy(&words);
        match self.wait_hold(&ask, [x - 12.0, y - 12.0, 24.0, 24.0], false) {
            None => Some(Next::End(Outcome::Stopped, "Stopped".into())),
            Some(false) => Some(Next::Failed(json!({"ok": false, "error": "the user said no to this press"}))),
            Some(true) => None,
        }
    }

    pub(super) fn ask_to_buy(&self, words: &str) -> String {
        let words = safety::short(words);
        self.tell(&format!("Nút này ghi “{words}”, có thể tốn tiền. Bấm vào đây?"), &format!("This button says “{words}” and may cost money. Press it?"))
    }

    /// Never asked: such a button is left to the user. None: the request was
    /// to buy.
    pub(super) fn left_unbought(&mut self, words: &str) -> Option<Next> {
        if crate::pay::asks_to_buy(&self.cfg.task) {
            return None;
        }
        self.t.refused += 1;
        let words = safety::short(words);
        let text = self.tell(
            &format!("Nút này ghi “{words}”, có thể tốn tiền, nên tôi không bấm. Việc chưa xong, bạn xem rồi tự bấm nhé."),
            &format!("This button says “{words}” and may cost money, so I did not press it. The task is not finished. Please check it and press it yourself."),
        );
        (self.emit)(Event::Refused { text: text.clone() });
        Some(Next::End(Outcome::NeedsYou, text))
    }

    /// What the picture shows at the aim, where no control has the name asked
    /// for, or only one away from there. The very words asked for: the press
    /// goes to them. A number, for a click meant to type: it goes to that. With
    /// the words on the button.
    pub(super) fn by_the_picture(&mut self, r: Resolved, label: &str, aim: (f64, f64), typing: bool, entry: &mut Value) -> (Resolved, String) {
        let button = |role: &str| matches!(role, "AXButton" | "AXLink" | "AXMenuItem" | "AXMenuButton" | "AXTab");
        // The window, or what lies behind the things drawn: it has no text of
        // its own to type in.
        let area = |e: &Element| e.role == "AXWindow" || crate::target::area_text(e);
        // By name or by row, that area takes the press at its middle.
        let whole = matches!(&r, Resolved::Click { el: Some(e), .. } if area(e));
        let (words, number, far) = match &r {
            Resolved::Refuse { .. } => (true, typing && !self.d.element_at(aim.0, aim.1).is_some_and(|u| button(&u.role)), false),
            Resolved::Click { x, y, how, el: Some(e), .. } if *how != "on target" => {
                let off = crate::target::gap(e, aim);
                let far = (x - aim.0).hypot(y - aim.1) > crate::target::SNAP;
                (off > crate::target::FIELD_NEAR && (far || button(&e.role) || e.role == "AXStaticText"), typing && (off > 0.0 && !far || area(e)) && !crate::target::editable(e) && !button(&e.role), far && !area(e))
            }
            Resolved::Click { .. } if whole => (false, typing, false),
            _ => (false, false, false),
        };
        if !words && !number || !self.on_screen(aim) {
            return (r, String::new());
        }
        let t = std::time::Instant::now();
        // A named control this near would be the one meant, so words drawn as
        // near go before a control farther off.
        let down = if far { crate::target::SNAP } else { 40.0 };
        let lines = self.lines_at(aim.0, aim.1, down);
        entry["picture_read_ms"] = json!((t.elapsed().as_secs_f64() * 1000.0).round());
        let found = if words { drawn_words(&lines, label, aim, down).map(|l| (l, crate::target::BY_WORDS)) } else { None };
        let found = found.or_else(|| number.then(|| drawn_number(&lines, aim).or_else(|| self.number_in_box(&lines, aim)).or_else(|| self.number_beside(&lines, aim))).flatten().map(|l| (l, crate::target::BY_NUMBER)));
        let found = found.or_else(|| {
            let mut all = lines.iter().filter(|(_, t)| far && crate::target::match_score(label, t) == 2);
            all.next().filter(|(b, _)| all.next().is_none() && b[0] > aim.0 - 156.0 && b[0] + b[2] < aim.0 + 156.0 && b[1] > aim.1 - down + 2.0 && b[1] + b[3] < aim.1 + down - 2.0).and_then(|(b, _)| drawn_words(&lines, label, (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0), f64::MAX)).map(|l| (l, crate::target::BY_WORDS))
        });
        let Some(((at, text), how)) = found else {
            let several = far && lines.iter().filter(|(_, t)| crate::target::match_score(label, t) == 2).count() > 1;
            return (if several { Resolved::Refuse { there: format!("a place with several “{}” around it", safety::short(label)) } } else { r }, String::new());
        };
        // Words right beside the control of that name are its caption.
        if how == crate::target::BY_WORDS
            && let Resolved::Click { el: Some(e), .. } = &r
            && (e.x - at[0] - at[2]).max(at[0] - e.x - e.w).max(e.y - at[1] - at[3]).max(at[1] - e.y - e.h) <= crate::target::FIELD_NEAR
        {
            return (r, String::new());
        }
        entry["by_the_picture"] = json!(safety::short(&text));
        let (x, y) = (at[0] + at[2] / 2.0, at[1] + at[3] / 2.0);
        // Where a control tells how far it goes, only what is drawn on it is its
        // own: not the price printed beside a link.
        let mut lines = lines;
        if let Some(u) = self.d.element_at(x, y).filter(|u| button(&u.role)) {
            lines.retain(|(b, _)| crate::target::gap(&u, (b[0] + b[2] / 2.0, b[1] + b[3] / 2.0)) <= 0.0);
        }
        let said = on_button(lines, x, y).join(" ");
        (Resolved::Click { x, y, what: format!("“{}”", safety::short(&text)), how, verified: true, el: None }, said)
    }

    /// The large area at a point whose drawing nothing here can tell, by its
    /// role: the one the click was placed on, or, where nothing was named, the
    /// one that lies there. A small control without a name is none.
    pub(super) fn unread_there(&mut self, el: Option<&Element>, label: &str, verified: bool, (x, y): (f64, f64)) -> Option<String> {
        if let Some(e) = el {
            return crate::target::unread_area(label, e).then(|| e.role.clone());
        }
        if verified {
            return None;
        }
        // The hidden browser tells by itself where a page only draws.
        if self.d.front_app().as_deref() == Some(crate::browser_lane::APP_NAME) {
            return self.d.drawn_at(x, y).then(|| "AXCanvas".into());
        }
        match self.d.element_at(x, y) {
            Some(e) => crate::target::unread_area("", &e).then_some(e.role),
            None => Some(String::new()),
        }
    }

    /// Whether a spot nothing is written at is one to press, by a small box in
    /// the picture or by the planner's words, and not a place on a drawing.
    fn looks_a_button(&mut self, label: &str, x: f64, y: f64) -> bool {
        let l = format!(" {} ", label.to_lowercase());
        if ["icon", "button", "symbol", "plane", "airplane", "nút", "biểu tượng", "máy bay"].iter().any(|w| l.contains(w)) {
            return true;
        }
        self.sign_at(x, y)
    }

    /// A press that sends, pays or deletes, planned behind another action in
    /// the same reply, at a spot where nothing is by then: no control of that
    /// name in a window that names its controls, no words in the picture,
    /// nothing drawn like a button. The click before it had closed its menu. Pressed anyway it did
    /// nothing, but counted as sent, and was never tried again. Said once for
    /// each name; the next one is decided on a new picture.
    pub(super) fn nothing_there(&mut self, label: &str, how: &str, (x, y): (f64, f64)) -> Option<Value> {
        if !self.queued || how != crate::target::BY_NOTHING || self.gone.iter().any(|l| l == label) || self.d.drawn_at(x, y) || self.looks_a_button(label, x, y) || !self.button_words(x, y).is_empty() {
            return None;
        }
        self.gone.push(label.into());
        Some(json!({"ok": false, "error": format!("not clicked, so nothing was sent or pressed: there is no “{}” in the window now, and nothing at that place. What it was in, such as a menu, may have closed. Look at the new picture, open it again if needed, then click it", crate::safety::short(label))}))
    }

    /// Where a press that only closes a window over the app goes: the button
    /// macOS gives that window, else the one sign near the aim that closes a
    /// window. `None`: neither is there, or two signs are.
    pub(super) fn close_sign(&mut self, aim: (f64, f64)) -> Option<Resolved> {
        if let Some(e) = self.d.close_button(aim.0, aim.1).filter(|e| crate::target::gap(e, aim) <= crate::target::CLOSE_NEAR) {
            let (x, y) = e.center();
            return Some(Resolved::Click { x, y, what: e.describe(), how: "the window's own close button", verified: true, el: Some(e) });
        }
        // A button that shows "Close" and has another name in the program.
        let mut there = self.d.elements_near(aim.0, aim.1);
        if there.is_empty() {
            there = self.d.elements();
        }
        there.retain(|e| e.role == "AXButton" && e.w > 0.0 && e.h > 0.0 && e.w * e.h < 40_000.0 && crate::target::gap(e, aim) <= crate::target::CLOSE_NEAR && again::closes_in_the_program(&e.name));
        there.dedup_by(|a, b| a.center() == b.center());
        if let [e] = there.as_slice() {
            let (x, y) = e.center();
            return Some(Resolved::Click { x, y, what: e.describe(), how: "the close button beside the aim, by its name in the program", verified: true, el: Some(e.clone()) });
        }
        let f = self.d.grab().ok()?;
        let p = |v: f64| (v.max(0.0) * self.scale).round() as usize;
        let signs = vision::close_signs(&f, (p(aim.0), p(aim.1)), p(crate::target::CLOSE_NEAR), self.scale);
        let [b] = signs.as_slice() else { return None };
        let mid = |at: usize, long: usize| (at as f64 + long as f64 / 2.0) / self.scale;
        Some(Resolved::Click { x: mid(b.0, b.2), y: mid(b.1, b.3), what: "a close sign".into(), how: crate::target::BY_SIGN, verified: false, el: None })
    }

    /// Whether a press is one that closes a window and nothing else: by its
    /// label, and nothing written at the spot says otherwise.
    pub(super) fn only_closes(&mut self, label: &str, a: &Value, (x, y): (f64, f64)) -> bool {
        let harm = |w: &str| super::may_harm(w) || crate::pay::costs(w) || crate::pay::books(w) || agrees(w);
        if !again::closes_a_window(label) || a["commits"] == json!(true) || a["says"].as_str().is_some_and(|s| harm(&safety::plain_verbs(s))) {
            return false;
        }
        let read = self.button_words(x, y);
        !harm(&read) && !self.d.element_at(x, y).is_some_and(|e| e.w * e.h < 40_000.0 && harm(&e.name))
    }

    /// Whether the picture around a press that closes a window is as it was.
    pub(super) fn still_there(&mut self, before: &vision::Frame, (x, y): (f64, f64)) -> bool {
        let p = |v: f64| (v.max(0.0) * self.scale).round() as usize;
        let Ok(now) = self.d.grab() else { return false };
        let (l, t) = (p(x - 60.0), p(y - 60.0));
        vision::changed_in(before, &now, (l, t, p(x + 60.0).min(before.w).saturating_sub(l), p(y + 60.0).min(before.h).saturating_sub(t))) < 0.1
    }

    /// What a press may do at a spot of a large area, where only the picture
    /// and the planner's words tell what is drawn. `area`: something lies
    /// there, and not nothing at all.
    pub(super) fn over_area(&mut self, label: &str, a: &Value, (x, y): (f64, f64), said: &str, area: bool) -> Drawn {
        let harm = |w: &str| super::may_harm(w) || crate::pay::books(w) || agrees(w);
        // "Sends the note" tells of a button that says "send".
        let says: String = a["says"].as_str().unwrap_or_default().split(' ').map(|w| w.strip_suffix('s').unwrap_or(w)).collect::<Vec<_>>().join(" ");
        let read = if said.is_empty() { self.button_words(x, y) } else { said.to_string() };
        // A long text is no button.
        let nothing = read.trim().is_empty();
        let read = if read.split_whitespace().count() <= 4 { read } else { String::new() };
        let commits = a["commits"].as_bool();
        let told: Vec<&str> = [label, &says, &read].into_iter().filter(|w| harm(w)).collect();
        // Asked what the sign does, the planner cannot tell: it is the user's.
        let untold = nothing && commits != Some(false) && a["says"].as_str().is_some_and(|w| w.trim().is_empty() || w.trim().to_lowercase().starts_with("unknown"));
        if told.is_empty() && commits != Some(true) && !untold {
            if commits == Some(false) || !nothing || self.game || !self.looks_a_button(if area { label } else { "" }, x, y) {
                self.area_asked = 0;
                return Drawn::Plain;
            }
            // Nothing is written there: only the planner sees what it is.
            self.area_asked += 1;
            if self.area_asked <= 2 {
                return Drawn::Back(Next::Failed(json!({"ok": false, "error": "not pressed yet: nothing here tells what is drawn at that spot. Look at the picture and send the click again with commits: true when a press there may send, delete, pay, order, book, submit or confirm anything, or when you cannot tell, and commits: false when it cannot (a place on a drawing, a map or a game, a tool, a next page). Give also says: what a press there does, in one to four words, or unknown. Give both with every click on this area."})));
            }
        }
        self.area_asked = 0;
        // What the user asked for, and nothing else, is theirs already.
        if self.bypass() {
            if !told.is_empty() && told.iter().all(|w| self.asked_for(w)) {
                return Drawn::Plain;
            }
            let what = if read.is_empty() { label } else { &read };
            return Drawn::Back(self.left_unsure(what));
        }
        Drawn::MayHarm(safety::short(if read.is_empty() { label } else { &read }))
    }

    /// Never asked: a button that may do harm, and that only the picture
    /// names, is left to the user.
    pub(super) fn left_unsure(&mut self, what: &str) -> Next {
        self.t.refused += 1;
        let what = safety::short(what);
        let text = self.tell(
            &format!("Tôi không chắc nút “{what}” sẽ làm gì nên không bấm: nút này có thể gửi, xóa, đặt hàng hoặc trả tiền. Việc chưa xong, bạn xem rồi tự bấm nhé."),
            &format!("I could not make sure what “{what}” does, so I did not press it: it may send, delete, order or pay. The task is not finished. Please check it and press it yourself."),
        );
        (self.emit)(Event::Refused { text: text.clone() });
        Next::End(Outcome::NeedsYou, text)
    }

    /// The picture close around a number, to tell whether a click put the
    /// cursor there.
    pub(super) fn picture_at(&mut self, x: f64, y: f64) -> Vec<u8> {
        let Ok(f) = self.d.grab() else { return Vec::new() };
        let s = self.scale;
        crate::vision::sampled(&f, (((x - 40.0).max(0.0) * s) as usize, ((y - 14.0).max(0.0) * s) as usize, (80.0 * s) as usize, (28.0 * s) as usize))
    }

    /// All the words on the drawn button at a point: the line there and what
    /// stands close under, over or beside it, such as a price in small print.
    pub(super) fn button_words(&mut self, x: f64, y: f64) -> String {
        on_button(self.lines_at(x, y, 40.0), x, y).join(" ")
    }

    /// Whether the user asked for what this button says it does.
    pub(super) fn asked_for(&self, button: &str) -> bool {
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        let deed = safety::deed(button);
        if deed == "pay" || crate::pay::books(button) { crate::pay::asks_to_buy(task) } else { !deed.is_empty() && deed == safety::deed(task) && !safety::takes_all(button) }
    }

    /// The same for what the planner says of a sign: one of its words names
    /// what the user asked for, and none names anything else that may harm.
    pub(super) fn asked_for_all(&self, said: &[&str]) -> bool {
        said.iter().any(|w| self.asked_for(w)) && said.iter().all(|w| self.asked_for(w) || !(super::may_harm(w) || crate::pay::books(w) || safety::takes_all(w)))
    }

    /// Whether a point lies on a drawing: a large area without a name, or
    /// nothing that anybody tells of. A small control without a name is none.
    pub(super) fn drawn_spot(&mut self, x: f64, y: f64) -> bool {
        self.d.drawn_at(x, y)
            || self.d.front_app().as_deref() != Some(crate::browser_lane::APP_NAME)
                && self.d.element_at(x, y).is_none_or(|u| u.name.trim().is_empty() && (u.role == "AXCanvas" || crate::target::silent_area(&u)))
    }

    /// The words the picture shows around a point, read on this Mac. None where
    /// another app's window that must not be read lies over it.
    fn lines_at(&mut self, x: f64, y: f64, down: f64) -> Vec<([f64; 4], String)> {
        let (sw, sh) = self.points;
        // No further than the window pressed: beside it is another app.
        let app = self.d.front_app().unwrap_or_default();
        let w = self.d.app_windows(&app).into_iter().find(|w| x >= w[0] && x <= w[0] + w[2] && y >= w[1] && y <= w[1] + w[3]).unwrap_or([0.0, 0.0, sw, sh]);
        let (l, t) = ((x - 160.0).max(w[0]).max(0.0), (y - down).max(w[1]).max(0.0));
        let part = [l, t, (x + 160.0).min(w[0] + w[2]).min(sw) - l, (y + down).min(w[1] + w[3]).min(sh) - t];
        let Some(mut over) = self.d.lying_over(part, &self.cfg.excluded_apps) else { return Vec::new() };
        // Oxidive's windows lie on the screen, not on a page behind it.
        if app != crate::browser_lane::APP_NAME {
            over.extend(self.ctl.own_rects());
        }
        if over.iter().any(|r| x >= r[0] && x <= r[0] + r[2] && y >= r[1] && y <= r[1] + r[3]) {
            return Vec::new();
        }
        let Ok(f) = self.d.grab() else { return Vec::new() };
        self.d.picture_lines(&f, part)
    }

    /// The one-coloured shape in the picture around a point, within `w`.
    fn shape_around(&mut self, at: (f64, f64), w: [f64; 4]) -> Option<[f64; 4]> {
        let f = self.d.grab().ok()?;
        let p = |v: f64| (v.max(0.0) * self.scale) as usize;
        let b = vision::shape_at(&f, (p(at.0), p(at.1)), (p(w[0]), p(w[1]), p(w[2]), p(w[3])))?;
        Some([b.0, b.1, b.2, b.3].map(|v| v as f64 / self.scale))
    }

    /// Whether the picture shows a small box at a point, as a button with a
    /// sign has, and not a map, a sheet or a picture.
    pub(super) fn sign_at(&mut self, x: f64, y: f64) -> bool {
        let around = [(x - 240.0).max(0.0), (y - 160.0).max(0.0), 480.0, 320.0];
        self.shape_around((x, y), around).is_some_and(|b| (16.0..=200.0).contains(&b[2]) && (16.0..=80.0).contains(&b[3]))
    }

    /// The number in the drawn box that the aim is in, when nothing else is
    /// written there: the aim may be at the other end of a wide field.
    fn number_in_box(&mut self, lines: &[([f64; 4], String)], aim: (f64, f64)) -> Option<([f64; 4], String)> {
        let app = self.d.front_app().unwrap_or_default();
        let w = self.d.app_windows(&app).into_iter().find(|w| aim.0 >= w[0] && aim.0 <= w[0] + w[2] && aim.1 >= w[1] && aim.1 <= w[1] + w[3])?;
        let [x, y, bw, bh] = self.shape_around(aim, w)?;
        if !(24.0..=320.0).contains(&bw) || !(14.0..=60.0).contains(&bh) || aim.0 < x || aim.0 > x + bw || aim.1 < y || aim.1 > y + bh {
            return None;
        }
        let inside: Vec<_> = lines.iter().filter(|(r, _)| (x..=x + bw).contains(&(r[0] + r[2] / 2.0)) && (y..=y + bh).contains(&(r[1] + r[3] / 2.0))).collect();
        match inside.as_slice() {
            [l] if is_number(&l.1) => Some((*l).clone()),
            _ => None,
        }
    }

    /// The number in a drawn box that the aim is in or just beside, whatever
    /// the box looks like. None at other words, or between two boxes.
    fn number_beside(&mut self, lines: &[([f64; 4], String)], aim: (f64, f64)) -> Option<([f64; 4], String)> {
        let mid = |r: &[f64; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        let within = |b: &[f64; 4], p: (f64, f64), by: f64| p.0 >= b[0] - by && p.0 <= b[0] + b[2] + by && p.1 >= b[1] - by && p.1 <= b[1] + b[3] + by;
        if lines.iter().any(|(r, t)| !is_number(t) && within(r, aim, 4.0)) {
            return None;
        }
        let f = self.d.grab().ok()?;
        let p = |v: f64| (v.max(0.0) * self.scale).round() as usize;
        let off = |b: &[f64; 4]| {
            let (dx, dy) = ((b[0] - aim.0).max(aim.0 - b[0] - b[2]).max(0.0), (b[1] - aim.1).max(aim.1 - b[1] - b[3]).max(0.0));
            (dx <= crate::target::FIELD_NEAR && dy <= 8.0).then(|| dx.hypot(dy))
        };
        // The box around a place, where it has a field's size.
        let boxed = |r: [f64; 4]| {
            let b = vision::box_around(&f, (p(r[0]), p(r[1]), p(r[2]), p(r[3])), (p(320.0), p(60.0)))?;
            let b = [b.0, b.1, b.2, b.3].map(|v| v as f64 / self.scale);
            ((24.0..=320.0).contains(&b[2]) && (14.0..=60.0).contains(&b[3])).then_some(b)
        };
        let written = |b: &[f64; 4]| lines.iter().filter(|(o, _)| within(b, mid(o), 0.0)).count();
        let mut near: Vec<(f64, [f64; 4], Option<([f64; 4], String)>)> =
            lines.iter().filter(|(_, t)| is_number(t)).filter_map(|l| boxed(l.0).filter(|b| written(b) == 1).and_then(|b| Some((off(&b)?, b, Some(l.clone()))))).collect();
        // A digit alone is often not read: the boxes in reach that seem empty.
        for dx in [0.0, -12.0, 12.0, -22.0, 22.0, -34.0, 34.0, -46.0, 46.0] {
            if let Some(b) = boxed([aim.0 + dx - 4.0, aim.1 - 4.0, 8.0, 8.0]).filter(|b| written(b) == 0)
                && let Some(o) = off(&b)
            {
                // Something drawn over the place, such as an arrow, cuts a
                // box short: of those that overlap the largest is the box.
                let same = |n: &[f64; 4]| n[0] < b[0] + b[2] && b[0] < n[0] + n[2] && n[1] < b[1] + b[3] && b[1] < n[1] + n[3];
                if !near.iter().any(|(_, n, read)| same(n) && (read.is_some() || n[2] * n[3] >= b[2] * b[3])) {
                    near.retain(|(_, n, _)| !same(n));
                    near.push((o, b, None));
                }
            }
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (_, b, read) = match near.as_slice() {
            [one] => one,
            [one, next, ..] if one.0 == 0.0 && next.0 > 0.0 || one.0 + 8.0 < next.0 => one,
            _ => return None,
        };
        if read.is_some() {
            return read.clone();
        }
        let inside = (p(b[0] + 3.0), p(b[1] + 3.0), p(b[2] - 6.0), p(b[3] - 6.0));
        let pieces = vision::pieces(&f, inside, p(6.0));
        if pieces.len() > 3 {
            return None;
        }
        let mut found = Vec::new();
        for (x, y, w, h) in pieces {
            let more = p(4.0);
            let part = (x.saturating_sub(more), y.saturating_sub(more), w + 2 * more, h + 2 * more);
            let three = vision::thrice(&f, part);
            let whole = [0.0, 0.0, self.points.0, three.h as f64 * self.points.0 / three.w.max(1) as f64];
            let texts = self.d.picture_lines(&three, whole);
            if !texts.is_empty() && texts.iter().all(|(_, t)| is_number(t)) {
                found.push(([x, y, w, h].map(|v| v as f64 / self.scale), "number".to_string()));
            }
        }
        (found.len() == 1).then(|| found.remove(0))
    }

    /// The part of the screen with the front window there, and what lies over
    /// it: words there are not the window's. None when it must not be read.
    pub(super) fn window_to_read(&mut self, at: Option<(f64, f64)>) -> Option<([f64; 4], Vec<[f64; 4]>)> {
        let app = self.d.front_app().unwrap_or_default();
        let (sw, sh) = self.points;
        let w = self.d.app_windows(&app).into_iter().find(|w| at.is_none_or(|(x, y)| x >= w[0] && x <= w[0] + w[2] && y >= w[1] && y <= w[1] + w[3]))?;
        let (l, t) = (w[0].max(0.0), w[1].max(0.0));
        let part = [l, t, (w[0] + w[2]).min(sw) - l, (w[1] + w[3]).min(sh) - t];
        let mut over = self.d.lying_over(part, &self.cfg.excluded_apps)?;
        over.extend(self.ctl.own_rects());
        Some((part, over))
    }

    /// Has the window read while the press at a point settles.
    pub(super) fn read_beside_the_press(&mut self, x: f64, y: f64) -> Vec<[f64; 4]> {
        let Some((part, over)) = self.window_to_read(Some((x, y))) else { return Vec::new() };
        self.read_beside = Some(part);
        over
    }

    /// Has the picture of a look read while the planner thinks about it.
    pub(super) fn read_ahead(&mut self, picture: vision::Frame) {
        let before = self.ahead.take();
        if self.cfg.mode != crate::protocol::Mode::Act || self.game || self.private().is_some() {
            return;
        }
        let Some((part, over)) = self.window_to_read(None) else { return };
        // The same picture is not read twice.
        if let Some(mut a) = before
            && a.part == part
            && vision::tile_diff(&a.picture, &picture).bbox.is_none()
        {
            a.over = over;
            self.ahead = Some(a);
            return;
        }
        let Some(read) = self.d.line_reader() else { return };
        let (say, hear) = std::sync::mpsc::channel();
        let picture = std::sync::Arc::new(picture);
        let shown = picture.clone();
        std::thread::spawn(move || say.send(read(&shown, part)));
        self.ahead = Some(Ahead { read: hear, lines: None, picture, part, over });
    }

    /// A click by row on words that the picture the planner saw shows once
    /// more, where no control has them: it is told both places and asked
    /// which one, before anything is pressed. Once for each window and words.
    pub(super) fn which_of_them(&mut self, e: &Element, entry: &mut Value) -> Option<Next> {
        let mut a = self.ahead.take()?;
        if a.lines.is_none() {
            a.lines = a.read.recv_timeout(AHEAD).ok();
        }
        entry["read_ahead"] = json!(a.lines.as_ref().map(Vec::len));
        let name = crate::nav::fold(&e.name);
        let named: Vec<Element> = self.cached.iter().filter(|o| crate::target::match_score(&name, &crate::nav::fold(&o.name)) == 2).cloned().collect();
        let mut others = twins(e, a.lines.as_deref().unwrap_or_default(), &a.over, &named);
        if !others.is_empty() {
            let places: Vec<Value> = others.iter().map(|c| json!({"x": c.0.round(), "y": c.1.round(), "inside": known_there(&self.rows, &name, *c)})).collect();
            entry["drawn_again"] = json!(places);
        }
        others.retain(|c| known_there(&self.rows, &name, *c).is_none());
        let picture = a.picture.clone();
        self.ahead = Some(a);
        if others.is_empty() {
            return None;
        }
        let window = self.d.window_title().unwrap_or_default();
        if self.asked_which.contains(&(window.clone(), name.clone())) {
            return None;
        }
        // The screen went on since: the press is told about afterwards.
        let now = self.d.grab().ok()?;
        let s = self.scale;
        let patch = |f: &vision::Frame, (x, y): (f64, f64)| vision::sampled(f, (((x - 40.0).max(0.0) * s) as usize, ((y - 14.0).max(0.0) * s) as usize, (80.0 * s) as usize, (28.0 * s) as usize));
        if std::iter::once(e.center()).chain(others.iter().copied()).any(|c| vision::samples_differ(&patch(&picture, c), &patch(&now, c)) >= 0.005) {
            return None;
        }
        self.asked_which.insert((window, name.clone()));
        self.told_which = Some(name);
        entry["asked_which"] = json!(true);
        let (name, here, others) = places(e, &others, self.look_points());
        Some(Next::Failed(json!({"ok": false, "error": format!("not pressed yet: this row is the “{name}” at {here}. The picture shows “{name}” also at {others}, which is not in visible_controls. Check in the picture which of them the request means and what stands beside each, then click that one by label, x and y. Nothing was pressed, so there is nothing to undo or to report.")})))
    }

    /// A control pressed by its row was chosen from a list that gives no
    /// places. Where its words are drawn once more and no control there has
    /// them, the planner could not know: it is told which one was pressed.
    pub(super) fn same_words_elsewhere(&mut self, e: &Element, over: Vec<[f64; 4]>, entry: &mut Value, result: &mut Value) {
        let Some(read) = self.beside.take() else { return };
        // Without marks: the reading takes one for another ("Tăt").
        let name = crate::nav::fold(&e.name);
        let named = self.cached.iter().filter(|o| crate::target::match_score(&name, &crate::nav::fold(&o.name)) == 2).cloned().collect();
        let b = Beside { read, pressed: e.clone(), over, named };
        let t = Instant::now();
        let lines = b.read.recv_timeout(READING);
        entry["beside_ms"] = json!((ms(t.elapsed()) * 10.0).round() / 10.0);
        match lines {
            Ok(lines) => {
                if let Some(note) = b.elsewhere(&lines, self.look_points()) {
                    result["also_drawn"] = json!(note);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                result["also_drawn"] = json!(self.late.len());
                self.late.push(b);
            }
            Err(_) => {}
        }
    }

    /// The same for readings that came only after the press was over: put in
    /// before the results go out, without waiting for them.
    pub(super) fn words_read_late(&mut self, results: &mut [(crate::live::FnCall, Value)]) {
        let (late, points) = (std::mem::take(&mut self.late), self.look_points());
        for (_, r) in results.iter_mut() {
            let Some(i) = r["also_drawn"].as_u64() else { continue };
            let note = late.get(i as usize).and_then(|b| b.elsewhere(&b.read.try_recv().ok()?, points));
            eprintln!("read late: {}", note.as_deref().unwrap_or("nothing"));
            match (note, r.as_object_mut()) {
                (Some(n), _) => r["also_drawn"] = json!(n),
                (None, Some(o)) => drop(o.remove("also_drawn")),
                _ => {}
            }
        }
    }

    /// Whether the close-up about to be taken shows something that the same
    /// close-up has not shown before. The first has none to be told from: no.
    pub(super) fn shows_new(&mut self, sig: &str) -> bool {
        let Some((x, y, w, h)) = self.zoom_next else { return false };
        let Ok(f) = self.d.grab() else { return false };
        let s = self.scale;
        let now = crate::vision::sampled(&f, ((x * s) as usize, (y * s) as usize, (w * s) as usize, (h * s) as usize));
        let mut before = self.close_ups.iter().filter(|c| c.0 == sig).peekable();
        let first = before.peek().is_none();
        if before.any(|c| crate::vision::samples_differ(&c.1, &now) < 0.001) {
            return false;
        }
        self.close_ups.push_back((sig.to_string(), now));
        if self.close_ups.len() > 12 {
            self.close_ups.pop_front();
        }
        !first
    }

    /// Notes an action that failed or got something done; how many of the
    /// last 30 failed.
    pub(super) fn tried(&mut self, failed: bool) -> usize {
        self.tries.push_back(failed);
        if self.tries.len() > 30 {
            self.tries.pop_front();
        }
        self.tries.iter().filter(|f| **f).count()
    }

    /// Before the bare pointer goes down on a spot (mouse, or a drag or a
    /// stroke that ends where it began). A button that pays, sends or deletes
    /// is pressed by click, which asks and checks.
    pub(super) fn bare_press(&mut self, x: f64, y: f64) -> Option<Value> {
        let presses = |e: &Element| matches!(e.role.as_str(), "AXButton" | "AXLink" | "AXMenuItem" | "AXMenuButton");
        let holds = |e: &Element| x >= e.x && y >= e.y && x <= e.x + e.w && y <= e.y + e.h;
        // The words on a button can be an element of their own.
        let mut hit = self.d.element_at(x, y).filter(|e| presses(e) || e.role == "AXStaticText");
        if hit.as_ref().is_none_or(|e| !presses(e))
            && let Some(b) = self.d.window_elements().into_iter().filter(|e| presses(e) && holds(e)).min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)))
        {
            hit = Some(b);
        }
        let name = hit.map(|e| e.name).unwrap_or_default();
        let commits = !name.is_empty() && self.commits(&[&name]);
        if let Some(no) = self.again(&name, &[], Some((x, y)), commits) {
            return Some(no);
        }
        // A page about paying that gives no text to read.
        if name.is_empty() && self.d.window_title().is_some_and(|t| again::pay_page(&t)) && (self.page_unread() || self.d.page_unread()) {
            return Some(json!({"ok": false, "error": "not pressed: this page is about paying and gives no text to read, so a press there goes only through click. Use click"}));
        }
        let short = again::shown_name(&name);
        (again::commits(&name) && !safety::deed(short).is_empty() && !short.contains('.') && short.split_whitespace().count() <= 4)
            .then(|| json!({"ok": false, "error": format!("not pressed: “{}” is there, and a button that orders, pays, sends or deletes is pressed only with click and its name, so it can be checked first. Use click", safety::short(&name))}))
    }

    /// On a page that gives no text to read: whether its picture shows that
    /// the last press was carried out, and all of `facts` (numbers, names,
    /// what the planner expects to read). Read on this Mac, and only for this
    /// answer: what a picture says never makes a second press possible.
    pub(super) fn picture_confirms(&mut self, facts: &[String]) -> bool {
        let Some(c) = self.commit.take() else { return false };
        let yes = !c.acted_since && c.page.is_some() && self.private().is_none() && self.d.front_app().as_deref() == Some(&c.before.app) && self.shows_done(&c, facts).unwrap_or(false);
        self.commit = Some(c);
        yes
    }

    /// Where the page is, no further than its own window: beside that is
    /// another app.
    fn page_area(&mut self) -> Option<[f64; 4]> {
        let page = crate::target::web_page(&self.d.elements()).map(|p| [p.x, p.y, p.w, p.h])?;
        let app = self.d.front_app()?;
        let w = self.d.app_windows(&app).into_iter().find(|w| w[2] > 80.0 && w[3] > 80.0)?;
        let (x, y) = (page[0].max(w[0]), page[1].max(w[1]));
        let (r, b) = ((page[0] + page[2]).min(w[0] + w[2]), (page[1] + page[3]).min(w[1] + w[3]));
        (r > x && b > y).then_some([x, y, r - x, b - y])
    }

    fn shows_done(&mut self, c: &Commit, facts: &[String]) -> Option<bool> {
        let page = self.page_area()?;
        let mut over = self.d.lying_over(page, &self.cfg.excluded_apps)?;
        let now = self.d.grab().ok()?;
        // Oxidive's own bar can show the planner's words over the page.
        over.extend(self.ctl.own_rects());
        let touches = |a: &[f64; 4]| over.iter().any(|b| a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]);
        let lines: Vec<again::Line> = self.d.picture_lines(&now, page).into_iter().filter(|(at, _)| !touches(at)).collect();
        if lines.iter().any(|(_, t)| safety::injection_text(t)) {
            self.injected = true;
            return Some(false);
        }
        // The picture from before the press is read only if this one has
        // something to say.
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        if !again::may_confirm(&c.what, task, &lines, facts) {
            return Some(false);
        }
        // That one was looked over for private windows only where the page was
        // then. Elsewhere it is not read.
        let was = c.page?;
        if page[0] < was[0] - 1.0 || page[1] < was[1] - 1.0 || page[0] + page[2] > was[0] + was[2] + 1.0 || page[1] + page[3] > was[1] + was[3] + 1.0 {
            return Some(false);
        }
        let old = self.d.picture_lines(&c.before.frame, page);
        Some(again::confirmed(&c.what, task, &old, &lines, facts))
    }

    /// "Done" is sent back because its check did not match. The page changed
    /// after the press, which says nothing of how it ended: the same press is
    /// not the way to fix it, unless the page says that it failed.
    pub(super) fn hold_press(&mut self) {
        self.close_commit();
        let Some(c) = self.commit.as_ref().filter(|c| !c.weak && !c.acted_since) else { return };
        if self.t.open.iter().any(|o| o.what == c.what) {
            return;
        }
        let deed = safety::deed(again::shown_name(&c.what));
        let open = Open { what: c.what.clone(), deed, at: c.at, app: c.before.app.clone(), pages: vec![c.before.title.clone()], texts: c.before.texts.clone(), goods: Goods::default(), exact: Vec::new(), weak: None, acted: false, answered: true, went: false, says: false, busy: false, refused: false, allowed: false, against: None, held: Some(false), shows: None };
        self.t.open.push(open);
        self.read_open();
    }

    /// The check matched after all.
    pub(super) fn let_go(&mut self) {
        self.t.open.retain(|o| o.held.is_none());
        self.name_unsure();
    }

    /// "Done" after a press, on a web page that can be read: what the page
    /// shows against it. From then on that press is not made again, unless
    /// the user says so.
    pub(super) fn page_against(&mut self, summary: &str) -> Option<String> {
        let (app, title) = (self.d.front_app().unwrap_or_default(), self.d.window_title().unwrap_or_default());
        let denied = self.t.open.iter().any(|o| o.against.is_some());
        let c = self.commit.as_ref().filter(|c| !c.weak && !c.before.lines.is_empty() && c.before.app == app && (denied || !c.acted_since))?;
        if denied && c.before.title != title || self.private().is_some() {
            return None;
        }
        let now = page_lines(&self.d.window_texts());
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        let c = self.commit.as_ref()?;
        let row = again::against(&c.what, task, summary, &c.before.lines, &now);
        let (what, at, texts) = (c.what.clone(), c.at, c.before.texts.clone());
        self.t.open.retain(|o| o.against.is_none());
        if row.is_some() {
            let deed = safety::deed(again::shown_name(&what));
            self.t.open.push(Open { what, deed, at, app, pages: vec![title], texts, goods: Goods::default(), exact: Vec::new(), weak: None, acted: true, answered: true, went: false, says: false, busy: false, refused: false, allowed: false, against: row.clone(), held: None, shows: None });
        }
        self.name_unsure();
        row
    }

    /// The page speaks against "done": another look, once. Then the user is
    /// told what it shows.
    pub(super) fn sent_back(&mut self, row: String, summary: String, entry: &mut Value) -> super::Next {
        entry["page_against"] = json!(row);
        if !std::mem::replace(&mut self.against_told, true) {
            return super::Next::Failed(json!({"ok": false, "error": format!("not confirmed: since that press the page shows “{row}”, which does not bear out your summary. Do not press the button again. Look at the row the user means. If it is still open or went wrong, call done and say exactly that; if the page needs a moment, wait once and look again.")}));
        }
        super::Next::End(Outcome::NeedsYou, summary)
    }

    /// Whether the page read so before the last press already.
    pub(super) fn read_before(&self, expect: &str) -> bool {
        let expect = expect.trim().to_lowercase();
        self.commit.as_ref().is_some_and(|c| c.before.lines.iter().any(|l| l.1.to_lowercase().contains(&expect)))
    }

    /// After a reply was carried out: a marked press in it that was refused or
    /// left out. Not one the user stopped, nor one that would have been the
    /// second of its kind.
    pub(super) fn note_missed(&mut self, results: &[(crate::live::FnCall, Value)]) {
        // Written twice, by row and by place: pressed once is pressed.
        let went = |label: &Value| results.iter().any(|(c, r)| c.name == "click" && r["ok"] == true && c.args["label"] == *label);
        let missed = results.iter().rev().find(|(c, _)| c.args["commits"].as_bool() == Some(true)).filter(|(c, r)| r["ok"] != true && !went(&c.args["label"])).and_then(|(c, r)| {
            let why = r["error"].as_str().unwrap_or("");
            let what = c.args["label"].as_str().map(str::trim).filter(|l| !l.is_empty())?;
            (!why.contains("the user") && !why.contains("the same click ran") && !self.t.open.iter().any(|o| o.refused)).then(|| safety::short(what))
        });
        if let Some(what) = missed {
            self.missed = Some(Missed { what, texts: self.d.window_texts().iter().map(exact).collect() });
        }
    }

    /// "Done" although the button for it was never pressed, and nothing in
    /// the window tells that it was done another way: that button. `expect`:
    /// what the planner says shows now.
    pub(super) fn never_pressed(&mut self, summary: &str, expect: &str) -> Option<String> {
        let m = self.missed.as_ref().filter(|_| !again::says_not(summary))?;
        let now = self.d.window_texts();
        let fresh: Vec<&str> = now
            .iter()
            .filter(|e| !m.texts.contains(&exact(e)) && !matches!(e.role.as_str(), "AXLink" | "AXButton" | "AXMenuItem" | "AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField" | "AXTab"))
            .flat_map(|e| [e.name.as_str(), e.value.as_str()])
            .filter(|t| !t.trim().is_empty())
            .collect();
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        let expect = expect.trim().to_lowercase();
        // What the user named is gone from the page: it was deleted.
        let gone = || {
            let shown: Vec<String> = now.iter().map(exact).collect();
            safety::deed(again::shown_name(&m.what)) == "delete" && !now.is_empty() && m.texts.iter().filter(|t| !shown.contains(t)).any(|t| again::of_task(name_in(t), task))
        };
        let told = again::told_done(&m.what, task, fresh.iter().copied()) || !expect.is_empty() && fresh.iter().any(|t| t.to_lowercase().contains(&expect)) || gone();
        (!told).then(|| m.what.clone())
    }

    /// The end of the run, however it ended.
    pub(super) fn end_commit(&mut self, outcome: Outcome, summary: String) -> (Outcome, String) {
        if outcome != Outcome::Stopped && !self.commit.as_ref().is_some_and(|c| c.acted_since) {
            self.close_commit();
        }
        self.read_open();
        if outcome != Outcome::Stopped
            && let Some(doubt) = self.doubt()
        {
            return (Outcome::NeedsYou, doubt);
        }
        if self.t.unread && outcome == Outcome::Done {
            let more = self.tell("Tôi không đọc được tên nút đã bấm, chỉ thấy trang thay đổi, bạn xem lại giúp.", "I could not read the name of the button I pressed, only see the page change. Please check it.");
            return (outcome, format!("{} {more}", summary.trim_end()));
        }
        (outcome, summary)
    }
}

/// Whether a button says yes to something, or ends an order: what it agrees to
/// stands elsewhere. "Done", "Save" and "Next" are no such words.
fn agrees(label: &str) -> bool {
    const WORDS: [&str; 15] = ["yes", "ok", "okay", "confirm", "agree", "accept", "approve", "proceed", "continue", "checkout", "complete", "finish", "place", "transfer", "sign"];
    const VI: [&str; 6] = ["đồng ý", "xác nhận", "chấp nhận", "hoàn tất", "tiếp tục", "chuyển"];
    let l = label.to_lowercase();
    let words: Vec<&str> = l.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    words.len() <= 3 && (words.first().is_some_and(|w| WORDS.contains(w)) || VI.iter().any(|p| words.join(" ").contains(p)))
}

/// What stands at a spot of an area that names nothing there.
pub(super) enum Drawn {
    Plain,
    MayHarm(String),
    Back(Next),
}

/// Whether an element says nothing of the button drawn on it: a window, a
/// whole area.
pub(super) fn nameless(e: &Element) -> bool {
    e.role == "AXWindow" || e.w * e.h >= 40_000.0 && !matches!(e.role.as_str(), "AXTextArea" | "AXTextField") || e.name.trim().is_empty() && e.role != "AXTextField"
}

fn near_line(r: &[f64; 4], x: f64, y: f64) -> bool {
    x >= r[0] - 8.0 && x <= r[0] + r[2] + 8.0 && y >= r[1] - 8.0 && y <= r[1] + r[3] + 8.0
}

/// The one line at the aim that says just what was asked for: whole, with no
/// other word right beside it and not cut off where the reading ended.
fn drawn_words(lines: &[([f64; 4], String)], label: &str, aim: (f64, f64), down: f64) -> Option<([f64; 4], String)> {
    let whole = |r: &[f64; 4]| {
        r[0] > aim.0 - 156.0 && r[0] + r[2] < aim.0 + 156.0 && r[1] > aim.1 - down + 2.0 && r[1] + r[3] < aim.1 + down - 2.0
            && !lines.iter().any(|(b, t)| {
                b != r && t.chars().any(char::is_alphanumeric) && (r[1] + r[3]).min(b[1] + b[3]) - r[1].max(b[1]) > 0.5 * r[3].min(b[3]) && b[0].max(r[0]) - (b[0] + b[2]).min(r[0] + r[2]) < r[3].max(b[3])
            })
    };
    let mut near: Vec<_> = lines.iter().filter(|(r, t)| near_line(r, aim.0, aim.1) && crate::target::match_score(label, t) == 2).collect();
    if near.len() > 1 {
        near.retain(|(r, _)| aim.0 >= r[0] && aim.0 <= r[0] + r[2] && aim.1 >= r[1] && aim.1 <= r[1] + r[3]);
    }
    match near.as_slice() {
        [l] if whole(&l.0) => Some((*l).clone()),
        _ => None,
    }
}

/// Digits with at most a sign and a short unit.
fn is_number(t: &str) -> bool {
    let t = t.trim().trim_start_matches(['-', '+', '−']);
    t.starts_with(|c: char| c.is_ascii_digit()) && t.chars().filter(|c| c.is_alphabetic()).count() <= 3
}

/// The number at the aim, or just beside it: digits with at most a sign and a
/// short unit. None where two are as close.
fn drawn_number(lines: &[([f64; 4], String)], aim: (f64, f64)) -> Option<([f64; 4], String)> {
    let off = |r: &[f64; 4]| (r[0] - aim.0).max(aim.0 - r[0] - r[2]).max(0.0);
    let mut near: Vec<_> = lines.iter().filter(|(r, t)| is_number(t) && off(r) <= crate::target::FIELD_NEAR && aim.1 >= r[1] - 8.0 && aim.1 <= r[1] + r[3] + 8.0).collect();
    near.sort_by(|a, b| off(&a.0).total_cmp(&off(&b.0)));
    match near.as_slice() {
        [l] => Some((*l).clone()),
        [l, next, ..] if off(&l.0) + 8.0 < off(&next.0) => Some((*l).clone()),
        _ => None,
    }
}

/// The lines of one button: from the line at the point on to each line closer
/// to it than two buttons one over the other are.
fn on_button(mut lines: Vec<([f64; 4], String)>, x: f64, y: f64) -> Vec<String> {
    let (mut on, mut i): (Vec<_>, _) = (lines.extract_if(.., |(r, _)| near_line(r, x, y)).collect(), 0);
    while i < on.len() {
        let a = on[i].0;
        on.extend(lines.extract_if(.., |(b, _)| {
            let (across, down) = (b[0].max(a[0]) - (b[0] + b[2]).min(a[0] + a[2]), b[1].max(a[1]) - (b[1] + b[3]).min(a[1] + a[3]));
            let tall = a[3].max(b[3]);
            across < 0.0 && down < 0.7 * tall || down < 0.0 && across < 1.5 * tall
        }));
        i += 1;
    }
    on.into_iter().map(|(_, t)| t).collect()
}
