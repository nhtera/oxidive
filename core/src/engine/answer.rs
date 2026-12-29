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
        role == "AXButton" && (safety::plain_commit(name) && !again::puts_away(name) || crate::pay::books(name) || self.refusal.as_ref().is_some_and(|r| again::same_name(&r.what, name)))
    }

    /// Right before a press that hands something in.
    pub(super) fn hand_in(&mut self, what: &str) {
        let app = self.d.front_app().unwrap_or_default();
        let els = self.d.answer_texts();
        // A page that could not be read has nothing to be told from.
        self.press = self.d.grab().ok().filter(|_| !els.is_empty()).map(|frame| Press { what: what.into(), app, lines: lines_of(&els), frame, told: None });
    }

    pub(super) fn page_answered(&mut self) -> bool {
        self.page_says().is_some()
    }

    /// Right after the press: most pages ask their server first, and answer a
    /// moment later. Shorter than one more look of the planner.
    pub(super) fn await_answer(&mut self) {
        let t = Instant::now();
        while self.press.is_some() && self.page_says().is_none() && t.elapsed() < PATIENCE && !self.ctl.stopped() {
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
        let (red, green) = (of(Tint::Red), of(Tint::Green));
        let told = fresh.iter().filter(|l| l.1 != Some(Tint::Red) && !long(&l.0.1) && again::told_done(&p.what, task, std::iter::once(l.0.1.as_str()))).collect::<Vec<_>>();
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
        if self.press.is_none() || result["ok"] != true && call.name != "wait" {
            return;
        }
        let answer = self.page_says();
        let Some(p) = &mut self.press else { return };
        if answer.is_none() || p.told == answer {
            return;
        }
        p.told = answer.clone();
        let what = p.what.clone();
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
                format!("accepted: the page shows “{words}”")
            }
            Some(Answer::Unclear(words)) => {
                self.refusal = None;
                self.taken = true;
                format!("unclear: since “{what}” was pressed the page shows “{words}”. That is its answer so far: go by what those words say")
            }
            None => return,
        });
    }

    /// Before a tool that acts: what shows from then on is its doing.
    pub(super) fn press_over(&mut self, tool: &str) {
        if !matches!(tool, "wait" | "read_text" | "zoom" | "scroll" | "done" | "ask_user") {
            self.press = None;
        }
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
