//! Pressing a button that orders, pays, sends or deletes. The planner's word
//! that it is done is not enough: a click can miss, and a page can do
//! nothing. "Done" stands only when the window shows an answer; if it shows
//! none, the user is told so and the button is not pressed a second time,
//! since that could order twice.
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Run, ms};
use crate::protocol::Outcome;
use crate::safety;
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
    /// Names and values without their digits: a clock or a countdown is no
    /// answer.
    texts: BTreeSet<String>,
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
    before: Shown,
    /// Parts of the screen that moved by themselves before the press.
    moving: Vec<bool>,
    when: Instant,
    answered: Option<bool>,
    by: Option<String>,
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
        names.iter().any(|n| safety::commits(n)) || self.task_commits() && names.iter().any(|n| safety::plain_commit(n))
    }

    /// Whether the task itself orders, pays, sends or deletes.
    pub(super) fn task_commits(&self) -> bool {
        safety::commits(&self.cfg.task) || crate::pay::orders(&self.cfg.task)
    }

    fn shown_now(&mut self, app: &str) -> Option<Shown> {
        let plain = |t: &str| t.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
        let front = self.d.front_app().unwrap_or_default();
        let texts = if front == app { self.d.window_texts().iter().map(|e| format!("{}|{}|{}", e.role, plain(&e.name), plain(&e.value))).collect() } else { BTreeSet::new() };
        Some(Shown { title: self.d.window_title().unwrap_or_default(), windows: self.d.app_windows(app), texts, frame: self.d.grab().ok()?, app: front })
    }

    /// Right before the press, once every card is gone.
    pub(super) fn before_commit(&mut self, what: &str, at: Option<(f64, f64)>, sure: bool, weak: bool) -> Option<Commit> {
        let app = self.d.front_app().unwrap_or_default();
        let first = self.d.grab().ok()?;
        let before = self.shown_now(&app)?;
        let moving = vision::changed_tiles(&first, &before.frame);
        Some(Commit { what: what.into(), at, sure, weak, acted_since: false, before, moving, when: Instant::now(), answered: None, by: None })
    }

    /// Right after the press. The planner reads what is known so far.
    pub(super) fn after_commit(&mut self, c: Option<Commit>, result: &mut Value) {
        let Some(mut c) = c else { return };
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
        let Some(c) = &self.commit else { return };
        if let Some(seen) = c.answered {
            self.t.unread |= seen && !c.sure;
            return;
        }
        let until = c.when + PATIENCE;
        let t = Instant::now();
        let mut seen = self.commit_shows();
        while !seen && Instant::now() < until && !self.ctl.stopped() {
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 30 } else { 200 }));
            seen = self.commit_shows();
        }
        self.t.settle += ms(t.elapsed());
        if let Some(c) = &mut self.commit {
            c.answered = Some(seen);
            if !seen && self.t.unsure.is_none() {
                self.t.unsure = Some(c.what.clone());
            }
            self.t.unread |= seen && !c.sure;
        }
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
        match &mut self.commit {
            Some(c) if c.weak => c.acted_since = true,
            _ => self.close_commit(),
        }
    }

    /// A press that would repeat one nothing has answered. `commits`: what
    /// is pressed now commits something, whatever its name.
    pub(super) fn repeats_commit(&mut self, at: Option<(f64, f64)>, commits: bool) -> bool {
        let near = self.commit.as_ref().is_some_and(|c| matches!((c.at, at), (Some(a), Some(b)) if (a.0 - b.0).abs() < AROUND && (a.1 - b.1).abs() < AROUND));
        if near {
            self.close_commit();
        }
        self.t.unsure.is_some() && (commits || near)
    }

    pub(super) fn not_again(&self) -> Value {
        json!({"ok": false, "error": format!("not pressed: “{}” was pressed before and nothing on the screen showed an answer, so pressing now could order, pay, send or delete twice. Only the user decides that. Call done and say that you pressed it but saw no change", self.t.unsure.as_deref().unwrap_or(""))})
    }

    /// The end of the run, however it ended.
    pub(super) fn end_commit(&mut self, outcome: Outcome, summary: String) -> (Outcome, String) {
        if outcome != Outcome::Stopped && !self.commit.as_ref().is_some_and(|c| c.acted_since) {
            self.close_commit();
        }
        if let (Some(what), false) = (&self.t.unsure, outcome == Outcome::Stopped) {
            return (
                Outcome::NeedsYou,
                self.tell(&format!("Tôi đã bấm “{what}” nhưng không thấy trang thay đổi, bạn kiểm tra giúp. Tôi không bấm lại."), &format!("I pressed “{what}” but did not see the page change. Please check it; I did not press again.")),
            );
        }
        if self.t.unread && outcome == Outcome::Done {
            let more = self.tell("Tôi không đọc được tên nút đã bấm, chỉ thấy trang thay đổi, bạn xem lại giúp.", "I could not read the name of the button I pressed, only see the page change. Please check it.");
            return (outcome, format!("{} {more}", summary.trim_end()));
        }
        (outcome, summary)
    }
}
