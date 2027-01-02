//! Game mode inside a task: it comes on when the words or the screen ask for
//! a real-time game, and goes when the game is over, without the task (or
//! what was said) being lost.
use std::cell::Cell;
use std::rc::Rc;

use super::*;
use crate::clock;
use crate::game::{self, Choice};

/// The last game played: "ván nữa" plays the same one at once. Only the same
/// app and window; another game starts from nothing.
struct Last {
    at: Instant,
    place: String,
    call: FnCall,
}
static LAST: Mutex<Option<Last>> = Mutex::new(None);

#[cfg(test)]
pub(super) fn seed_last(place: &str, call: FnCall) {
    *LAST.lock().unwrap() = Some(Last { at: Instant::now(), place: place.into(), call });
}

/// Seconds from the last look to the press: finding what is there, the card
/// or the ring, the pointer. Measured in a web page: 0.45 to 0.54.
const PRESS_TAKES: f64 = 0.5;

/// Why a local player stopped before the game did.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Hands {
    Off,
    /// The user typed, clicked or moved the pointer.
    User,
    /// Another app, or a macOS dialog, came to the front: the keys would go
    /// there.
    Front,
}

/// Looks for the user's own hands while keys are pressed for them.
pub struct Watch {
    started: Instant,
    cursor: Option<(i32, i32)>,
    presses: u64,
    front: Option<String>,
    front_at: Instant,
    looked: Instant,
    own: Instant,
    pub state: Rc<Cell<Hands>>,
}

impl Watch {
    pub fn new(d: &mut dyn Desktop) -> Self {
        let now = Instant::now();
        Self { started: now, cursor: d.cursor(), presses: d.mouse_presses(), front: d.front_app(), front_at: now, looked: now, own: now, state: Rc::new(Cell::new(Hands::Off)) }
    }

    /// Oxidive pressed or let go of a key now.
    pub fn own_key(&mut self) {
        self.own = Instant::now();
    }

    /// Oxidive clicked now: where the pointer is and what was pressed is its own.
    pub fn own_click(&mut self, d: &mut dyn Desktop) {
        self.own = Instant::now();
        (self.cursor, self.presses) = (d.cursor(), d.mouse_presses());
    }

    /// Cheap, and asked 20 times a second at most.
    pub fn look(&mut self, d: &mut dyn Desktop) {
        if self.looked.elapsed() < Duration::from_millis(50) {
            return;
        }
        self.looked = Instant::now();
        let typed = d.user_key_idle().is_some_and(|s| s + 0.06 < self.own.elapsed().as_secs_f64().min(self.started.elapsed().as_secs_f64()));
        let moved = matches!((self.cursor, d.cursor()), (Some(a), Some(b)) if (a.0 - b.0).abs() > 8 || (a.1 - b.1).abs() > 8);
        if typed || moved || d.mouse_presses() != self.presses {
            self.state.set(Hands::User);
        } else if self.front_at.elapsed() > Duration::from_millis(250) {
            self.front_at = Instant::now();
            if d.front_app() != self.front {
                self.state.set(Hands::Front);
            }
        }
    }
}

fn place_of(d: &mut dyn Desktop) -> String {
    let app = d.front_app().unwrap_or_default();
    let title = d.window_title().unwrap_or_default();
    format!("{app}|{}", title.chars().filter(|c| c.is_alphabetic()).collect::<String>())
}

/// "Ván nữa" with the game just played still in front: nothing to look at.
pub(super) fn known(d: &mut dyn Desktop, words: &str) -> bool {
    game::again(words) && LAST.lock().ok().and_then(|l| l.as_ref().filter(|l| l.at.elapsed() < Duration::from_secs(1800)).map(|l| l.place.clone())).is_some_and(|p| p == place_of(d))
}

impl Run<'_> {
    /// What the bar says during a look.
    pub(super) fn looking(&self) -> &'static str {
        if self.game || self.choice != Choice::Off && game::in_front(&self.cfg.task) { "Recognizing the game" } else { "Looking at the screen" }
    }

    /// The front window, whatever score its title shows.
    fn place(&mut self) -> String {
        place_of(self.d)
    }

    /// A click on something that moves by itself, aimed anew at where it is
    /// now. Only on a drawing, where nothing has a name, and only when the
    /// planner says that it moves: all that guards a click comes after this
    /// and looks at the new place. `seen`: when the planner got its picture.
    /// Also: whether to tell the planner that something moves there, when it
    /// did not say so. The first three such clicks of a task are looked at.
    pub(super) fn chase(&mut self, call: &FnCall, seen: Instant) -> (Option<FnCall>, bool) {
        let a = &call.args;
        if call.name != "click" || a["x"].is_null() || self.cfg.mode != Mode::Act {
            return (None, false);
        }
        let words: Vec<String> = a["label"].as_str().unwrap_or("").split_whitespace().map(str::to_lowercase).collect();
        let said = a["moving"] == json!(true) || a["moving"] != json!(false) && words.iter().any(|w| self.movers.contains(w));
        if !said && self.movers_asked >= 3 {
            return (None, false);
        }
        let Some((x, y)) = self.moved_to(call, seen, !said) else { return (None, false) };
        if !said {
            return (None, true);
        }
        self.movers.extend(words.last().cloned());
        let mut moved = FnCall { id: call.id.clone(), name: call.name.clone(), args: a.clone() };
        moved.args["x"] = json!(x);
        moved.args["y"] = json!(y);
        if let Some(o) = moved.args.as_object_mut() {
            o.remove("row");
        }
        (Some(moved), false)
    }

    /// Where on the grid the moving thing a click means is by now.
    fn moved_to(&mut self, call: &FnCall, seen: Instant, asks: bool) -> Option<(f64, f64)> {
        let a = &call.args;
        let (pw, ph) = self.points;
        let aim = (a["x"].as_f64()? / 1000.0 * pw, a["y"].as_f64()? / 1000.0 * ph);
        let front = self.d.front_app().unwrap_or_default();
        let window = self.game_window(&front);
        let all = self.d.elements();
        // A page in the background does not list its drawing among its parts;
        // it says what is at a point.
        let listed = canvas_in(&all, window);
        if listed.is_none() && !self.d.drawn_at(aim.0, aim.1) {
            return None;
        }
        let (x, y, w, h) = listed.unwrap_or(window);
        let holds = |e: &Element| aim.0 >= e.x && aim.1 >= e.y && aim.0 <= e.x + e.w && aim.1 <= e.y + e.h;
        if aim.0 < x || aim.1 < y || aim.0 > x + w || aim.1 > y + h || all.iter().any(|e| holds(e) && matches!(e.role.as_str(), "AXButton" | "AXLink" | "AXMenuItem" | "AXTextField" | "AXTextArea")) {
            return None;
        }
        self.movers_asked += asks as u32;
        let (start, age) = (clock::now(), clock::since(seen).as_secs_f64());
        let mut looks = Vec::new();
        for i in 0..3 {
            let due = Duration::from_millis(100 * i);
            clock::rest(due.saturating_sub(clock::since(start)));
            looks.push((clock::since(start).as_secs_f64(), self.d.grab().ok()?));
        }
        let s = looks[0].1.w as f64 / pw;
        let area = [x * s, y * s, w * s, h * s].map(|v| v.max(0.0) as usize);
        let late = clock::since(start).as_secs_f64() - looks[2].0;
        let now = crate::chase::where_now([&looks[0].1, &looks[1].1, &looks[2].1], [looks[0].0, looks[1].0, looks[2].0], area, (aim.0 * s, aim.1 * s), age, late + PRESS_TAKES, s)?;
        let now = ((now.0 / s).clamp(x, x + w), (now.1 / s).clamp(y, y + h));
        if listed.is_none() && !self.d.drawn_at(now.0, now.1) {
            return None;
        }
        Some((now.0 / pw * 1000.0, now.1 / ph * 1000.0))
    }

    /// Where a local player looks: the window its keys go to, not the whole
    /// screen, where a clock or another window's caret passes for the game.
    pub(super) fn game_window(&mut self, front: &str) -> (f64, f64, f64, f64) {
        let (pw, ph) = self.points;
        let w = self.d.front_window().or_else(|| self.d.app_windows(front).first().copied());
        w.map(|w| {
            let (x, y) = (w[0].max(0.0), w[1].max(0.0));
            (x, y, (w[0] + w[2]).min(pw) - x, (w[1] + w[3]).min(ph) - y)
        })
        .filter(|w| w.2 > 0.0 && w.3 > 0.0)
        .unwrap_or((0.0, 0.0, pw, ph))
    }
    pub(super) fn remember_game(&mut self, call: &FnCall) {
        let place = self.place();
        if let Ok(mut l) = LAST.lock() {
            *l = Some(Last { at: Instant::now(), place, call: call.clone() });
        }
    }

    /// "Ván nữa", "again" right after a game in the same window: the same
    /// player again at once, with nothing asked of a model.
    pub(super) fn play_again(&mut self, words: &str) -> Result<Option<(Outcome, String)>> {
        if self.choice == Choice::Off || self.cfg.mode != Mode::Act || !game::again(words) {
            return Ok(None);
        }
        let place = self.place();
        let call = LAST.lock().ok().and_then(|l| l.as_ref().filter(|l| l.at.elapsed() < Duration::from_secs(1800) && l.place == place).map(|l| l.call.clone()));
        let Some(mut call) = call else { return Ok(None) };
        let Some(args) = call.args.as_object_mut() else { return Ok(None) };
        // The game is over: it starts with the key that started it, or for
        // one-key games with that key.
        if call.name != "flyer" && args.get("start_key").and_then(Value::as_str).is_none_or(str::is_empty) {
            let key = args.get("jump_key").or_else(|| args.get("key")).and_then(Value::as_str).unwrap_or(if call.name == "tapper" { "" } else { "space" }).to_string();
            if key.is_empty() {
                return Ok(None);
            }
            args.insert("start_key".into(), json!(key));
        }
        match game::rounds(words) {
            Some(n) => args.insert("games".into(), json!(n)),
            None => args.remove("games"),
        };
        call.id = "again".into();
        self.set_game(true);
        self.t.actions += 1;
        let r = self.execute(&call, 0.0)?;
        self.set_game(false);
        Ok(Some(match r {
            Next::Ok(v) => (Outcome::Done, self.game_summary(&v)),
            Next::Done(s) => (Outcome::Done, s),
            Next::Failed(v) => {
                if let Ok(mut l) = LAST.lock() {
                    *l = None;
                }
                (Outcome::Failed, v["error"].as_str().unwrap_or("not done").to_string())
            }
            Next::End(o, s) => (o, s),
        }))
    }

    /// "Chơi trò này đi" with a game whose kind the first look told: its
    /// player starts at once, without a planner choosing the tool. None: the
    /// planner plays, and `game_miss` says what was tried.
    pub(super) fn play_seen(&mut self, words: &str) -> Result<Option<(Outcome, String)>> {
        let Some((name, key)) = self.player.take() else { return Ok(None) };
        if !self.game || self.cfg.mode != Mode::Act || !game::only_this(words) {
            return Ok(None);
        }
        let mut args = match name.as_str() {
            "runner" => json!({"start_key": key, "jump_key": key}),
            _ => json!({"key": key}),
        };
        if let Some(n) = game::rounds(words) {
            args["games"] = json!(n);
        }
        let call = FnCall { id: "seen".into(), name, args };
        self.t.actions += 1;
        (self.emit)(Event::Step { entry: json!({"action": "first_look", "args": {"player": call.name}, "result": {"ok": true}}) });
        Ok(match self.execute(&call, 0.0)? {
            Next::Ok(v) => {
                self.set_game(false);
                Some((Outcome::Done, self.game_summary(&v)))
            }
            Next::Done(s) => Some((Outcome::Done, s)),
            Next::End(o, s) => Some((o, s)),
            Next::Failed(v) => {
                self.game_miss = Some(format!("{} was tried with {} and did not work here: {}. Look what kind of game it is and choose again.", call.name, call.args, v["error"].as_str().unwrap_or("not done")));
                None
            }
        })
    }

    /// The answer to a request that may be the switch or a game to open.
    pub(super) fn which_game(&self) -> String {
        self.tell("Bạn muốn bật tắt Game mode, hay mở một trò chơi? Hãy nói “bật chế độ game”, “tắt chế độ game” hoặc tên trò chơi.", "Do you mean Game mode, or a game to open? Say “turn game mode on”, “turn game mode off” or the game's name.")
    }

    /// Spoken words that are Game mode's switch or ask for another round.
    pub(super) fn spoken_game(&mut self, words: &str) -> Result<Option<(Outcome, String)>> {
        if let Some(c) = game::command(words) {
            (self.emit)(Event::Heard { text: words.trim().into(), done: true, command: Some(words.trim().trim_end_matches(['.', '!']).into()), task: true, why: None });
            return Ok(Some((Outcome::Done, self.game_command(c))));
        }
        if game::unclear(words) {
            (self.emit)(Event::Heard { text: words.trim().into(), done: true, command: None, task: true, why: None });
            return Ok(Some((Outcome::NeedsYou, self.which_game())));
        }
        let r = self.play_again(words)?;
        if r.is_some() {
            (self.emit)(Event::Heard { text: words.trim().into(), done: true, command: None, task: true, why: None });
        }
        Ok(r)
    }

    /// The local player stopped before the game was over. The keys are up.
    pub(super) fn game_left(&mut self, hands: Hands, so_far: Value) -> Next {
        if self.ctl.stopped() {
            Next::End(Outcome::Stopped, "Stopped".into())
        } else if hands == Hands::User {
            let vi = self.cfg.language.starts_with("vi");
            Next::End(Outcome::Stopped, if vi { "Bạn đã cầm lái, nên mình ngừng chơi." } else { "You took over, so I stopped playing." }.into())
        } else if hands == Hands::Front {
            Next::Ok(json!({"ok": true, "so_far": so_far, "note": "play stopped because another app or a macOS dialog came to the front; the keys are up. A macOS dialog is the user's to answer: call ask_user"}))
        } else {
            Next::Ok(json!({"ok": true, "so_far": so_far, "note": "the user spoke, so play stopped; the keys are up"}))
        }
    }

    fn game_summary(&self, v: &Value) -> String {
        let vi = self.cfg.language.starts_with("vi");
        let list = v["games"].as_array().or_else(|| v["result"].as_array()).cloned().unwrap_or_default();
        let secs = list.last().and_then(|g| g["seconds_survived"].as_f64()).or_else(|| v["result"]["seconds"].as_f64());
        match (secs, list.len()) {
            (Some(s), 0 | 1) => if vi { format!("Đã chơi xong một ván, {s:.0} giây.") } else { format!("Played one round, {s:.0} seconds.") },
            (_, n) if n > 1 => if vi { format!("Đã chơi xong {n} ván.") } else { format!("Played {n} rounds.") },
            _ => if vi { "Đã chơi xong một ván.".into() } else { "Played one round.".into() },
        }
    }

    /// The game's tools and rules, or the ordinary ones. The planner gets
    /// them with its next connection.
    pub(super) fn set_game(&mut self, on: bool) {
        if self.game == on {
            return;
        }
        self.game = on;
        std::mem::swap(&mut self.policy, &mut self.other_policy);
        self.web_on = !on && self.web_ok;
        self.reflex_box = None;
        (self.emit)(Event::GameMode { active: on, choice: self.choice, changed: false });
    }

    /// A key of a game that the planner plays by hand: the board is watched
    /// for a moment, and where one of the local players fits it, that one
    /// plays. None: the key is pressed as asked.
    pub(super) fn plays_itself(&mut self, call: &FnCall) -> Result<Option<Next>> {
        use crate::boards::{Board, recognise};
        if !matches!(call.name.as_str(), "key" | "hold_key") || self.game || self.boards_seen >= 2 || self.cfg.mode != Mode::Act || self.choice == Choice::Off || !self.asks_to_play() || self.private().is_some() {
            return Ok(None);
        }
        let key = call.args["combo"].as_str().unwrap_or("").trim().to_lowercase();
        let front = self.d.front_app().unwrap_or_default();
        if !matches!(key.as_str(), "left" | "right" | "up" | "down" | "space" | "a" | "d" | "w" | "s") || is_terminal(&front) || self.d.focused().is_some_and(|e| crate::target::editable(&e)) {
            return Ok(None);
        }
        self.boards_seen += 1;
        let window = self.game_window(&front);
        let area = canvas_in(&self.d.elements(), window).unwrap_or(window);
        let ctl = self.ctl;
        let mut host = crate::runner::DesktopHost::new(&mut *self.d);
        let hands = host.hands();
        let board = recognise(&mut host, area, &|| ctl.stopped() || ctl.has_said() || hands.get() != Hands::Off);
        drop(host);
        let Some(board) = board else { return Ok(None) };
        // The rules on the page name the keys.
        let rules = self.d.answer_texts().iter().map(|e| format!("{} {}", e.name, e.value)).collect::<Vec<_>>().join(" ").to_lowercase();
        let space = rules.contains("space") || rules.contains("phím cách");
        let letters = matches!(key.as_str(), "a" | "d" | "w" | "s");
        let (name, args) = match board {
            Board::Falling => {
                let drop = if space { "space" } else if letters { "s" } else { "down" };
                ("stack", json!({"keys": format!("{},{drop}", if letters { "a,d,w" } else { "left,right,up" }), "seconds": 150}))
            }
            Board::Bubbles => {
                let shoot = if matches!(key.as_str(), "up" | "space" | "w") { key.as_str() } else if space { "space" } else if letters { "w" } else { "up" };
                ("aim", json!({"keys": format!("{},{shoot}", if letters { "a,d" } else { "left,right" }), "seconds": 150}))
            }
            Board::Worm => {
                self.game_told = true;
                self.set_game(true);
                return Ok(Some(Next::Failed(json!({"ok": false, "error": "not pressed: a worm that never stops goes from cell to cell here, and an answer of yours comes too late for its turns. Game mode is on now: call steer with target_color = the colour of what it must reach, count = how many if the goal says so, and start_button if the game is over. The Mac then steers it by itself"}))));
            }
        };
        self.set_game(true);
        let play = FnCall { id: call.id.clone(), name: name.into(), args };
        match self.execute(&play, 0.0)? {
            Next::Ok(mut v) => {
                self.game_told = true;
                v["played_by"] = json!(format!("the Mac's own player instead of that key: this is a game for {name}. Game mode is on now. Where the goal is not reached yet, call {name} again with start_button; press no keys by hand"));
                Ok(Some(Next::Ok(v)))
            }
            Next::Failed(_) => {
                self.set_game(false);
                Ok(None)
            }
            end => Ok(Some(end)),
        }
    }

    /// Whether these words, with the screen as it is, are played in Game
    /// mode. Always on needs only the words; Auto looks at the screen too.
    pub(super) fn game_wanted(&mut self, words: &str) -> bool {
        if self.game || self.cfg.mode != Mode::Act || !game::may_be_play(words) {
            return self.game;
        }
        match self.choice {
            Choice::Off => false,
            c => {
                let seen = game_seen(self.cfg, self.d, words);
                self.player = seen.player;
                c == Choice::On || seen.game >= 0.5
            }
        }
    }

    /// Carry out "turn game mode on/off". Off in the middle of a game ends
    /// the task; the keys are free by then.
    pub(super) fn game_command(&mut self, c: Choice) -> String {
        self.choice = c;
        if c == Choice::Off {
            self.set_game(false);
        }
        (self.emit)(Event::GameMode { active: self.game, choice: c, changed: true });
        said(c, self.cfg.language.starts_with("vi")).into()
    }

    /// Of what the user said while the task runs, the switches of Game mode
    /// are carried out here. Some: the task ends.
    pub(super) fn game_said(&mut self) -> Result<Option<(Outcome, String)>> {
        let said = self.ctl.take_said();
        let mut end = None;
        for t in said {
            match game::command(&t) {
                Some(c) => {
                    let playing = self.game;
                    let text = self.game_command(c);
                    if c == Choice::Off && playing {
                        end = Some((Outcome::Done, text));
                    }
                }
                // "Ván nữa" while the planner still reads the score: at once,
                // the same as after the task.
                None if self.game && end.is_none() && game::again(&t) => match self.play_again(&t)? {
                    Some(r) => end = Some(r),
                    None => self.ctl.say(&t),
                },
                None => self.ctl.say(&t),
            }
        }
        Ok(end)
    }
}

pub(super) fn said(c: Choice, vi: bool) -> &'static str {
    match (c, vi) {
        (Choice::On, true) => "Đã bật Game mode. Nói \"chơi đi\" để chơi trò đang mở.",
        (Choice::Off, true) => "Đã tắt Game mode.",
        (Choice::Auto, true) => "Game mode: tự động.",
        (Choice::On, false) => "Game mode is on. Say \"play this\" to play the game in front.",
        (Choice::Off, false) => "Game mode is off.",
        (Choice::Auto, false) => "Game mode: automatic.",
    }
}

/// Whether the request is to play a real-time game that is on the screen, and
/// which local player suits it (Gemini Decision 2 on the words and the screen, about 0.5 s).
/// OXIDIVE_AUTO_GAME=0 turns it off.
pub(super) fn game_seen(cfg: &TaskConfig, d: &mut dyn Desktop, words: &str) -> crate::decision::GameSeen {
    let none = crate::decision::GameSeen::default();
    if std::env::var("OXIDIVE_AUTO_GAME").is_ok_and(|v| v.trim() == "0") {
        return none;
    }
    let Some(key) = cfg.decision_key.clone().or_else(|| cfg.key.clone()).or_else(|| std::env::var("GEMINI_API_KEY").ok()).filter(|k| !k.is_empty()) else { return none };
    let url = std::env::var("OXIDIVE_DECISION_URL").unwrap_or_else(|_| crate::decision::URL.to_string());
    let Some(jpeg) = d.grab().ok().and_then(|f| vision::encode_jpeg(&f, None, 1024, 70).ok()) else { return none };
    match crate::decision::realtime_game(&url, &key, &jpeg, words) {
        Ok(g) => g,
        Err(e) => {
            eprintln!("game check: {e:#}");
            none
        }
    }
}
