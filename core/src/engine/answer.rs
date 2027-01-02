//! What the page answered to a press that sends, saves or books: taken,
//! refused, or unclear, in the page's own words. Told by what is new on the
//! page since the press, its colour, and whether the button still stands
//! there. "It changed" alone was once taken for "it worked", with a refusal
//! right above the button.
use super::*;
use crate::again::{self, Line};
use crate::vision::Frame;

/// The colours pages give to bad news, warnings and good news.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tint {
    Red,
    Amber,
    Green,
}

pub(super) struct Press {
    what: String,
    app: String,
    /// The texts before it, and the picture they were in.
    lines: Vec<Line>,
    frame: Frame,
    told: Option<Answer>,
    /// Every text and value of the window before it, sorted.
    all: Vec<String>,
    title: String,
    when: Instant,
    /// The text typed before it: the first button pressed after typing hands
    /// the form in, whatever its name.
    form: Option<String>,
    /// Known by that alone: its answer is read, but not waited for.
    by_form: bool,
    /// The page was scrolled since: a new text may be an old one that came
    /// into view.
    scrolled: bool,
    /// The texts of the window as the planner last looked, after a press that
    /// saves, and whether it was sent back to look at what came later.
    seen: Option<Vec<String>>,
    sent_back: bool,
    /// How often this button was pressed with nothing done in between, and
    /// what the page had answered before this press.
    times: usize,
    said: Vec<String>,
    /// Where it was pressed, in points.
    pub(super) at: Option<(f64, f64)>,
    /// Another press of it was held back once.
    held: bool,
    /// Values that stood there already were put in once more since.
    refilled: bool,
    /// Pressed by Return, which may have taken an entry of a list instead:
    /// only what the page says counts.
    by_key: bool,
}

/// Nothing but Return, once or more.
fn returns_only(call: &FnCall) -> bool {
    call.name == "key" && call.args["combo"].as_str().is_some_and(|c| c.split(',').all(|k| matches!(k.trim().to_lowercase().as_str(), "return" | "enter")))
}

impl Press {
    /// A step that only puts in what stood in a field at the press already, or
    /// goes to a field to type.
    fn puts_in_the_same(&self, call: &FnCall) -> bool {
        let stood = |v: &Value| v.as_str().is_some_and(|v| !v.trim().is_empty() && self.all.iter().any(|t| t.rsplit('\u{1f}').next() == Some(v) || t.split('\u{1f}').nth(1) == Some(v)));
        match call.name.as_str() {
            "click" => call.args["for_typing"] == true,
            "type_text" => call.args["replace"] == true && call.args["text"].as_str().is_some_and(|t| stood(&json!(t.trim_end_matches('\n')))),
            "fill_form" => call.args["fields"].as_array().is_some_and(|f| !f.is_empty() && f.iter().all(|f| {
                // The field of that name held it, where it can be told.
                let label = f["label"].as_str().unwrap_or_default();
                let held: Vec<&str> = self.all.iter().filter_map(|t| { let mut w = t.splitn(3, '\u{1f}'); w.next(); Some((w.next()?, w.next()?)) }).filter(|(n, v)| !v.is_empty() && again::same_name(n, label)).map(|(_, v)| v).collect();
                if held.is_empty() { stood(&f["value"]) } else { held.iter().all(|h| Some(*h) == f["value"].as_str()) }
            })),
            _ => false,
        }
    }
}

/// The last press the page refused, until a later one is taken.
pub(super) struct Refusal {
    what: String,
    words: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Answer {
    Taken(String),
    Refused(String),
    Unclear(String),
}

/// How far around a text its colour is looked for: the red border of the
/// field over it.
const BORDER: f64 = 10.0;

const PATIENCE: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 1000 });

/// How long a page may take to show anything after a press that saves, before
/// the user is told that it has not confirmed it.
const SAVING: Duration = Duration::from_millis(if cfg!(test) { 900 } else { 8000 });

/// A number that differs is an answer when it stays: a clock goes on.
const TICK: Duration = Duration::from_millis(if cfg!(test) { 120 } else { 1100 });

fn often(times: usize) -> String {
    match times {
        1 => "once".into(),
        2 => "twice".into(),
        n => format!("{n} times"),
    }
}

/// "Saving…", "Đang lưu": the page is at it, which is no answer yet.
fn at_work(t: &str) -> bool {
    let low = t.trim().to_lowercase();
    let first = low.split(|c: char| !c.is_alphanumeric()).next().unwrap_or("");
    again::busy(t) || low.split_whitespace().count() <= 5 && (matches!(first, "saving" | "updating" | "submitting" | "applying" | "loading" | "working") || low.starts_with("đang "))
}

fn all_of(els: &[Element]) -> Vec<String> {
    let mut v: Vec<String> = els.iter().map(|e| format!("{}\u{1f}{}\u{1f}{}", e.role, e.name, e.value)).collect();
    v.sort();
    v
}

/// The same without what changes by itself, sorted.
fn plainly(texts: &[String]) -> Vec<String> {
    let mut v: Vec<String> = texts.iter().map(|t| still(t).to_string()).collect();
    v.sort();
    v
}

fn lines_of(els: &[Element]) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for e in els.iter().filter(|e| matches!(e.role.as_str(), "AXStaticText" | "AXHeading" | "AXCell") && e.h <= if e.role == "AXStaticText" { 240.0 } else { 80.0 }) {
        let text = if e.name.trim().is_empty() { &e.value } else { &e.name };
        let twice = out.iter().any(|(r, t)| t == text && (r[0] - e.x).abs() < 40.0 && (r[1] - e.y).abs() < 20.0);
        if !text.trim().is_empty() && !twice {
            out.push(([e.x, e.y, e.w, e.h], text.clone()));
        }
    }
    out
}

/// Without digits: a clock that goes on is no answer.
fn still(t: &str) -> String {
    t.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// The share of each colour in a part of a picture: strong, and pale (the
/// ground of a notice).
fn colours(f: &Frame, r: (usize, usize, usize, usize)) -> [(f64, f64); 3] {
    let mut n = [(0usize, 0usize); 3];
    let mut all = 0usize;
    for y in (r.1..(r.1 + r.3).min(f.h)).step_by(2) {
        for x in r.0..(r.0 + r.2).min(f.w) {
            let p = &f.data[(y * f.w + x) * 4..];
            let (a, g, b) = (p[if f.bgra { 2 } else { 0 }] as i32, p[1] as i32, p[if f.bgra { 0 } else { 2 }] as i32);
            all += 1;
            let (hi, lo) = (a.max(g).max(b), a.min(g).min(b));
            let d = hi - lo;
            if d < 10 {
                continue;
            }
            // The place on the colour wheel, in sixths of 60.
            let hue = if hi == a { (g - b) * 60 / d } else if hi == g { 120 + (b - a) * 60 / d } else { 240 + (a - g) * 60 / d };
            let k = match hue {
                -25..=16 => 0,
                26..=62 => 1,
                85..=170 => 2,
                _ => continue,
            };
            if d >= 70 {
                n[k].0 += 1;
            } else {
                n[k].1 += 1;
            }
        }
    }
    n.map(|(s, p)| (s as f64 / all.max(1) as f64, p as f64 / all.max(1) as f64))
}

fn tint(before: &Frame, now: &Frame, r: [f64; 4], scale: f64, border: f64) -> Option<Tint> {
    let at = |v: f64| (v.max(0.0) * scale) as usize;
    let part = (at(r[0] - border), at(r[1] - border), at(r[2] + 2.0 * border), at(r[3] + 2.0 * border));
    let (was, is) = (colours(before, part), colours(now, part));
    // A red button near it was red before, too.
    let more = |k: usize| (is[k].0 - was[k].0 >= 0.015 || is[k].1 - was[k].1 >= 0.4).then_some((is[k].0 - was[k].0) * 4.0 + is[k].1 - was[k].1);
    let best = (0..3).filter_map(|k| Some((k, more(k)?))).max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some([Tint::Red, Tint::Amber, Tint::Green][best.0])
}

/// More than a line: judged and told by the sentence.
fn long(t: &str) -> bool {
    t.chars().count() > 80
}

/// What is told of a text: all of a short one, of a longer one its first
/// sentence, or the one that says no.
fn told(what: &str, t: &str, no: bool) -> String {
    if !long(t) {
        return t.trim().into();
    }
    let all = again::sentences(t);
    let first = all.first().copied().unwrap_or(t);
    let bad = all.iter().find(|s| again::undone(what, s)).or_else(|| all.iter().find(|s| again::says_not(s)));
    match bad {
        Some(b) if no || *b == first => b.to_string(),
        Some(b) => format!("{first} … {b}"),
        None => first.into(),
    }
}

fn quote(what: &str, lines: &[&(Line, Option<Tint>)], no: bool) -> String {
    let mut lines = lines.to_vec();
    lines.sort_by_key(|l| long(&l.0.1));
    lines.iter().take(3).map(|l| told(what, &l.0.1, no)).collect::<Vec<_>>().join(" | ").chars().take(240).collect()
}

impl Run<'_> {
    /// Whether a button only saves or sends off a form, by its plain name.
    pub(super) fn hands_in(&self, name: &str, role: &str) -> bool {
        role == "AXButton" && (safety::plain_commit(name) && !again::puts_away(name) || keeps(name) || crate::pay::books(name) || self.refusal.as_ref().is_some_and(|r| again::same_name(&r.what, name)))
    }

    /// Right before a press that hands something in.
    pub(super) fn hand_in(&mut self, what: &str) {
        let app = self.d.front_app().unwrap_or_default();
        let els = self.d.answer_texts();
        let all = all_of(&els);
        // The same button once more: what the page said to the press before
        // still counts while it stands there.
        self.changed_since_saved();
        let old = self.saved.take().filter(|p| again::same_name(&p.what, what));
        let times = 1 + old.as_ref().filter(|p| !p.by_key).map_or(0, |p| p.times);
        let said = old.filter(|p| !matches!(p.told, Some(Answer::Refused(_)))).map_or_else(Vec::new, |p| plainly(&all).into_iter().filter(|t| !plainly(&p.all).contains(t)).chain(p.said).collect());
        // A page that could not be read has nothing to be told from.
        self.press = self.d.grab().ok().filter(|_| !els.is_empty()).map(|frame| Press { what: what.into(), app, lines: lines_of(&els), frame, told: None, all, title: self.d.window_title().unwrap_or_default(), when: Instant::now(), form: self.form_text.take(), by_form: false, scrolled: false, seen: None, sent_back: false, times, said, at: None, held: false, refilled: false, by_key: false });
        self.handed = None;
    }

    /// The first button pressed after a text was typed, when its name says
    /// nothing of handing in ("Join the list", "Ghi tên").
    pub(super) fn hand_in_the_form(&mut self, what: &str, role: &str) {
        if role == "AXButton" && self.form_text.is_some() {
            self.hand_in(what);
            if let Some(p) = &mut self.press {
                p.by_form = true;
            }
        }
    }

    /// Whether the window still holds the form as it was handed in.
    fn form_stands(&mut self, text: &str) -> bool {
        self.d.window_elements().iter().any(|e| crate::target::editable(e) && e.value.contains(text))
    }

    /// The same button again, with the same form still there, by a planner
    /// that was not told what the page answered: the answer may stand below
    /// the edge, or it went to a connection that was lost. Said once.
    pub(super) fn handed_twice(&mut self, name: &str, role: &str) -> Option<Value> {
        let p = self.handed.take()?;
        if !again::same_name(&p.what, name) {
            if role != "AXButton" {
                self.handed = Some(p);
            }
            return None;
        }
        if self.form_text.is_some() || p.told.is_some() || !self.form_stands(p.form.as_deref()?) {
            return None;
        }
        let what = &p.what;
        let shows = match self.read_answer(&p) {
            Some(Answer::Refused(_)) => return None,
            Some(Answer::Taken(w) | Answer::Unclear(w)) => format!("since then the page shows “{w}”, perhaps further down than the picture goes. If that says it went through, it is done"),
            // Nothing at all for that long: the press was lost, or its answer
            // stands where a browser gives no texts, below the edge.
            None if p.when.elapsed() >= SAVING && p.scrolled => return None,
            None if p.when.elapsed() >= SAVING => "nothing new is in view: its answer may stand further down, so scroll there and look first".into(),
            None => "the page has shown nothing new yet: wait and look first".into(),
        };
        Some(json!({"ok": false, "error": format!("not pressed again: “{what}” was pressed already with this same form, and {shows}. Press it again only if the page says that it did not go through, or if the request needs it more than once")}))
    }

    /// The planner is a new one: it was told nothing yet.
    pub(super) fn answers_untold(&mut self) {
        for p in [&mut self.press, &mut self.handed, &mut self.saved].into_iter().flatten() {
            p.told = None;
        }
    }

    pub(super) fn page_answered(&mut self) -> bool {
        self.page_says().is_some()
    }

    /// Right after the press: most pages ask their server first, and answer a
    /// moment later. Shorter than one more look of the planner.
    pub(super) fn await_answer(&mut self) {
        let t = Instant::now();
        while self.press.as_ref().is_some_and(|p| !p.by_form) && self.page_says().is_none() && t.elapsed() < PATIENCE && !self.ctl.stopped() {
            std::thread::sleep(PATIENCE / 10);
        }
        self.t.settle += ms(t.elapsed());
    }

    /// A plain yes or no of the page to the last press that the planner has
    /// not been told yet.
    pub(super) fn news_of_press(&mut self) -> Option<String> {
        let now = self.page_says()?;
        if self.press.as_ref()?.told.as_ref() == Some(&now) {
            return None;
        }
        match now {
            Answer::Taken(w) | Answer::Refused(w) => Some(w),
            Answer::Unclear(_) => None,
        }
    }

    fn page_says(&mut self) -> Option<Answer> {
        let p = self.press.take()?;
        let r = self.read_answer(&p);
        self.press = Some(p);
        r
    }

    fn read_answer(&mut self, p: &Press) -> Option<Answer> {
        if self.private().is_some() || self.d.front_app().as_deref() != Some(&p.app) {
            return None;
        }
        let els = self.d.answer_texts();
        let now = lines_of(&els);
        let count = |v: &[Line], t: &str| v.iter().filter(|l| still(&l.1) == still(t)).count();
        let picture = self.d.grab().ok()?;
        let fresh: Vec<(Line, Option<Tint>)> = now.iter().filter(|l| l.1.chars().any(char::is_alphabetic) && count(&now, &l.1) > count(&p.lines, &l.1) && !safety::injection_text(&l.1)).map(|l| (l.clone(), tint(&p.frame, &picture, l.0, self.scale, if long(&l.1) { 0.0 } else { BORDER }))).collect();
        if fresh.is_empty() {
            return None;
        }
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        let stays = els.iter().any(|e| e.role == "AXButton" && again::same_name(&e.name, &p.what));
        let of = |t: Tint| fresh.iter().filter(|l| l.1 == Some(t)).collect::<Vec<_>>();
        // Words that say no by themselves, in no colour of their own.
        let says_no = |t: &str| {
            if long(t) {
                return again::sentences(t).iter().any(|s| again::undone(&p.what, s));
            }
            again::said(t) == Some(again::Said::Failed) || again::try_again(t) || again::says_not(t) && !t.contains('?') && t.split_whitespace().count() > 2
        };
        let no: Vec<_> = fresh.iter().filter(|l| l.1.is_none() && says_no(&l.0.1)).collect();
        // "Cancel" in red on a button that came with the order is no answer.
        let button = |t: &str| els.iter().any(|e| matches!(e.role.as_str(), "AXButton" | "AXLink") && again::same_name(&e.name, t));
        let of = |t: Tint| of(t).into_iter().filter(|l| t != Tint::Red || !button(&l.0.1)).collect::<Vec<_>>();
        let (red, green) = (of(Tint::Red), of(Tint::Green));
        let told = fresh.iter().filter(|l| l.1 != Some(Tint::Red) && !long(&l.0.1) && (again::told_done(&p.what, task, std::iter::once(l.0.1.as_str())) || keeps(&p.what) && again::kept(&p.what, task, &l.0.1))).collect::<Vec<_>>();
        let good = if told.is_empty() { green } else { told };
        let sure_no = |l: &&(Line, Option<Tint>)| again::sentences(&l.0.1).iter().any(|s| again::said(s) == Some(again::Said::Failed) || again::says_not(s));
        let quote = |lines: &[&(Line, Option<Tint>)], no: bool| quote(&p.what, lines, no);
        Some(match (good.is_empty(), red.is_empty(), no.is_empty()) {
            // The form is still there with red on it, or it is gone and the
            // page says no.
            (true, false, _) if stays || red.iter().any(sure_no) => Answer::Refused(quote(&red, true)),
            (true, true, false) if stays || no.iter().any(|l| again::said(&l.0.1).is_some() || long(&l.0.1)) => Answer::Refused(quote(&no, true)),
            (false, true, true) => Answer::Taken(quote(&good, false)),
            _ => {
                let mut all: Vec<_> = fresh.iter().collect();
                all.sort_by_key(|l| l.1.is_none());
                Answer::Unclear(quote(&all, false))
            }
        })
    }

    /// After a tool: what the page answered to the last such press, once it
    /// is there, and once more when it changed.
    pub(super) fn page_answer(&mut self, call: &FnCall, result: &mut Value) {
        if result["ok"] == true {
            let typed = match call.name.as_str() {
                "type_text" => call.args["text"].as_str(),
                "fill_form" => call.args["fields"].as_array().and_then(|f| f.iter().rev().find_map(|f| f["value"].as_str())),
                _ => None,
            };
            // The same text once more is the same form.
            let old = [&self.press, &self.handed].into_iter().flatten().find_map(|p| p.form.as_deref());
            if let Some(t) = typed.map(str::trim).filter(|t| !t.is_empty() && old != Some(*t)) {
                self.form_text = Some(t.into());
            }
        }
        if call.name == "scroll" {
            [&mut self.press, &mut self.handed, &mut self.saved].into_iter().flatten().for_each(|p| p.scrolled = true);
        }
        // Another page or part of a form is there: no answer to tell. A form
        // that was scrolled out of view may be missing for that alone.
        if let Some(form) = self.press.as_ref().filter(|p| p.by_form && !p.scrolled).and_then(|p| p.form.clone())
            && !self.form_stands(&form)
        {
            return;
        }
        if self.press.is_none() || result["ok"] != true && call.name != "wait" {
            return;
        }
        let answer = self.page_says();
        let Some(p) = &mut self.press else { return };
        if answer.is_none() || p.told == answer {
            return;
        }
        p.told = answer.clone();
        let (what, scrolled) = (p.what.clone(), p.scrolled);
        let sent = p.form.as_deref().map(str::to_lowercase).filter(|f| f.chars().count() >= 3);
        if let Some(Answer::Taken(w) | Answer::Unclear(w)) = &answer {
            let task = if self.cfg.spoken { self.heard.clone() } else { self.cfg.task.clone() };
            let sure = !scrolled || w.split(" | ").any(|t| sent.as_ref().is_some_and(|f| t.to_lowercase().contains(f)) || again::told_done(&what, &task, std::iter::once(t)));
            self.answer_came(&what, w, sure);
        }
        if let Some(Answer::Taken(w) | Answer::Refused(w) | Answer::Unclear(w)) = &answer {
            self.answers.push_str(&format!(" {w} "));
        }
        result["page_answer"] = json!(match answer {
            Some(Answer::Refused(words)) => {
                let t = format!("refused: since “{what}” was pressed the page shows “{words}”. That press did not do it: correct what the page names, go another way, or say in the summary that it was refused{}", Self::refused_for_older(&words));
                if super::reask::older(&words) {
                    self.older_told = true;
                    self.older_button = Some(what.clone());
                }
                self.refusal = Some(Refusal { what, words });
                t
            }
            Some(Answer::Taken(words)) => {
                self.refusal = None;
                self.taken = true;
                self.t.yes.extend(words.split(" | ").map(str::to_string));
                format!("accepted: the page shows “{words}”")
            }
            Some(Answer::Unclear(words)) => {
                self.refusal = None;
                self.taken = true;
                format!("unclear: since “{what}” was pressed the page shows “{words}”. That is its answer so far: go by what those words say{}", if scrolled { ". Some of it may have stood there before, out of view" } else { "" })
            }
            None => return,
        });
    }

    /// Before a tool that acts: what shows from then on is its doing.
    pub(super) fn press_over(&mut self, call: &FnCall) {
        let tool = call.name.as_str();
        let label = call.args["label"].as_str().unwrap_or_default();
        if self.press.as_ref().or(self.saved.as_ref()).is_some_and(|p| keeps(&p.what) && (p.puts_in_the_same(call) || p.refilled && (tool == "click" && again::same_name(&p.what, label) || returns_only(call)))) {
            self.saved = self.press.take().or(self.saved.take());
            if let Some(p) = &mut self.saved {
                p.refilled = true;
            }
            return;
        }
        // A click may be the same button again: `saves_twice` and
        // `saved_twice` decide.
        let clicks = matches!(tool, "click" | "web_click") || returns_only(call);
        let again = (tool == "click" || returns_only(call)) && self.unsaved.is_some();
        if clicks && !again {
            self.saved = self.press.take_if(|p| keeps(&p.what));
        } else if !clicks && !matches!(tool, "wait" | "watch_lights" | "read_text" | "zoom" | "scroll" | "done" | "ask_user") {
            self.saved = None;
        }
        if tool == "click" && !again && self.press.as_ref().is_some_and(|p| p.form.is_some()) {
            self.handed = self.press.take();
        }
        if !again && !matches!(tool, "wait" | "watch_lights" | "read_text" | "zoom" | "scroll" | "done" | "ask_user") {
            self.press = None;
        }
    }

    /// After values were put in once more: whether all that stood there at the
    /// press still does. If not, something was changed since.
    fn changed_since_saved(&mut self) {
        if self.saved.as_ref().is_some_and(|p| p.refilled) {
            let now = all_of(&self.d.answer_texts());
            // A clock may go on; a value may not change.
            let clock = |t: &str| t.ends_with('\u{1f}') && still(t) != t;
            self.saved = self.saved.take_if(|p| p.all.iter().all(|t| clock(t) || now.contains(t)));
        }
    }

    /// Whether anything of the window differs from what it was before the
    /// press. "Saving…" is not an answer yet. `None`: it cannot be told here.
    fn moved_since(&mut self, p: &Press) -> Option<bool> {
        if self.private().is_some() {
            return None;
        }
        if self.d.front_app().as_deref() != Some(&p.app) || self.d.window_title().unwrap_or_default() != p.title {
            return Some(true);
        }
        let els = self.d.answer_texts();
        if els.is_empty() {
            return None;
        }
        let now = all_of(&els);
        if els.iter().any(|e| at_work(&e.name) && !p.all.iter().any(|t| t.split('\u{1f}').any(|w| w == e.name))) {
            return Some(false);
        }
        if plainly(&now) != plainly(&p.all) {
            return Some(true);
        }
        if now == p.all {
            return Some(false);
        }
        // Only numbers differ.
        std::thread::sleep(TICK);
        Some(all_of(&self.d.answer_texts()) == now)
    }

    /// Right before a picture for the planner: what the page reads by then,
    /// after a press that saves.
    pub(super) fn saw_the_page(&mut self) {
        if self.private().is_some() || !self.press.as_ref().is_some_and(|p| keeps(&p.what) && !p.sent_back) {
            return;
        }
        let texts = plainly(&all_of(&self.d.answer_texts()));
        if let Some(p) = &mut self.press {
            p.seen = Some(texts);
        }
    }

    /// Something came on the page since the planner looked, told once.
    fn came_unseen(&mut self, p: &mut Press) -> bool {
        let Some(seen) = p.seen.as_ref().filter(|_| !p.sent_back && self.d.front_app().as_deref() == Some(&p.app)) else { return false };
        let els = self.d.answer_texts();
        p.sent_back = !els.is_empty() && plainly(&all_of(&els)).iter().any(|t| !seen.contains(t));
        p.sent_back
    }

    /// "Done" right after a press that saves: the page shows something since,
    /// or it gets a moment to. What comes only now is looked at once more. If
    /// nothing comes, the planner hears it once, and then the user does.
    pub(super) fn not_kept_yet(&mut self, summary: &str, entry: &mut Value) -> Option<Next> {
        // One that orders, pays or sends has its own wait.
        if self.commit.as_ref().is_some_and(|c| c.last_and_strict()) {
            return None;
        }
        if self.press.is_none() {
            self.changed_since_saved();
            self.press = self.saved.take_if(|p| p.refilled);
        }
        let mut p = self.press.take_if(|p| keeps(&p.what) && !p.by_key)?;
        let (what, t) = (p.what.clone(), Instant::now());
        let mut moved = self.moved_since(&p);
        // It was pressed again, and its answer to the first press stands there.
        if moved == Some(false) && !p.said.is_empty() {
            let now = plainly(&all_of(&self.d.answer_texts()));
            if p.said.iter().all(|t| now.contains(t)) {
                self.press = Some(p);
                return None;
            }
        }
        let at_once = moved != Some(false);
        while moved == Some(false) && p.when.elapsed() < SAVING && !self.ctl.stopped() {
            std::thread::sleep(SAVING / 30);
            moved = self.moved_since(&p);
        }
        self.t.settle += ms(t.elapsed());
        let times = p.times;
        let at_once = at_once && !(moved == Some(true) && self.came_unseen(&mut p));
        self.press = Some(p);
        if at_once || self.ctl.stopped() {
            return None;
        }
        entry["waited_for_the_save"] = json!({"button": what, "came": moved != Some(false)});
        if moved != Some(false) {
            self.unsaved = None;
            return Some(Next::Failed(json!({"ok": false, "error": format!("not yet: the page has only now changed after “{what}” was pressed. Look at what it shows, then call done and say that. Do not press “{what}” again, unless the page names a fault and you have corrected it.")})));
        }
        if !self.unsaved.replace(what.clone()).is_some_and(|w| w == what) {
            return Some(Next::Failed(json!({"ok": false, "error": format!("not confirmed: “{what}” was pressed {}, and since then the page has shown nothing that says it took it. Do not press it again. Look at the page. If it still shows nothing, call done and say that you pressed “{what}” and that the page has not confirmed it yet; do not say that it was saved.", often(times))})));
        }
        if again::says_not(summary) {
            return None;
        }
        let doubt = self.tell(&format!("Tôi đã bấm “{what}” {} lần, nhưng trang chưa xác nhận là đã nhận.", if times == 1 { "một".to_string() } else { times.to_string() }), &format!("I pressed “{what}” {}, but the page has not confirmed it yet.", often(times)));
        Some(Next::Done(format!("{} {doubt}", summary.trim_end())))
    }

    /// A second press of a button that saves, with nothing done in between
    /// and no answer of the page to the first one.
    pub(super) fn saves_twice(&mut self, name: &str) -> Option<Value> {
        let what = self.unsaved.clone()?;
        let p = self.press.take();
        let answered = p.as_ref().is_none_or(|p| self.moved_since(p) != Some(false));
        if answered || !again::same_name(&what, name) {
            self.unsaved = None;
            self.saved = p;
            return None;
        }
        self.press = p;
        Some(json!({"ok": false, "error": format!("not pressed: “{what}” was pressed already, nothing was changed since, and the page has not answered. Call done and say that you pressed it and that the page has not confirmed it yet, or correct what the page names first")}))
    }

    /// A second press of a button that saves, with nothing done in between,
    /// that the page answered: held back, unless the user wants it more than
    /// once, the page says that the first one failed, or this is another
    /// button of that name, as in a window that came up. Words that may mean
    /// anything hold it back once.
    pub(super) fn saved_twice(&mut self, name: &str, at: Option<(f64, f64)>) -> Option<Value> {
        self.changed_since_saved();
        let mut p = self.saved.take_if(|p| keeps(&p.what) && again::same_name(&p.what, name))?;
        let what = p.what.clone();
        let asked = again::asks_again(if self.cfg.spoken { &self.heard } else { &self.cfg.task });
        let buttons = |v: &[String]| v.iter().filter(|t| t.split('\u{1f}').any(|w| again::same_name(w, &what))).count();
        let now = all_of(&self.d.answer_texts());
        // One of several rows that each have their own.
        let other = buttons(&now) > 1 && matches!((p.at, at), (Some(a), Some(b)) if (a.0 - b.0).abs() > 12.0 || (a.1 - b.1).abs() > 12.0);
        let answer = if asked || other || buttons(&now) > buttons(&p.all) { None } else { Some(self.read_answer(&p).or(p.told.clone())) };
        let why = match answer {
            None | Some(Some(Answer::Refused(_))) => None,
            Some(Some(Answer::Taken(w))) => Some(format!("“{what}” went through already: the page shows “{w}”, and nothing was changed since. Pressing now would do it twice. Call done and say what the page shows")),
            _ if p.by_key => None,
            Some(Some(Answer::Unclear(w))) if !p.held => Some(format!("not pressed again: “{what}” was pressed already, nothing was changed since, and the page shows “{w}”. If that says it went through, it is done. Press it again only if the page says that it did not go through or asks for it")),
            Some(None) if p.when.elapsed() < SAVING => Some(format!("not pressed again: “{what}” was pressed already, nothing was changed since, and the page has shown nothing new yet. Wait and look first")),
            _ => None,
        };
        p.held |= why.is_some();
        self.saved = Some(p);
        why.map(|w| json!({"ok": false, "error": w}))
    }

    /// Return in a field stands for the button that saves its form: held back
    /// as a second press of that button is, and remembered as one.
    pub(super) fn saves_by_return(&mut self, button: Option<&Element>, press: bool) -> Option<Value> {
        let b = button.cloned().into_iter().chain(self.d.return_buttons()).find(|b| b.role == "AXButton" && keeps(&b.name))?;
        if let Some(back) = self.saves_twice(&b.name).or_else(|| self.saved_twice(&b.name, Some(b.center()))) {
            return Some(back);
        }
        if press {
            // The text stays what was typed: a button named otherwise may
            // still hand it in.
            let text = self.form_text.clone();
            self.hand_in(&b.name);
            self.form_text = text;
            if let Some(p) = &mut self.press {
                (p.at, p.form, p.by_key) = (Some(b.center()), None, true);
            }
        }
        None
    }

    /// "Done" with a refusal as the last answer: another look, once. If the
    /// refusal still stands there after that, the user is told of it.
    pub(super) fn refused_at_last(&mut self, summary: &str, entry: &mut Value) -> Option<Next> {
        // It may have come only now.
        self.page_answer(&FnCall { id: String::new(), name: "wait".into(), args: json!({}) }, &mut json!({"ok": true}));
        let Refusal { what, words } = self.refusal.as_ref()?;
        if again::says_not(summary) || again::tells_refusal(summary) {
            return None;
        }
        entry["page_refused"] = json!(words);
        if !std::mem::replace(&mut self.refusal_told, true) {
            return Some(Next::Failed(json!({"ok": false, "error": format!("not done: the last press was refused. After “{what}” the page showed “{words}”, and no press since was taken. Do what is still missing, or call done again and say plainly that the page refused it. If it was done another way since, say how the screen shows that.")})));
        }
        let first = words.split(" | ").next().unwrap_or("").to_string();
        let stands = !first.is_empty() && self.d.answer_texts().iter().any(|e| e.name.contains(&first) || e.value.contains(&first));
        stands.then(|| {
            let text = self.tell(&format!("Tôi đã bấm “{what}” nhưng trang từ chối: “{words}”. Việc chưa xong, bạn xem giúp."), &format!("I pressed “{what}”, but the page refused it: “{words}”. The task is not finished. Please check it."));
            Next::End(Outcome::NeedsYou, text)
        })
    }
}
