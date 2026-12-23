//! Voice navigation (see `crate::nav`): one screen down, on and on until
//! told to stop, slides, parts of a page and words on it, all without the
//! planner. Whatever is not sure is handed to the planner instead.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::json;

use super::{Control, Next, Run, is_browser, ms, run_undo};
use crate::chrome;
use crate::desktop::{Area, Wheel};
use crate::live::FnCall;
use crate::nav::{self, Edge, Nav, Slide, Steer};
use crate::page_nav;
use crate::protocol::{Event, Mode, Outcome, State};
use crate::safety;
use crate::vision;

/// The last navigation, in which app and when: what "nữa" and "next match"
/// go on with.
static LAST: Mutex<Option<(Instant, String, Nav)>> = Mutex::new(None);
/// How long after a navigation "nữa" still means that one.
const AGAIN: Duration = Duration::from_secs(30);
/// How long the words of the last find stay good for "next match".
const FIND_FOR: Duration = Duration::from_secs(600);
static FOUND: Mutex<Option<(Instant, String, String)>> = Mutex::new(None);

#[cfg(test)]
pub(super) fn forget() {
    *LAST.lock().unwrap() = None;
    *FOUND.lock().unwrap() = None;
}

/// Steady scroll speeds, in points a second. 160 is about four lines of
/// body text a second: slow enough to skim, fast enough to feel moving.
const SPEEDS: [i32; 6] = [60, 100, 160, 260, 420, 680];
const USUAL: usize = 2;
/// From standing still to full speed.
const RAMP: f64 = 0.15;
const TICK: Duration = Duration::from_millis(8);
/// A scroll nobody stops ends here.
const CAP: Duration = Duration::from_secs(600);
/// One screen: this much of what is visible, so some lines stay for reading on.
const SCREEN: f64 = 0.8;
const LITTLE: f64 = 0.27;

/// What the user is saying while the page scrolls.
#[derive(Default)]
pub(super) struct Talk {
    pub since: Option<Instant>,
    pub hands_free: bool,
    pub words: String,
    pub words_at: Option<Instant>,
    /// The same speech as the English recognizer hears it.
    pub also: Option<(String, bool)>,
    /// When the speech ended, its words, and whether another transcript comes.
    pub ended: Option<(Instant, String, bool)>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Do {
    /// Keep still: these may be words that steer.
    Hold,
    /// Scroll on while they speak.
    Run,
    /// Nothing for the scroll was said: on as before.
    Resume,
    Steer(Steer),
    /// The words are a request of their own.
    Leave(String),
}

/// Hands-free speech holds the page this long when no words came yet.
const NO_WORDS: Duration = Duration::from_millis(1200);
/// Words count as finished when none came after them for this long. Shorter
/// and "dừng chân ở Huế" would stop at "dừng".
const SETTLED: Duration = Duration::from_millis(300);
const LONGEST: Duration = Duration::from_millis(2500);
/// How long a second transcript may take before the first one decides.
const LATE: Duration = Duration::from_secs(4);

impl Talk {
    /// The words of the turn: its last ones, or what was heard on the way.
    fn said(&self) -> &str {
        match &self.ended {
            Some((_, text, _)) if !text.trim().is_empty() => text,
            _ => &self.words,
        }
    }
    /// The page stops the moment speech starts; this says what then. With
    /// the talk key held it waits for the words. Hands-free, where a presenter
    /// may simply go on talking, it waits only while the words can still be
    /// for it.
    pub fn decide(&self, now: Instant) -> Do {
        let Some(since) = self.since else { return Do::Run };
        if let Some((at, _, more)) = &self.ended {
            let said = self.said();
            if let Some(s) = nav::steer(said) {
                return Do::Steer(s);
            }
            // "Stop", "faster" said in English in another language's turn.
            if let Some((also, done)) = self.also.as_ref().filter(|_| short(said)) {
                if let Some(s) = nav::steer(also) {
                    return Do::Steer(s);
                }
                if !done && now.duration_since(*at) < ALSO {
                    return Do::Hold;
                }
            }
            return match (self.hands_free, *more && now.duration_since(*at) < LATE) {
                (true, true) => Do::Run,
                (true, false) => Do::Resume,
                (false, true) => Do::Hold,
                // The key was held and nothing was understood: the page was
                // stopped by hand, so it stays stopped.
                (false, false) if said.trim().is_empty() => Do::Steer(Steer::Stop),
                (false, false) => Do::Leave(said.trim().to_string()),
            };
        }
        if self.words_at.is_some_and(|t| now.duration_since(t) >= SETTLED)
            && let Some(s) = nav::steer(&self.words)
        {
            return Do::Steer(s);
        }
        let held = now.duration_since(since);
        if !self.hands_free {
            return Do::Hold;
        }
        let wait = if self.words.trim().is_empty() {
            held < NO_WORDS
        } else {
            held < LONGEST && nav::may_steer(&self.words)
        };
        if wait { Do::Hold } else { Do::Run }
    }
}

impl Control {
    /// Speech started or ended while the page scrolls by itself.
    pub fn talk(&self, on: bool, hands_free: bool, text: &str, more: bool) {
        let Ok(mut t) = self.talk.lock() else { return };
        if on {
            *t = Talk { since: Some(Instant::now()), hands_free, ..Default::default() };
            if hands_free {
                self.heard_hands_free();
            }
            // The scrolling thread looks at this before every step.
            self.talk_hold.store(true, Ordering::SeqCst);
        } else if t.since.is_some() {
            t.ended = Some((Instant::now(), text.to_string(), more));
        }
    }
    pub fn talk_words(&self, text: &str) {
        if let Ok(mut t) = self.talk.lock()
            && t.since.is_some()
            && t.words != text
        {
            t.words = text.to_string();
            t.words_at = Some(Instant::now());
        }
    }
    /// The page is scrolling by itself now.
    pub fn gliding(&self) -> bool {
        self.gliding.load(Ordering::SeqCst)
    }
    /// The recognizer's last words for a spoken task.
    pub fn set_final(&self, text: &str) {
        if let Ok(mut f) = self.last_words.lock() {
            *f = Some(text.to_string());
        }
    }
    /// The English recognizer's words for the same speech.
    pub fn set_also(&self, text: &str, done: bool) {
        if let Ok(mut a) = self.also.lock() {
            *a = Some((text.to_string(), done));
        }
        if let Ok(mut t) = self.talk.lock()
            && t.since.is_some()
        {
            t.also = Some((text.to_string(), done));
        }
    }
    pub(super) fn also(&self) -> Option<(String, bool)> {
        self.also.lock().ok().and_then(|a| a.clone())
    }
    pub(super) fn final_words(&self) -> Option<String> {
        self.last_words.lock().ok().and_then(|f| f.clone())
    }
}

/// The thread that turns the wheel, so that nothing the engine waits for
/// (a screenshot, Accessibility) can make the page stutter or stop late.
fn turn_wheel(mut wheel: Box<dyn Wheel>, speed: &AtomicI32, off: &AtomicBool, ctl: &Control, sent: &AtomicI32) {
    let (mut v, mut rest) = (0.0f64, 0.0f64);
    let mut last = Instant::now();
    while !off.load(Ordering::SeqCst) && !ctl.stopped() {
        std::thread::sleep(TICK);
        let dt = last.elapsed().as_secs_f64().min(0.05);
        last = Instant::now();
        let want = speed.load(Ordering::SeqCst) as f64;
        if ctl.stopped() || ctl.paused() || ctl.talk_hold.load(Ordering::SeqCst) || off.load(Ordering::SeqCst) {
            (v, rest) = (0.0, 0.0);
            continue;
        }
        let step = want.abs().max(v.abs()).max(100.0) * dt / RAMP;
        v = if v < want { (v + step).min(want) } else { (v - step).max(want) };
        rest += v * dt;
        let whole = rest.trunc();
        if whole != 0.0 {
            rest -= whole;
            wheel.by(whole as i32);
            sent.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Why a glide ended.
enum End {
    Stopped,
    PageEnd,
    User(&'static str),
    App(String),
    Cap,
    Leave(String),
}

impl Run<'_> {
    fn vi(&self) -> bool {
        self.cfg.language.starts_with("vi")
    }
    pub(super) fn tell(&self, vi: &str, en: &str) -> String {
        if self.vi() { vi.into() } else { en.into() }
    }

    /// Carry out a navigation request. None hands it to the planner.
    pub(super) fn run_nav(&mut self, nav: &Nav) -> Result<Option<(Outcome, String)>> {
        let t = Instant::now();
        // The command bar may still be in front for a moment.
        while self.d.front_app().as_deref() == Some("Oxidive") && t.elapsed() < Duration::from_millis(600) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let app = self.d.front_app().unwrap_or_default();
        let Some(nav) = self.meant(nav, &app) else { return Ok(None) };
        if let Some(no) = self.nav_refused(&app) {
            self.t.refused += 1;
            (self.emit)(Event::Refused { text: no.clone() });
            return Ok(Some((Outcome::Failed, no)));
        }
        let what = self.caption(&nav);
        if self.cfg.spoken {
            (self.emit)(Event::Heard { text: self.heard.clone(), done: true, command: Some(what.clone()), task: true, why: None });
        }
        if self.cfg.mode != Mode::Act {
            self.t.actions += 1;
            (self.emit)(Event::Step { entry: json!({"action": "navigate", "args": {"what": what}, "result": {"ok": true, "dry_run": true}}) });
            self.state(State::Acting, what.clone());
            let lead = if self.cfg.mode == Mode::Guide { self.tell("Bạn làm bước này: ", "Your turn: ") } else { self.tell("Chạy thử, chưa làm gì: ", "Dry run, nothing done: ") };
            return Ok(Some((Outcome::Done, format!("{lead}{what}"))));
        }
        self.state(State::Acting, what.clone());
        self.work_app = Some(app.clone());
        self.expect_app = Some(app.clone());
        let done = match &nav {
            Nav::Page { down, little } => self.nav_page(*down, *little)?,
            Nav::Glide { down, pace } => self.nav_glide(*down, *pace, &app)?,
            Nav::Slide(s) => self.nav_slide(*s, &app)?,
            Nav::Jump(e) => self.nav_jump(*e)?,
            Nav::Section { name, full } => self.nav_section(name, full)?,
            Nav::Find(q) => self.nav_find(q, 0, &app)?,
            Nav::FindStep { next } => match self.last_find(&app) {
                Some(q) => self.nav_find(&q, if *next { 1 } else { -1 }, &app)?,
                None => None,
            },
            Nav::More | Nav::Bare { .. } | Nav::Sheet(_) => None,
        };
        (self.emit)(Event::Step { entry: json!({"action": "navigate", "app": app, "args": {"what": what}, "result": {"ok": done.is_some(), "handed_over": done.is_none(), "ms": ms(t.elapsed()).round()}}) });
        if done.is_some() {
            self.t.actions += 1;
            // A page that did not move is said in words, not ticked off.
            let missed = matches!((&nav, &done), (Nav::Page { .. }, Some((Outcome::Failed, _))));
            if let Ok(mut l) = LAST.lock() {
                *l = Some((Instant::now(), app, nav));
            }
            if !missed {
                (self.emit)(Event::Navigated { what });
            }
        }
        Ok(done)
    }

    /// "Hoàn tất" may be a misheard "hoàn tác": ask, and take "ừ" for yes.
    pub(super) fn undo_question(&mut self, words: &str) -> Result<Option<(Outcome, String)>> {
        let yes = self.cfg.undo_asked && !self.hands_free() && crate::instant::yes(words);
        if (yes || crate::instant::is_undo(words)) && self.undoes_files() {
            (self.emit)(Event::Heard { text: words.trim().into(), done: true, command: Some(words.trim().into()), task: true, why: None });
            // "Ừ" has answered the question already.
            return self.undo_files(yes).map(Some);
        }
        if yes {
            self.heard = words.into();
            return self.spoken_shortcut("cmd+z").map(Some);
        }
        if !crate::instant::maybe_undo(words) {
            return Ok(None);
        }
        (self.emit)(Event::Heard { text: words.trim().into(), done: true, command: None, task: true, why: None });
        (self.emit)(Event::MaybeUndo { text: words.trim().into() });
        Ok(Some((Outcome::Stopped, String::new())))
    }

    /// The task just before this one worked on files.
    pub(super) fn undoes_files(&self) -> bool {
        self.cfg.mode == Mode::Act && !self.cfg.last_files.is_empty()
    }

    /// "Hoàn tác" right after such a task does what its Undo button does. Two
    /// minutes later the words may as well mean the app in front: a card asks,
    /// and after a no nothing is pressed there either.
    pub(super) fn undo_files(&mut self, sure: bool) -> Result<(Outcome, String)> {
        if self.cfg.last_files_old && !sure {
            let n = self.cfg.last_files.iter().filter(|s| s.is_file()).count();
            let ask = self.tell(&format!("Hoàn tác việc với file trước đó ({n} thay đổi)?"), &format!("Undo the earlier work on files ({n} changes)?"));
            if self.wait_card("confirm_unchecked", &ask, [0.0; 4]) != Some(true) {
                return Ok((Outcome::Stopped, self.tell("Không hoàn tác gì", "Nothing was undone")));
            }
        }
        self.state(State::Acting, self.tell("Đang hoàn tác", "Undoing"));
        self.t.actions += 1;
        let steps = self.cfg.last_files.clone();
        let said = run_undo(&steps, self.d, self.emit)?;
        let done = said.split(' ').nth(1).unwrap_or("0").to_string();
        let ok = done != "0";
        let part = if said.contains(';') { "; phần còn lại đã thay đổi nên giữ nguyên" } else { "" };
        let said = self.tell(&format!("Đã hoàn tác {done} thay đổi{part}"), &said);
        (self.emit)(Event::Step { entry: json!({"action": "undo", "args": {"steps": steps.len()}, "result": {"ok": ok, "text": &said}}) });
        Ok((if ok { Outcome::Done } else { Outcome::Failed }, said))
    }

    /// "Hoàn tác", "undo": one key press in the app in front, behind the same
    /// gates as any other action. Pressed once: twice would undo two things.
    pub(super) fn spoken_shortcut(&mut self, combo: &str) -> Result<(Outcome, String)> {
        let t = Instant::now();
        while self.d.front_app().as_deref() == Some("Oxidive") && t.elapsed() < Duration::from_millis(600) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let app = self.d.front_app().unwrap_or_default();
        let what = self.heard.trim().trim_end_matches(['.', '!', '?']).to_string();
        (self.emit)(Event::Heard { text: self.heard.clone(), done: true, command: Some(what.clone()), task: true, why: None });
        if let Some(no) = self.nav_refused(&app) {
            self.t.refused += 1;
            (self.emit)(Event::Refused { text: no.clone() });
            return Ok((Outcome::Failed, no));
        }
        // "Quay lại" while presenting is the slide before, not a page.
        if combo == "cmd+[" && self.slide_app(&app) && let Some(r) = self.run_nav(&Nav::Slide(Slide::Prev))? {
            return Ok(r);
        }
        self.work_app = Some(app.clone());
        self.expect_app = Some(app);
        self.state(State::Acting, what.clone());
        let call = FnCall { id: "spoken-key".into(), name: "key".into(), args: json!({"combo": combo}) };
        self.t.actions += 1;
        Ok(match self.execute(&call, 0.0)? {
            Next::Ok(_) | Next::Done(_) => (Outcome::Done, what),
            Next::Failed(v) => (Outcome::Failed, v["error"].as_str().unwrap_or("not done").to_string()),
            Next::End(o, s) => (o, s),
        })
    }

    /// "nữa" after a scroll by a number goes on in its direction.
    pub(super) fn note_scroll(&mut self, list: &[(String, serde_json::Value)]) {
        if let [(name, a)] = list
            && name == "scroll"
            && let (Some(app), Ok(mut l)) = (self.d.front_app(), LAST.lock())
        {
            *l = Some((Instant::now(), app, Nav::Page { down: a["amount"].as_i64().unwrap_or(1) > 0, little: false }));
        }
    }

    /// What "nữa" or "next" stands for now; everything else is itself.
    fn meant(&mut self, nav: &Nav, app: &str) -> Option<Nav> {
        let last = LAST.lock().ok().and_then(|l| l.clone()).filter(|(t, a, _)| t.elapsed() < AGAIN && a == app).map(|(_, _, n)| n);
        let slides = matches!(nav, Nav::More | Nav::Bare { .. } | Nav::Sheet(_)) && self.slide_app(app);
        match nav {
            Nav::More => match last {
                Some(Nav::Slide(Slide::Prev)) => Some(Nav::Slide(Slide::Prev)),
                Some(Nav::Slide(Slide::Last)) => None,
                Some(Nav::Slide(_)) => Some(Nav::Slide(Slide::Next)),
                Some(Nav::Find(_)) => Some(Nav::FindStep { next: true }),
                Some(n @ (Nav::Page { .. } | Nav::Glide { .. } | Nav::FindStep { .. })) => Some(n),
                Some(_) => None,
                None => slides.then_some(Nav::Slide(Slide::Next)),
            },
            Nav::Bare { next } => match last {
                Some(Nav::Find(_) | Nav::FindStep { .. }) => Some(Nav::FindStep { next: *next }),
                _ => slides.then_some(Nav::Slide(if *next { Slide::Next } else { Slide::Prev })),
            },
            Nav::Sheet(s) => slides.then_some(Nav::Slide(*s)),
            n => Some(n.clone()),
        }
    }

    /// The gates every action has: an excluded app, private mode, and
    /// Oxidive itself in front.
    fn nav_refused(&mut self, app: &str) -> Option<String> {
        if safety::is_excluded(app, &self.cfg.excluded_apps) {
            return Some(self.tell(&format!("{app} nằm trong danh sách loại trừ"), &format!("{app} is on your excluded list")));
        }
        if safety::system_dialog(app) {
            return Some(self.tell("Đang có hộp thoại của macOS ở trước: bạn trả lời nó trước nhé", "A macOS dialog is in front: please answer it first"));
        }
        if let Some(p) = self.private().filter(|p| !p.eq_ignore_ascii_case(app)) {
            return Some(self.tell(&format!("Chế độ riêng tư chỉ dùng {p}, mà {app} đang ở trước"), &format!("Private mode shares only {p}, and {app} is in front")));
        }
        None
    }

    fn caption(&self, n: &Nav) -> String {
        let s = |vi: &str, en: &str| self.tell(vi, en);
        match n {
            Nav::Page { down: true, .. } => s("Cuộn xuống", "Scroll down"),
            Nav::Page { down: false, .. } => s("Cuộn lên", "Scroll up"),
            Nav::Glide { down: true, .. } => s("Đang cuộn xuống. Nói “dừng” để dừng", "Scrolling down. Say “stop” to stop"),
            Nav::Glide { down: false, .. } => s("Đang cuộn lên. Nói “dừng” để dừng", "Scrolling up. Say “stop” to stop"),
            Nav::Slide(Slide::Next) => s("Slide tiếp theo", "Next slide"),
            Nav::Slide(Slide::Prev) => s("Slide trước", "Previous slide"),
            Nav::Slide(Slide::First) => s("Slide đầu tiên", "First slide"),
            Nav::Slide(Slide::Last) => s("Slide cuối cùng", "Last slide"),
            Nav::Slide(Slide::Goto(n)) => s(&format!("Tới slide {n}"), &format!("Go to slide {n}")),
            Nav::Jump(Edge::Top) => s("Lên đầu trang", "Go to the top"),
            Nav::Jump(Edge::Middle) => s("Tới giữa trang", "Go to the middle"),
            Nav::Jump(Edge::Bottom) => s("Xuống cuối trang", "Go to the bottom"),
            Nav::Section { full, .. } => s(&format!("Tới “{full}”"), &format!("Go to “{full}”")),
            Nav::Find(q) => s(&format!("Tìm “{q}” trong trang"), &format!("Find “{q}” on the page")),
            Nav::FindStep { next: true } => s("Kết quả tiếp theo", "Next match"),
            Nav::FindStep { next: false } => s("Kết quả trước", "Previous match"),
            Nav::More | Nav::Bare { .. } | Nav::Sheet(_) => s("Tiếp", "Next"),
        }
    }

    fn steer_caption(&self, s: Steer) -> String {
        match s {
            Steer::Stop => self.tell("Dừng cuộn", "Stop scrolling"),
            Steer::Faster => self.tell("Cuộn nhanh hơn", "Scroll faster"),
            Steer::Slower => self.tell("Cuộn chậm lại", "Scroll slower"),
            Steer::Reverse => self.tell("Cuộn ngược lại", "Scroll the other way"),
            Steer::Go { down, .. } => self.caption(&Nav::Page { down, little: false }),
        }
    }

    /// Run `f` in the page in front over the Chrome link. None when the link
    /// is off, another app is in front, or the link failed: the way without
    /// the link is tried then.
    fn on_page<T>(&mut self, mut f: impl FnMut(&mut chrome::Cdp, &str) -> Result<T>) -> Option<T> {
        if !self.web_on {
            return None;
        }
        let app = self.d.front_app().filter(|a| chrome::is_chromium(a))?;
        let title = self.d.window_title().unwrap_or_default();
        if !chrome::connected() {
            self.state(State::Thinking, "Linking to Chrome (answer Allow in Chrome if it asks)");
        }
        match chrome::with_link(&app, |c| {
            let page = c.front_page(&title)?;
            f(c, &page)
        }) {
            Ok(v) => Some(v),
            Err(e) => {
                eprintln!("navigation over the Chrome link: {e:#}");
                None
            }
        }
    }

    fn area(&mut self) -> Option<Area> {
        let a = self.d.scroll_area()?;
        let [x, y, w, h] = a.rect;
        (w >= 80.0 && h >= 80.0 && !safety::inside(&self.ctl.own_rects(), x + w / 2.0, y + h / 2.0)).then_some(a)
    }

    fn picture(&mut self, a: &Area) -> Option<vision::Frame> {
        let [x, y, w, h] = a.rect;
        self.d.grab_region(x, y, w, h).ok()
    }

    // --- one screen

    fn nav_page(&mut self, down: bool, little: bool) -> Result<Option<(Outcome, String)>> {
        let share = if little { LITTLE } else { SCREEN } * if down { 1.0 } else { -1.0 };
        if let Some(Some(v)) = self.on_page(|c, p| page_nav::page(c, p, share)) {
            let n = |k: &str| v[k].as_f64().unwrap_or(0.0);
            let there = if down { n("y") >= n("max") - 2.0 } else { n("y") <= 2.0 };
            return Ok(Some(self.scrolled(down, little, (n("y") - n("from")).abs() >= 1.0, there)));
        }
        // A wheel turn can miss: the page may still be loading, or the pointer
        // was moved off it. Look again, then try once more.
        for again in [false, true] {
            let Some(area) = self.area() else { return Ok(None) };
            let bar = self.d.scroll_pos();
            let before = self.picture(&area);
            let Some(mut wheel) = self.d.wheel(&area) else { return Ok(None) };
            let pointer = self.d.pointer();
            self.own_input_at = Some(Instant::now());
            // Eased in and out over 0.4 s; a stop on the way is obeyed.
            let (dist, took) = (area.rect[3] * share, 0.4);
            let (t, mut sent) = (Instant::now(), 0i32);
            while !self.ctl.stopped() {
                std::thread::sleep(TICK);
                let k = (t.elapsed().as_secs_f64() / took).min(1.0);
                let e = if k < 0.5 { 2.0 * k * k } else { 1.0 - 2.0 * (1.0 - k) * (1.0 - k) };
                let to = (dist * e).round() as i32;
                if to != sent {
                    wheel.by(to - sent);
                    sent = to;
                }
                if k >= 1.0 {
                    break;
                }
            }
            self.own_input_at = Some(Instant::now());
            self.pointer = self.d.cursor();
            // Accessibility may tell the new position a moment late.
            let (mut moved, mut now) = (false, None);
            for wait in [60, 120, 240] {
                if self.ctl.stopped() {
                    return Ok(Some((Outcome::Stopped, "Stopped".into())));
                }
                std::thread::sleep(Duration::from_millis(wait));
                now = self.d.scroll_pos();
                moved = match (bar, now) {
                    (Some(a), Some(b)) => (a - b).abs() > 1e-6,
                    _ => match (&before, self.picture(&area)) {
                        (Some(a), Some(b)) => vision::tile_diff(a, &b).fraction() > 0.01,
                        _ => true,
                    },
                };
                if moved {
                    break;
                }
            }
            let there = now.is_some_and(|p| if down { p > 0.98 } else { p < 0.02 });
            if !moved {
                (self.emit)(Event::Step { entry: json!({"action": "scroll_check", "args": {"why": "the page did not move"}, "result": {"ok": there, "position": now, "area": area.rect, "pointer_before": pointer, "pointer_after": self.d.pointer(), "turned": sent, "second_try": again}}) });
            }
            if moved || there || again {
                return Ok(Some(self.scrolled(down, little, moved, there)));
            }
        }
        Ok(None)
    }

    /// What a scroll came to. The end of the page is claimed only when its
    /// position proves it.
    fn scrolled(&self, down: bool, little: bool, moved: bool, there: bool) -> (Outcome, String) {
        match (moved, there, down) {
            (true, ..) => (Outcome::Done, self.caption(&Nav::Page { down, little })),
            (_, true, true) => (Outcome::Done, self.tell("Đã ở cuối trang", "Already at the end of the page")),
            (_, true, false) => (Outcome::Done, self.tell("Đã ở đầu trang", "Already at the top of the page")),
            _ => (Outcome::Failed, self.tell("Trang không cuộn được", "The page did not move")),
        }
    }

    // --- on and on

    fn nav_glide(&mut self, down: bool, pace: i32, app: &str) -> Result<Option<(Outcome, String)>> {
        let Some(area) = self.area() else { return Ok(None) };
        let Some(wheel) = self.d.wheel(&area) else { return Ok(None) };
        let [x, y, w, h] = area.rect;
        (self.emit)(Event::Aim { kind: "scroll".into(), caption: self.caption(&Nav::Glide { down, pace }), x: x + w / 2.0 - 12.0, y: y + h / 2.0 - 12.0, w: 24.0, h: 24.0 });
        let level = (USUAL as i32 + pace).clamp(0, SPEEDS.len() as i32 - 1) as usize;
        let way = |down: bool, level: usize| SPEEDS[level] * if down { 1 } else { -1 };
        let (speed, off, sent) = (AtomicI32::new(way(down, level)), AtomicBool::new(false), AtomicI32::new(0));
        let ctl = self.ctl;
        ctl.talk_hold.store(false, Ordering::SeqCst);
        if let Ok(mut t) = ctl.talk.lock() {
            *t = Talk::default();
        }
        ctl.gliding.store(true, Ordering::SeqCst);
        (self.emit)(Event::Glide { on: true, next: None });
        let end = std::thread::scope(|s| {
            s.spawn(|| turn_wheel(wheel, &speed, &off, ctl, &sent));
            let r = self.steer_glide(&area, app, (down, level), &speed, &sent);
            off.store(true, Ordering::SeqCst);
            r
        });
        ctl.gliding.store(false, Ordering::SeqCst);
        ctl.talk_hold.store(false, Ordering::SeqCst);
        self.own_input_at = Some(Instant::now());
        self.pointer = self.d.cursor();
        let next = if let End::Leave(t) = &end { Some(t.clone()) } else { None };
        (self.emit)(Event::Glide { on: false, next });
        Ok(Some((
            Outcome::Done,
            match end {
                End::Stopped => self.tell("Đã dừng cuộn", "Stopped scrolling"),
                End::PageEnd => self.tell("Đã tới hết trang", "Reached the end of the page"),
                End::User(what) => self.tell("Đã dừng cuộn vì bạn thao tác", &format!("Stopped scrolling: you used {what}")),
                End::App(a) => self.tell(&format!("Đã dừng cuộn vì {a} lên trước"), &format!("Stopped scrolling: {a} came to the front")),
                End::Cap => self.tell("Đã dừng cuộn sau 10 phút", "Stopped scrolling after 10 minutes"),
                End::Leave(_) => self.tell("Đã dừng cuộn để làm việc tiếp theo", "Stopped scrolling for the next request"),
            },
        )))
    }

    /// Watch over a glide until something ends it.
    fn steer_glide(&mut self, area: &Area, app: &str, start: (bool, usize), speed: &AtomicI32, sent: &AtomicI32) -> End {
        let ctl = self.ctl;
        let (mut down, mut level) = start;
        let t0 = Instant::now();
        let mut base = self.d.inputs();
        // Whether the system counts our own wheel turns with the user's.
        let mut counts_own: Option<bool> = None;
        let (mut wheel_base, mut sent_base) = (base.wheel, 0i64);
        let (mut front_at, mut look_at) = (Instant::now(), Instant::now());
        let mut still_since: Option<Instant> = None;
        let mut before: Option<vision::Frame> = None;
        let mut bar = self.d.scroll_pos();
        let mut bar_seen = Instant::now();
        let mut was_held = false;
        // One transcript from the cloud may still come for a turn that was
        // answered from the Mac's own.
        let mut skip_say: Option<Instant> = None;
        loop {
            std::thread::sleep(Duration::from_millis(10));
            if ctl.stopped() {
                return End::Stopped;
            }
            if t0.elapsed() > CAP {
                return End::Cap;
            }
            // --- words
            let mut steer = None;
            let mut words = String::new();
            let turn = ctl.talk.lock().map(|t| (t.since.is_some(), t.decide(Instant::now()), t.ended.as_ref().is_some_and(|e| e.2))).unwrap_or((false, Do::Run, false));
            if turn.0 {
                let mut over = false;
                match turn.1 {
                    Do::Hold => {}
                    Do::Run => ctl.talk_hold.store(false, Ordering::SeqCst),
                    Do::Resume => over = true,
                    Do::Steer(s) => {
                        words = ctl.talk.lock().map(|t| t.said().to_string()).unwrap_or_default();
                        steer = Some(s);
                        over = true;
                        skip_say = Some(Instant::now());
                    }
                    Do::Leave(t) => return End::Leave(t),
                }
                if over && !matches!(steer, Some(Steer::Stop)) {
                    if let Ok(mut t) = ctl.talk.lock() {
                        // The rest of a turn already answered says nothing new.
                        *t = Talk::default();
                    }
                    ctl.talk_hold.store(false, Ordering::SeqCst);
                }
            }
            for text in ctl.take_said() {
                let late = skip_say.take().is_some_and(|t| t.elapsed() < Duration::from_secs(8));
                if late || text.trim().is_empty() {
                    continue;
                }
                let hands_free = ctl.talk.lock().is_ok_and(|t| t.since.is_some() && t.hands_free);
                match nav::steer(&text) {
                    Some(s) => {
                        steer = Some(s);
                        words = text;
                    }
                    // Someone talking near an open microphone asks for
                    // nothing, unless it is a navigation request.
                    None if hands_free && nav::parse(&text).is_none() => {}
                    None => return End::Leave(text),
                }
                if let Ok(mut t) = ctl.talk.lock() {
                    *t = Talk::default();
                }
                ctl.talk_hold.store(false, Ordering::SeqCst);
            }
            if let Some(s) = steer {
                // A key held without a word stops the page too; that is not
                // something heard.
                if !words.trim().is_empty() {
                    (self.emit)(Event::Heard { text: words.trim().to_string(), done: true, command: Some(self.steer_caption(s)), task: true, why: None });
                }
                match s {
                    Steer::Stop => {
                        ctl.talk_hold.store(true, Ordering::SeqCst);
                        return End::Stopped;
                    }
                    Steer::Faster => level = (level + 1).min(SPEEDS.len() - 1),
                    Steer::Slower => level = level.saturating_sub(1),
                    Steer::Reverse => down = !down,
                    Steer::Go { down: d, pace } => {
                        down = d;
                        level = (level as i32 + pace).clamp(0, SPEEDS.len() as i32 - 1) as usize;
                    }
                }
                speed.store(SPEEDS[level] * if down { 1 } else { -1 }, Ordering::SeqCst);
                still_since = None;
                before = None;
                bar_seen = Instant::now();
                self.state(State::Acting, self.caption(&Nav::Glide { down, pace: 0 }));
            }
            let held = ctl.talk_hold.load(Ordering::SeqCst) || ctl.paused();
            if held != was_held {
                was_held = held;
                // Resume was clicked on Oxidive's bar: the wheel turns what is
                // under the pointer, so bring it back over the page.
                if !held && self.d.pointer().is_some_and(|(x, y)| safety::inside(&ctl.own_rects(), x, y)) {
                    let _ = self.d.wheel(area);
                }
                still_since = None;
                before = None;
                bar_seen = Instant::now();
            }
            // --- the user's own hands
            let now = self.d.inputs();
            if now.keys != base.keys {
                return End::User("the keyboard");
            }
            if now.clicks != base.clicks {
                // A click on Oxidive's own bar (Pause, Stop) speaks for itself.
                let own = self.d.pointer().is_some_and(|(x, y)| safety::inside(&ctl.own_rects(), x, y));
                if !own {
                    return End::User("the mouse");
                }
                base.clicks = now.clicks;
            }
            let out = sent.load(Ordering::SeqCst) as i64;
            let turned = now.wheel.wrapping_sub(wheel_base) as i64;
            match counts_own {
                None if out >= 12 => {
                    counts_own = Some(turned * 2 >= out);
                    (wheel_base, sent_base) = (now.wheel, out);
                }
                None => {}
                Some(own) => {
                    let theirs = turned - if own { out - sent_base } else { 0 };
                    if theirs >= 4 {
                        return End::User("the scroll wheel");
                    }
                }
            }
            if front_at.elapsed() > Duration::from_millis(100) {
                front_at = Instant::now();
                let front = self.d.front_app().unwrap_or_default();
                if !front.is_empty() && front != app && front != "Oxidive" {
                    return End::App(front);
                }
            }
            // --- the end of the page
            if !held && look_at.elapsed() > Duration::from_millis(300) {
                look_at = Instant::now();
                match self.d.scroll_pos() {
                    Some(p) => {
                        if bar.is_none_or(|b| (b - p).abs() > 1e-6) {
                            bar = Some(p);
                            bar_seen = Instant::now();
                        } else if bar_seen.elapsed() > Duration::from_millis(500) && (if down { p > 0.98 } else { p < 0.02 }) {
                            return End::PageEnd;
                        }
                    }
                    None => {
                        let pic = self.picture(area);
                        if let (Some(a), Some(b)) = (&before, &pic)
                            && vision::tile_diff(a, b).fraction() < 0.02
                        {
                            if still_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(1200) {
                                return End::PageEnd;
                            }
                        } else {
                            still_since = None;
                        }
                        before = pic;
                    }
                }
            }
        }
    }

    // --- slides

    /// Whether the app in front shows slides: Keynote, PowerPoint, or a
    /// browser at Google Slides.
    fn slide_app(&mut self, app: &str) -> bool {
        let a = app.to_lowercase();
        if a == "keynote" || a.starts_with("keynote ") || a.contains("powerpoint") {
            return true;
        }
        if !is_browser(app) {
            return false;
        }
        let t = nav::fold(&self.d.window_title().unwrap_or_default());
        t.contains("google slides") || t.contains("google trang trinh bay")
    }

    /// Page Down and Page Up move one slide in a slideshow and in the editor
    /// of all three apps and never change a slide, unlike the arrow keys,
    /// which nudge a selected object. A number is typed only while slides
    /// surely fill the screen: in the editor it would replace what is
    /// selected.
    fn nav_slide(&mut self, s: Slide, app: &str) -> Result<Option<(Outcome, String)>> {
        if !self.slide_app(app) {
            return Ok(None);
        }
        let keys: Vec<String> = match s {
            Slide::Next => vec!["pagedown".into()],
            Slide::Prev => vec!["pageup".into()],
            _ => {
                let web = if is_browser(app) { self.on_page(page_nav::slides).flatten() } else { None };
                if web.or_else(|| self.d.slideshow()) != Some(true) {
                    return Ok(None);
                }
                match s {
                    Slide::First => vec!["home".into()],
                    Slide::Last => vec!["end".into()],
                    Slide::Goto(n) => n.to_string().chars().map(|c| c.to_string()).chain(["return".into()]).collect(),
                    _ => unreachable!(),
                }
            }
        };
        let what = self.caption(&Nav::Slide(s));
        if self.cfg.confirm_all {
            match self.wait_hold(&what, [self.points.0 / 2.0 - 12.0, self.points.1 / 2.0 - 12.0, 24.0, 24.0], true) {
                None => return Ok(Some((Outcome::Stopped, "Stopped".into()))),
                Some(false) => return Ok(Some((Outcome::Done, self.tell("Không làm theo ý bạn", "Not done, as you said")))),
                Some(true) => {}
            }
        }
        for (i, k) in keys.iter().enumerate() {
            if self.ctl.stopped() {
                return Ok(Some((Outcome::Stopped, "Stopped".into())));
            }
            // Nothing is typed into another app, and no digit after the
            // slideshow has ended.
            let front = self.d.front_app().unwrap_or_default();
            if front != app {
                return Ok(Some((Outcome::Failed, self.tell(&format!("{front} lên trước nên tôi không bấm phím"), &format!("{front} came to the front, so no key was pressed")))));
            }
            if i > 0 {
                std::thread::sleep(Duration::from_millis(35));
            }
            self.d.key(k)?;
            self.own_input_at = Some(Instant::now());
        }
        Ok(Some((Outcome::Done, what)))
    }

    // --- a part, an end

    fn nav_jump(&mut self, to: Edge) -> Result<Option<(Outcome, String)>> {
        let what = self.caption(&Nav::Jump(to));
        if let Some(Some(_)) = self.on_page(|c, p| page_nav::edge(c, p, to)) {
            return Ok(Some((Outcome::Done, what)));
        }
        let Some(area) = self.area() else { return Ok(None) };
        let share = match to {
            Edge::Top => 0.0,
            Edge::Middle => 0.5,
            Edge::Bottom => 1.0,
        };
        if self.d.set_scroll_pos(share) {
            return Ok(Some((Outcome::Done, what)));
        }
        // No scroll bar to set: the middle cannot be known, the ends can be
        // reached by the wheel. No key is pressed: in Finder and in text
        // fields the usual ones do other things.
        if to == Edge::Middle {
            return Ok(None);
        }
        let Some(mut wheel) = self.d.wheel(&area) else { return Ok(None) };
        let dy = if to == Edge::Top { -6000 } else { 6000 };
        let (t, mut before, mut same) = (Instant::now(), self.picture(&area), 0);
        while same < 3 && t.elapsed() < Duration::from_secs(6) {
            if self.ctl.stopped() {
                return Ok(Some((Outcome::Stopped, "Stopped".into())));
            }
            for _ in 0..4 {
                wheel.by(dy);
                std::thread::sleep(Duration::from_millis(8));
            }
            std::thread::sleep(Duration::from_millis(60));
            let now = self.picture(&area);
            same = match (&before, &now) {
                (Some(a), Some(b)) if vision::tile_diff(a, b).fraction() < 0.02 => same + 1,
                _ => 0,
            };
            before = now;
        }
        self.own_input_at = Some(Instant::now());
        self.pointer = self.d.cursor();
        Ok(Some((Outcome::Done, what)))
    }

    fn nav_section(&mut self, name: &str, full: &str) -> Result<Option<(Outcome, String)>> {
        match self.on_page(|c, p| page_nav::section(c, p, name, full)) {
            Some(Some((title, _))) => return Ok(Some((Outcome::Done, self.tell(&format!("Đã tới “{title}”"), &format!("At “{title}”"))))),
            // The page itself was read and has no such part.
            Some(None) => return Ok(None),
            None => {}
        }
        let parts = self.d.headings(name);
        let Some(i) = nav::pick(&parts, name, full) else { return Ok(None) };
        let Some(y) = self.d.show_heading(i) else { return Ok(None) };
        // Accessibility only brings it into view, often at the very bottom
        // or under a fixed header: move it near the top.
        if let Some(area) = self.area() {
            let want = (area.rect[3] * 0.15).clamp(60.0, 140.0);
            if (y - want).abs() > 40.0
                && let Some(mut wheel) = self.d.wheel(&area)
            {
                wheel.by((y - want).round() as i32);
                self.own_input_at = Some(Instant::now());
                self.pointer = self.d.cursor();
            }
        }
        let title = parts[i].text.clone();
        Ok(Some((Outcome::Done, self.tell(&format!("Đã tới “{title}”"), &format!("At “{title}”")))))
    }

    // --- words

    fn last_find(&self, app: &str) -> Option<String> {
        FOUND.lock().ok()?.clone().filter(|(t, a, _)| t.elapsed() < FIND_FOR && a == app).map(|(_, _, q)| q)
    }

    fn nav_find(&mut self, words: &str, step: i32, app: &str) -> Result<Option<(Outcome, String)>> {
        let done = match self.on_page(|c, p| page_nav::find(c, p, words, step)) {
            Some(Some(v)) => {
                let (i, n) = (v["index"].as_u64().unwrap_or(1), v["count"].as_u64().unwrap_or(1));
                Some((Outcome::Done, self.tell(&format!("“{words}”: kết quả {i} trên {n}"), &format!("“{words}”: match {i} of {n}"))))
            }
            Some(None) => None,
            None => self.find_bar(words, step, app)?,
        };
        if matches!(done, Some((Outcome::Done, _)))
            && let Ok(mut f) = FOUND.lock()
        {
            *f = Some((Instant::now(), app.to_string(), words.to_string()));
        }
        Ok(done)
    }

    fn nav_key(&mut self, combo: &str) -> Result<bool> {
        let call = FnCall { id: format!("nav-{combo}"), name: "key".into(), args: json!({"combo": combo}) };
        Ok(matches!(self.execute(&call, 0.0)?, Next::Ok(_)))
    }

    /// "kết quả 2 trên 3", when the find bar says so.
    fn counted(&mut self, words: &str) -> Option<String> {
        let (i, n) = self.d.find_count().filter(|(i, _)| *i > 0)?;
        Some(self.tell(&format!("“{words}”: kết quả {i} trên {n}"), &format!("“{words}”: match {i} of {n}")))
    }

    /// Without the Chrome link: the app's own find bar, in browsers and
    /// Preview, where Cmd+F is known to open one.
    fn find_bar(&mut self, words: &str, step: i32, app: &str) -> Result<Option<(Outcome, String)>> {
        if !is_browser(app) && app != "Preview" {
            return Ok(None);
        }
        let found = self.tell(&format!("Tìm “{words}”"), &format!("Finding “{words}”"));
        if step != 0 {
            if !self.nav_key(if step > 0 { "cmd+g" } else { "cmd+shift+g" })? {
                return Ok(None);
            }
            let said = self.counted(words).unwrap_or(found);
            return Ok(Some((Outcome::Done, said)));
        }
        if !self.nav_key("cmd+f")? {
            return Ok(None);
        }
        // Nothing is typed unless a text field has the keyboard now.
        let t = Instant::now();
        let field = loop {
            let role = self.d.focused().map(|e| e.role).unwrap_or_default();
            if matches!(role.as_str(), "AXTextField" | "AXSearchField" | "AXComboBox") {
                break true;
            }
            if t.elapsed() > Duration::from_millis(700) || self.ctl.stopped() {
                break false;
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        if !field {
            return Ok(None);
        }
        let again = self.d.focused_value().is_some_and(|v| v == words);
        let call = FnCall { id: "nav-words".into(), name: "type_text".into(), args: json!({"text": words}) };
        if !matches!(self.execute(&call, 0.0)?, Next::Ok(_)) {
            return Ok(None);
        }
        // A browser goes to the first match while the words are typed, and
        // Return would go on to the second.
        if !is_browser(app) && !self.nav_key("return")? {
            return Ok(None);
        }
        // The same words as last time are no new search to a browser: it says
        // where it stood and leaves the page where the user scrolled to.
        // One on and one back shows that match.
        if again && is_browser(app) && !(self.nav_key("cmd+g")? && self.nav_key("cmd+shift+g")?) {
            return Ok(None);
        }
        // Typed quickly, Chromium counts the matches and stands at none.
        if matches!(self.d.find_count(), Some((0, 1..))) && !self.nav_key("return")? {
            return Ok(None);
        }
        if let Some(said) = self.counted(words) {
            return Ok(Some((Outcome::Done, said)));
        }
        let none = self.d.window_elements().iter().any(|e| no_match(&e.name));
        if none {
            self.nav_key("esc")?;
            return Ok(None);
        }
        Ok(Some((Outcome::Done, found)))
    }
}

/// What a find bar shows when the words are not on the page.
fn no_match(text: &str) -> bool {
    let t = nav::fold(text);
    let t = t.trim();
    matches!(t, "0/0" | "0 of 0" | "not found" | "no results" | "no matches" | "0 matches" | "khong tim thay" | "khong co ket qua" | "khong co ket qua nao" | "0 ket qua")
}

/// The words of a spoken request once the talk key is up: the recognizer's
/// last ones, or what it had when they do not come in time and it has stopped
/// changing its mind. Empty when they cannot be trusted: "cuộn xuống" may
/// still have become "cuộn xuống phần bảng giá", and then the planner decides.
pub(super) fn spoken_words(ctl: &Control, wait: Duration) -> String {
    let t = Instant::now();
    let mut seen = (ctl.partial(), Instant::now());
    loop {
        if let Some(f) = ctl.final_words() {
            return if f.trim().is_empty() { seen.0 } else { f };
        }
        let now = ctl.partial();
        if now != seen.0 {
            seen = (now, Instant::now());
        }
        if t.elapsed() >= wait || ctl.stopped() {
            return if seen.1.elapsed() >= Duration::from_millis(400) { seen.0 } else { String::new() };
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Words few enough to be a command heard wrongly.
fn short(words: &str) -> bool {
    words.split_whitespace().count() <= 6
}

/// The English recognizer's words, when they are a command and the words in
/// the user's language (`main`) are none.
pub(super) fn also_words(ctl: &Control, main: &str) -> Option<String> {
    let t = Instant::now();
    while short(main) && !ctl.stopped() && t.elapsed() < ALSO {
        let (words, done) = ctl.also()?;
        if done {
            return Some(words).filter(|w| nav::parse(w).is_some() || crate::instant::spoken(w).is_some() || crate::game::command(w).is_some());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    None
}
/// How long the English recognizer is waited for, after a short sentence that
/// is no command in the user's language.
const ALSO: Duration = Duration::from_millis(400);

/// The speeds, to check a measured one against.
#[cfg(test)]
pub(super) const SPEED_TABLE: [i32; 6] = SPEEDS;


#[cfg(test)]
mod tests;
