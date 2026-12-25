//! Pressing a button that orders, pays, sends or deletes. The planner's word
//! that it is done is not enough: a click can miss, and a page can do
//! nothing. "Done" stands only when the window shows an answer; if it shows
//! none, the user is told so and the button is not pressed a second time,
//! since that could order twice.
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Run, ms};
use crate::again::{self, Said};
use crate::protocol::Outcome;
use crate::safety;
use crate::target::Element;
use crate::vision;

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

/// Tools that change nothing on the screen: what shows after them is still
/// the answer to the press before.
fn only_looks(tool: &str) -> bool {
    matches!(tool, "wait" | "read_text" | "zoom" | "done" | "ask_user")
}

impl Run<'_> {
    /// Whether pressing this commits something: by its names, or a plain
    /// "Confirm" in a task that orders, pays, sends or deletes.
    pub(super) fn commits(&self, names: &[&str]) -> bool {
        names.iter().any(|n| again::commits(n)) || self.task_commits() && names.iter().any(|n| safety::plain_commit(n) && !again::puts_away(n))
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
        Some(Shown { title: self.d.window_title().unwrap_or_default(), windows: self.d.app_windows(app), texts, exact, lines, frame: self.d.grab().ok()?, app: front })
    }

    /// Right before the press, once every card is gone.
    pub(super) fn before_commit(&mut self, what: &str, at: Option<(f64, f64)>, sure: bool, weak: bool) -> Option<Commit> {
        let app = self.d.front_app().unwrap_or_default();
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
        self.second = false;
        let near = |a: Option<(f64, f64)>| matches!((a, at), (Some(a), Some(b)) if (a.0 - b.0).abs() < AROUND && (a.1 - b.1).abs() < AROUND);
        // Also the press before in a list of keys ("return, return").
        if self.commit.as_ref().is_some_and(|c| !c.weak || near(c.at)) {
            self.close_commit();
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
            return self.again(real, said, at, commits);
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
        if only_looks(&call.name) || call.name == "scroll" {
            return;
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
        self.t.open.push(Open { what: what.clone(), deed, at: was_at, app, pages: vec![title], texts, weak: None, acted: true, answered: true, went: false, says: false, busy: false, refused: true, allowed: false, against: None, held: None });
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
        if name.is_empty() && self.d.window_title().is_some_and(|t| again::pay_page(&t)) && self.page_unread() {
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
        let open = Open { what: c.what.clone(), deed, at: c.at, app: c.before.app.clone(), pages: vec![c.before.title.clone()], texts: c.before.texts.clone(), weak: None, acted: false, answered: true, went: false, says: false, busy: false, refused: false, allowed: false, against: None, held: Some(false) };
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
            self.t.open.push(Open { what, deed, at, app, pages: vec![title], texts, weak: None, acted: true, answered: true, went: false, says: false, busy: false, refused: false, allowed: false, against: row.clone(), held: None });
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
        let missed = results.iter().rev().find(|(c, _)| c.args["commits"].as_bool() == Some(true)).filter(|(_, r)| r["ok"] != true).and_then(|(c, r)| {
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
