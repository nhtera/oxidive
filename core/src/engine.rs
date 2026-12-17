//! One task, end to end: the model plans from a screenshot, the Mac finds
//! and checks each named target, the safety gate decides, the action runs,
//! the screen settles, and the model gets the result with a fresh look.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Result;
use serde_json::{Value, json};

use crate::desktop::Desktop;
use crate::live::{self, FnCall, Live, Session};
use crate::protocol::{Event, Mode, Outcome, Receipt, State, TaskConfig, UndoStep};
use crate::safety::{self, Verdict};
use crate::settle::{Policy, ms, wait_settled_masked};
use crate::target::{Element, Resolved, match_score, resolve};
use crate::vision;

/// What the shell can do to a running task. Shared between the command
/// reader and the task thread.
pub struct Control {
    stop: AtomicBool,
    pause: AtomicBool,
    hold: Mutex<Option<bool>>,
    said: Mutex<Vec<String>>,
    /// A spoken task's audio, base64 chunks, and whether the talk key is up.
    audio: Mutex<(Vec<String>, bool)>,
    pub own_rects: Arc<Mutex<Vec<[f64; 4]>>>,
}

impl Control {
    pub fn new(own_rects: Arc<Mutex<Vec<[f64; 4]>>>) -> Self {
        Self { stop: AtomicBool::new(false), pause: AtomicBool::new(false), hold: Mutex::new(None), said: Mutex::new(Vec::new()), audio: Mutex::new((Vec::new(), false)), own_rects }
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
    /// The user's voice for a spoken task, as it arrives.
    pub fn push_audio(&self, chunk: String) {
        if let Ok(mut a) = self.audio.lock() {
            a.0.push(chunk);
        }
    }
    /// The talk key came up: the spoken task is complete.
    pub fn end_audio(&self) {
        if let Ok(mut a) = self.audio.lock() {
            a.1 = true;
        }
    }
    fn take_audio(&self) -> (Vec<String>, bool) {
        self.audio.lock().map(|mut a| (std::mem::take(&mut a.0), a.1)).unwrap_or_default()
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
    pub fn pause(&self) {
        self.pause.store(true, Ordering::SeqCst);
    }
    pub fn resume(&self) {
        self.pause.store(false, Ordering::SeqCst);
    }
    fn paused(&self) -> bool {
        self.pause.load(Ordering::SeqCst)
    }
    pub fn answer_hold(&self, go: bool) {
        if let Ok(mut h) = self.hold.lock() {
            *h = Some(go);
        }
    }
    fn take_hold(&self) -> Option<bool> {
        self.hold.lock().ok().and_then(|mut h| h.take())
    }
    pub fn say(&self, text: &str) {
        if let Ok(mut s) = self.said.lock() {
            s.push(text.to_string());
        }
    }
    fn take_said(&self) -> Vec<String> {
        self.said.lock().map(|mut s| std::mem::take(&mut *s)).unwrap_or_default()
    }
    fn own_rects(&self) -> Vec<[f64; 4]> {
        self.own_rects.lock().map(|r| r.clone()).unwrap_or_default()
    }
}

/// Where the planner lives: Google, or a local stand-in.
pub struct Planner {
    pub url: String,
    pub key: Option<String>,
}

const SYSTEM: &str = "You operate the user's Mac through tools. Never describe what you will do: call tools at once. \
When several next steps are already certain, call them together in order in one reply. \
For click, label is the visible name of the control exactly as shown, and x, y are your best guess of its centre on a 0-999 grid over the screenshot. \
After your tools run you receive the results and a fresh screenshot. If a click was refused, read what is there and choose again. \
Results say what is in front now (in_front_now, front_changed_from) and what a field now reads (field_now_reads): trust them to tell whether a window or dialog closed or a name was typed right, and do only what the task asks, nothing more. \
To report text the user asked for (a title, a result, a number), read it with read_text rather than from the screenshot. \
In a Save or Open dialog, choose the folder with cmd+shift+g, type its full path (~ is fine) and press return; then put the name in the name field with type_text and replace true, and press return. \
If an action was held and the user said no, do not try it another way: call done and say so. \
If a result carries user_adds, the user has added to the task: follow it. If it carries notes_for_this_app, follow those notes while in that app. \
If the screen has not changed yet, call wait. Call done with a short summary as soon as the request is complete, or when you cannot proceed. \
Never type passwords or one-time codes: when a step needs one, or a choice only the user can make, call ask_user and continue after they finish. \
To start or switch to an app use open_app, not Spotlight. If what you need is not visible, scroll the list or page that should hold it, naming a visible control inside that list as the scroll label, by 5 to 20 steps (each step is about 5% of the list). \
To read a setting, read its value from visible_controls; never click a slider, switch, checkbox or pop-up unless the user asked to change that setting. \
In Guide mode, show each step with draw (circle, arrow or highlight, with a short note) and then click it the way the user would; the user does the clicking. \
Each look comes with frontmost_app and visible_controls, the names Accessibility reports for what is on screen (with = value for the state of sliders, switches, checkboxes and pop-ups; 1 means on): for click, use one of those names as the label whenever one fits; the point only breaks ties. If a click is refused, pick another name from the list.";

const GAME: &str = " GAME MODE: the screen is a real-time game that never stops moving, and each of your looks takes about a second, too slow to react to it. \
Do not try to time single key presses against moving obstacles. For anything that needs a reaction, call reflex with the player's colour (player_color) so the Mac finds the player itself and watches the space just ahead of it, and the key to press. With player_color it runs until the game stops moving (game over), up to 5 minutes, so leave seconds out. Pass start_key (the key that starts the game) so the game starts and is watched in the same step. \
The Mac then presses the key every time something enters the box, much faster than you can; afterwards you get a fresh look and the counts. \
If the player died, call reflex again with start_key set to the key that restarts the game (never restart with a separate key press first: the game would run while you think), adjusting: raise ahead if it died with presses too late, lower it if too early. \
Your last reflex box is drawn in magenta on later screenshots: check it sits where obstacles pass, just ahead of the player and not over the ground line, and correct it. \
Use hold_key to hold a key down for a time (to move or steer). Keep calling reflex until the user's goal is reached or the user stops you.";

pub fn declarations() -> Value {
    declarations_for(false)
}

/// The tools, with the game tools when `game` is on.
pub fn declarations_for(game: bool) -> Value {
    let mut v = base_declarations();
    if game {
        let (i, s) = (json!({"type": "INTEGER"}), json!({"type": "STRING"}));
        let f = |name: &str, desc: &str, props: Value, req: &[&str]| {
            json!({"name": name, "description": desc, "behavior": "BLOCKING", "parameters": {"type": "OBJECT", "properties": props, "required": req}})
        };
        if let Some(a) = v.as_array_mut() {
            a.push(f("reflex", "Real-time games: watch a box on screen and press key every time something enters it, locally and fast, for seconds (1 to 30; with player_color up to 300 and it ends by itself when the game stops moving, so leave seconds out). Best: give player_color (the colour of the character you control, such as red or #c0392b) and the Mac finds the player and watches the space just ahead of it: direction (right, left, up, down; default right, where obstacles come from), ahead = gap in points between the player and the box (default 20; larger if jumps come too late), reach = box length in points (default 100). start_key presses that key first (start or restart the game) and begins watching at once: use it whenever the game is not running yet or is over, so it never runs unwatched. Otherwise give the box as x, y, w, h on the 0-999 grid. hold_ms holds the key (0 = tap). fill is the share of the box that must be covered (default 0.04). cooldown_ms ignores the box after each press (default 250).",
                json!({"start_key": s, "player_color": s, "direction": s, "ahead": i, "reach": i, "x": i, "y": i, "w": i, "h": i, "key": s, "seconds": i, "hold_ms": i, "fill": {"type": "NUMBER"}, "cooldown_ms": i}), &["key"]));
            a.push(f("hold_key", "Hold a key down for ms milliseconds (up to 5000), for example an arrow to move in a game.", json!({"combo": s, "ms": i}), &["combo", "ms"]));
        }
    }
    v
}

fn system_for(game: bool) -> String {
    if game { format!("{SYSTEM}{GAME}") } else { SYSTEM.to_string() }
}

fn base_declarations() -> Value {
    let f = |name: &str, desc: &str, props: Value, req: &[&str]| {
        json!({"name": name, "description": desc, "behavior": "BLOCKING", "parameters": {"type": "OBJECT", "properties": props, "required": req}})
    };
    let (i, s) = (json!({"type": "INTEGER"}), json!({"type": "STRING"}));
    json!([
        f("click", "Click a control. count 2 double-clicks (open a file or folder in Finder, select a word); button right opens its context menu.",
          json!({"label": s, "x": i, "y": i, "count": i, "button": {"type": "STRING", "enum": ["left", "right"]}}), &["label", "x", "y"]),
        f("drag", "Drag from one control to another: move a file into a folder or the Trash, a window by its title bar, a slider's knob, or select text from its first word (label) to its last (to_label).",
          json!({"label": s, "x": i, "y": i, "to_label": s, "to_x": i, "to_y": i}), &["label", "x", "y", "to_label", "to_x", "to_y"]),
        f("set_value", "Set a slider to a number directly, without dragging: a video or audio timeline (seconds), a scroll position, a volume. label is the slider's name as listed in the visible controls (sliders are listed with = their current value). Changing a setting's slider asks the user first. To find a moment in a video, keep it paused (do not press play), jump through it no more than 1 second at a time, finer (0.25 s) once close, and report only what a screenshot actually showed.",
          json!({"label": s, "x": i, "y": i, "value": {"type": "NUMBER"}}), &["label", "x", "y", "value"]),
        f("read_text", "Read the exact text of a control or result on screen (a result window, a title, a number, a message) instead of reading it off the screenshot. label names it; x, y aim at it.",
          json!({"label": s, "x": i, "y": i}), &["label", "x", "y"]),
        f("type_text", "Type text into the focused field. Set replace to true only to clear a one-line field first (the name in a Save dialog, a search box, a rename); it is ignored in documents and other multi-line text, where text is added at the cursor.", json!({"text": s, "replace": {"type": "BOOLEAN"}}), &["text"]),
        f("key", "Press a key or chord, such as return, escape, cmd+space, cmd+w.", json!({"combo": s}), &["combo"]),
        f("scroll", "Scroll a list or page to reveal more. label is the name of any visible control inside the list or page to scroll (this decides where to scroll); x, y are a rough point. amount is in wheel steps; positive scrolls down, negative up.", json!({"label": s, "x": i, "y": i, "amount": i}), &["label", "amount"]),
        f("open_app", "Launch an app by its name, or bring it to the front if it is already open. Faster and surer than Spotlight.", json!({"name": s}), &["name"]),
        f("open_url", "Open an http or https address in the default browser.", json!({"url": s}), &["url"]),
        f("draw", "Draw on the screen to show the user something, without acting: circle, arrow (pointing at it) or highlight the control named label, with a short note. Use it in Guide mode and whenever the user asks where something is. clear removes earlier drawings first.",
          json!({"shape": {"type": "STRING", "enum": ["circle", "arrow", "highlight"]}, "label": s, "x": i, "y": i, "note": s, "clear": {"type": "BOOLEAN"}}), &["shape", "label"]),
        f("ask_user", "Hand over to the user for something only they can do, such as signing in, entering a code, or answering a question or choice. The run waits until they press Continue; any words they typed come back as user_says.", json!({"question": s}), &["question"]),
        f("wait", "Wait for the screen to change.", json!({"why": s}), &[]),
        f("done", "The request is complete, or cannot be completed.", json!({"summary": s}), &["summary"]),
    ])
}

/// A Gemini Live session opened ahead of time (when the command bar opens),
/// so the next task skips the connection and setup. Used once, and only
/// for the same address and model, within 30 s (an idle session may close).
static PREWARMED: Mutex<Option<(Instant, String, String, Box<dyn Session>)>> = Mutex::new(None);

pub fn prewarm(planner: &Planner, model: &str) {
    if !planner.url.starts_with("ws") {
        return;
    }
    if let Ok(g) = PREWARMED.lock() {
        if g.as_ref().is_some_and(|(at, u, m, _)| at.elapsed() < Duration::from_secs(25) && *u == planner.url && m == model) {
            return;
        }
    }
    let setup = live::setup_message(model, SYSTEM, declarations(), None);
    if let Ok(live) = Live::connect(&planner.url, planner.key.as_deref(), &setup) {
        if let Ok(mut g) = PREWARMED.lock() {
            if let Some((_, _, _, old)) = g.replace((Instant::now(), planner.url.clone(), model.to_string(), Box::new(live))) {
                old.close();
            }
        }
    }
}

fn take_prewarmed(url: &str, model: &str) -> Option<Box<dyn Session>> {
    let (at, u, m, s) = PREWARMED.lock().ok()?.take()?;
    if at.elapsed() < Duration::from_secs(30) && u == url && m == model {
        Some(s)
    } else {
        s.close();
        None
    }
}

/// Processes that only show a dialog for another app (privacy prompts,
/// alerts): closing them should hand the screen back to that app.
fn is_helper(app: &str) -> bool {
    app.ends_with("ViewService") || matches!(app, "UserNotificationCenter" | "CoreServicesUIAgent" | "SecurityAgent" | "universalAccessAuthWarn" | "Shortcuts Events")
}

/// Apps whose controls ignore Accessibility presses and typed values
/// (their editors are custom views): background mode uses real input there.
fn needs_real_input(app: &str) -> bool {
    matches!(app, "Shortcuts" | "iPhone Mirroring")
}

/// How to work apps whose controls do not explain themselves, learned from
/// runs that went wrong.
fn builtin_app_notes(app: &str) -> Option<&'static str> {
    match app {
        "Shortcuts" => Some("Facts about the shortcut editor: the action library is on the right with its own search field; a single click only selects an action, a double-click (or a drag into the editor) adds it. A new action's parameters hold sample values (a sample URL): click the value, press cmd+a, type the new one, press return, all four in one reply. Likewise search the library and add the action in one reply (click the search field, type the name, double-click the result). The shortcut's name is the field named Shortcut Name (Editor) at the top; Oxidive presses return after you type it. Play (cmd+r) runs the shortcut once; its result then shows inside the editor window, below the actions (a Show Result panel with the content), readable with read_text. Read it there; do not run it again. A permission prompt may appear first (allow access to a website)."),
        "iPhone Mirroring" => Some("This window mirrors the user's iPhone: its screen is a picture with no named controls, so click by aiming x, y at the icon or button you see (the label is just what you see). Home screen: cmd+1. App Switcher: cmd+2. Search on the iPhone (Spotlight): cmd+3, then type the app's name and press return; this is the surest way to open an app. Scroll by scroll with a label of what is under it. Type with type_text after tapping a field. If it asks to unlock the iPhone, call ask_user."),
        "QuickTime Player" => Some("Keep the video paused while looking for a moment; move through it with set_value on the timeline slider."),
        _ => None,
    }
}

/// An action that runs something: Run or Play, or cmd+r.
fn is_run(call: &FnCall) -> bool {
    match call.name.as_str() {
        "key" => call.args["combo"].as_str().is_some_and(|c| c.trim().eq_ignore_ascii_case("cmd+r")),
        "click" => call.args["label"].as_str().is_some_and(|l| {
            let l = l.trim().to_lowercase();
            matches!(l.as_str(), "run" | "play" | "run shortcut" | "chạy")
        }),
        _ => false,
    }
}

/// English name of a language code such as vi-VN; None for English or unset.
fn language_name(code: &str) -> Option<&'static str> {
    let c = code.split(['-', '_']).next().unwrap_or("").to_lowercase();
    Some(match c.as_str() {
        "vi" => "Vietnamese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "zh" => "Chinese",
        "fr" => "French",
        "de" => "German",
        "es" => "Spanish",
        "pt" => "Portuguese",
        "it" => "Italian",
        "th" => "Thai",
        "id" => "Indonesian",
        "ru" => "Russian",
        _ => return None,
    })
}

fn opening(cfg: &TaskConfig) -> String {
    let mut s = if cfg.spoken {
        "The user is saying the task out loud right now. Listen, then do it without asking them to repeat it.".to_string()
    } else {
        format!("Task: {}", cfg.task.trim())
    };
    if !cfg.instructions.trim().is_empty() {
        s.push_str(&format!("\nStanding instructions from the user: {}", cfg.instructions.trim()));
    }
    if let Some(name) = language_name(&cfg.language) {
        s.push_str(&format!(
            "\nThe user's language is {name}. Write every answer, summary, question and spoken reply in {name}. \
             Search in {name} too: the words you type into a search box and the query inside a search address \
             (for example a Google search for weather in Hanoi in Vietnamese is google.com/search?q=thời+tiết+Hà+Nội+hôm+nay, not weather+Hanoi). \
             Messages and notes you write for the user are in {name}, unless the task asks for another language \
             or the field needs a fixed value (an address, a file name, a command)."
        ));
    }
    if cfg.mode == Mode::DryRun {
        s.push_str("\nThis is a dry run: call, in one reply, every step you can already see is needed.");
    }
    s
}

/// What happened to one action, for the loop.
enum Next {
    /// Ran (or was answered); go on with the batch.
    Ok(Value),
    /// Did not run; the rest of the batch was planned on a wrong belief.
    Failed(Value),
    Done(String),
    End(Outcome, String),
}

#[derive(Default)]
struct Totals {
    looks: usize,
    actions: usize,
    think: f64,
    find: f64,
    settle: f64,
    refused: usize,
    held: usize,
    unverified: usize,
    undo: Vec<UndoStep>,
    undo_partial: bool,
    reconnects: usize,
}

struct Run<'a> {
    cfg: &'a TaskConfig,
    planner: &'a Planner,
    d: &'a mut dyn Desktop,
    ctl: &'a Control,
    emit: &'a dyn Fn(Event),
    policy: Policy,
    points: (f64, f64),
    scale: f64,
    /// Where we last put the pointer; if it is elsewhere, the user took over.
    pointer: Option<(i32, i32)>,
    refusals: Vec<String>,
    /// The frontmost app's controls from the last look, reused to resolve
    /// clicks when the control is still where it was.
    cached: Vec<crate::target::Element>,
    /// The app in front after the last action (or look). If another app
    /// comes forward on its own (the app quit, a window closed), typing
    /// would land in the wrong place.
    expect_app: Option<String>,
    /// "App: window title" after the last action, to report changes.
    last_front: Option<String>,
    /// A "done" was already questioned once this run.
    done_doubted: bool,
    /// The model was asked once to check every part of the task.
    requirements_checked: bool,
    /// The app the task works in, to return to after a system dialog.
    work_app: Option<String>,
    /// The last action and how many times in a row it changed nothing.
    last_sig: Option<String>,
    /// Game mode: the last reflex box (points), drawn on the next looks so
    /// the planner sees where it really was.
    reflex_box: Option<(f64, f64, f64, f64)>,
    repeats: u32,
    /// The action count when something was last run (Run, Play, cmd+r),
    /// and whether a second run was already questioned once.
    ran_at: Option<usize>,
    rerun_asked: bool,
    /// The screen after the last action and the one before, to tell
    /// whether the app's window changed.
    last_after: Option<crate::vision::Frame>,
    prev_after: Option<crate::vision::Frame>,
    t: Totals,
    start: Instant,
}

fn skipped(why: &str) -> Value {
    json!({"ok": false, "error": format!("not run: {why}")})
}

impl Run<'_> {
    fn state(&self, state: State, text: impl Into<String>) {
        (self.emit)(Event::State { state, text: text.into(), step: self.t.actions, elapsed_ms: self.start.elapsed().as_millis() as u64 });
    }

    fn user_took_over(&mut self) -> bool {
        match (self.pointer, self.d.cursor()) {
            (Some((ex, ey)), Some((cx, cy))) => (ex - cx).abs() > 8 || (ey - cy).abs() > 8,
            _ => false,
        }
    }

    /// Wait while paused. False when the user stopped instead.
    fn wait_paused(&mut self) -> bool {
        self.state(State::Paused, "Paused, you have the mouse");
        loop {
            if self.ctl.stopped() {
                return false;
            }
            if !self.ctl.paused() {
                self.pointer = None;
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Wait for Go or Cancel. `None` when the user stopped the run. A hold
    /// never times out into going ahead.
    /// `sure`: the target was confirmed by name. Only then may the app's
    /// optional countdown go ahead by itself ("confirm"); a hold on a spot
    /// nothing could check ("confirm_unchecked") always waits for the user.
    fn wait_hold(&mut self, text: &str, r: [f64; 4], sure: bool) -> Option<bool> {
        if self.cfg.bypass {
            // Bypass: recorded, shown in the caption, not asked.
            self.t.held += 1;
            self.state(State::Acting, format!("{text} (not asked: bypass is on)"));
            return Some(true);
        }
        self.wait_card(if sure { "confirm" } else { "confirm_unchecked" }, text, r)
    }

    fn wait_card(&mut self, kind: &str, text: &str, r: [f64; 4]) -> Option<bool> {
        self.t.held += 1;
        let _ = self.ctl.take_hold();
        (self.emit)(Event::Hold { kind: kind.to_string(), text: text.to_string(), x: r[0], y: r[1], w: r[2], h: r[3] });
        self.state(State::Holding, text);
        loop {
            if self.ctl.stopped() {
                return None;
            }
            if let Some(go) = self.ctl.take_hold() {
                return Some(go);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Act, then wait for the screen to answer. Returns (changed %, settle ms).
    fn act(&mut self, at: (i32, i32), policy: Policy, f: impl FnOnce(&mut dyn Desktop) -> Result<()>) -> Result<(f64, f64)> {
        let before = self.d.grab()?;
        // Game mode: what moves on its own in the next 30 ms (the game's
        // world) is not the answer to this action, so it is masked.
        let ambient = if self.cfg.game {
            std::thread::sleep(Duration::from_millis(30));
            Some(vision::changed_tiles(&before, &self.d.grab()?))
        } else {
            None
        };
        let t0 = Instant::now();
        f(&mut *self.d)?;
        self.state(State::Settling, "Waiting for the screen");
        let ctl = self.ctl;
        let s = wait_settled_masked(&mut *self.d, &before, t0, at, policy, ambient.as_deref(), &|| ctl.stopped())?;
        let settle = ms(s.total);
        self.t.settle += settle;
        let changed = s.diff.fraction() * 100.0;
        self.prev_after = std::mem::replace(&mut self.last_after, Some(s.after));
        Ok((changed, settle))
    }

    /// Guide mode, a click: wait until the user presses the mouse on the
    /// ringed control (other screen changes do not count), then for the
    /// screen to answer.
    fn wait_for_user_click(&mut self, caption: &str, r: [f64; 4]) -> Result<Value> {
        self.state(State::Acting, format!("Your turn: {caption}"));
        let start = Instant::now();
        let mut seen = self.d.mouse_presses();
        loop {
            if self.ctl.stopped() {
                return Ok(json!({"ok": false, "error": "stopped"}));
            }
            if start.elapsed() > Duration::from_secs(120) {
                return Ok(json!({"ok": false, "error": "the user did not click it within 2 minutes"}));
            }
            let now = self.d.mouse_presses();
            if now != seen {
                seen = now;
                let on = self.d.cursor().is_some_and(|(x, y)| safety::inside(&[[r[0] - 8.0, r[1] - 8.0, r[2] + 16.0, r[3] + 16.0]], x as f64, y as f64));
                if on {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let (changed, _) = self.act((-9999, -9999), self.policy, |_| Ok(()))?;
        Ok(json!({"ok": true, "done_by_user": true, "screen_changed_percent": round1(changed)}))
    }

    /// Guide mode, typing or a key: the user does the step; wait until the screen answers.
    fn wait_for_user(&mut self, caption: &str) -> Result<Value> {
        self.state(State::Acting, format!("Your turn: {caption}"));
        let p = Policy { react: Duration::from_secs(120), timeout: Duration::from_secs(125), near: 0, ..self.policy };
        let (changed, _) = self.act((-9999, -9999), p, |_| Ok(()))?;
        Ok(json!({"ok": true, "done_by_user": changed > 0.0, "screen_changed_percent": round1(changed)}))
    }

    fn refuse(&mut self, label: &str, user_text: String, model_text: String) -> Next {
        self.t.refused += 1;
        (self.emit)(Event::Refused { text: user_text.clone() });
        if self.refusals.iter().any(|l| safety::same_target(l, label)) {
            return Next::End(Outcome::NeedsYou, format!("{user_text}, twice. Can you show me where it is?"));
        }
        self.refusals.push(label.to_string());
        Next::Failed(json!({"ok": false, "error": model_text}))
    }

    fn excluded_app(&mut self) -> Option<String> {
        let app = self.d.front_app()?;
        safety::is_excluded(&app, &self.cfg.excluded_apps).then_some(app)
    }

    /// Ask the local pointing model where `label` is, in a region of the
    /// screen around the model's aim. Returns a click only when a hit test at
    /// the point finds that control by name, or finds no named control that
    /// contradicts it.
    fn point_locally(&mut self, label: &str, aim: (f64, f64)) -> Option<Resolved> {
        let frame = self.d.grab().ok()?;
        let (cw, ch) = (800.0_f64.min(self.points.0), 500.0_f64.min(self.points.1));
        let x0 = (aim.0 - cw / 2.0).clamp(0.0, self.points.0 - cw);
        let y0 = (aim.1 - ch / 2.0).clamp(0.0, self.points.1 - ch);
        let px = |v: f64| (v * self.scale).round().max(0.0) as usize;
        let crop = (px(x0), px(y0), px(cw).min(frame.w - px(x0)), px(ch).min(frame.h - px(y0)));
        let jpeg = vision::encode_jpeg(&frame, Some(crop), 800, 85).ok()?;
        let path = std::env::temp_dir().join(format!("oxidive-point-{}.jpg", std::process::id()));
        std::fs::write(&path, &jpeg).ok()?;
        let (gx, gy) = crate::pointer::point_shared(&self.cfg.pointer_cmd, &path.to_string_lossy(), label)?;
        let (x, y) = (x0 + gx / 1000.0 * cw, y0 + gy / 1000.0 * ch);
        let hit = self.d.element_at(x, y);
        match hit {
            Some(e) if match_score(label, &e.name) > 0 => {
                Some(Resolved::Click { x, y, what: e.describe(), how: "found by the local pointing model, confirmed by Accessibility", verified: true, el: Some(e) })
            }
            Some(e) if !e.name.trim().is_empty() && e.role != "AXGroup" && e.role != "AXWindow" && e.role != "AXScrollArea" => None,
            _ => Some(Resolved::Click { x, y, what: "unnamed control".into(), how: "pointed by the local model", verified: false, el: None }),
        }
    }

    /// What private mode forbids: acting outside the private app's windows,
    /// typing while another app has the keyboard, opening anything else.
    fn private_refusal(&mut self, app: &str, call: &FnCall, a: &Value) -> Option<String> {
        let point = || (a["x"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.1);
        match call.name.as_str() {
            "click" | "scroll" => {
                // A named control of the private app is fine wherever the aim was.
                let label = a["label"].as_str().unwrap_or("");
                if !label.is_empty() && self.cached.iter().any(|e| match_score(label, &e.name) > 0) {
                    return None;
                }
                let (x, y) = point();
                (!self.in_private_app(x, y)).then(|| format!("that point is outside {app}"))
            }
            "drag" => {
                let to = (a["to_x"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.0, a["to_y"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.1);
                let (x, y) = point();
                (!self.in_private_app(x, y) || !self.in_private_app(to.0, to.1)).then(|| format!("the drag starts or ends outside {app}"))
            }
            "type_text" | "key" => {
                let front = self.d.front_app().unwrap_or_default();
                (!front.eq_ignore_ascii_case(app)).then(|| format!("{front} has the keyboard, not {app}; call open_app with {app} first"))
            }
            "open_app" => {
                let name = a["name"].as_str().unwrap_or("");
                (!name.trim().eq_ignore_ascii_case(app)).then(|| format!("only {app} may be opened"))
            }
            "open_url" => Some("opening addresses would show another app".to_string()),
            _ => None,
        }
    }

    /// Find the control named `label` near `aim`: the names seen at the last
    /// look, then a fresh Accessibility search, then the local pointing model.
    /// Also returns the controls searched, for refusal hints.
    fn locate(&mut self, label: &str, aim: (f64, f64), entry: &mut Value) -> (Resolved, Vec<Element>) {
        let under = self.d.element_at(aim.0, aim.1);
        let on_target = under.as_ref().is_some_and(|u| match_score(label, &u.name) > 0);
        // Try the controls seen at the last look first, and keep the
        // answer only if a hit test confirms the control is still there.
        let mut all = Vec::new();
        let mut r = None;
        if !on_target && self.cached.iter().any(|e| match_score(label, &e.name) > 0) {
            let c = resolve(label, aim, under.as_ref(), &self.cached);
            if let Resolved::Click { x, y, el: Some(e), .. } = &c {
                if self.d.element_at(*x, *y).is_some_and(|h| match_score(&e.name, &h.name) > 0 || match_score(label, &h.name) > 0) {
                    r = Some(c);
                }
            }
        }
        let r = match r {
            Some(r) => r,
            None => {
                if !on_target {
                    all = self.d.elements_near(aim.0, aim.1);
                    // A control scrolled out of view has a frame off screen:
                    // clicking there would hit something else.
                    let (sw, sh) = self.points;
                    all.retain(|e| {
                        let (cx, cy) = e.center();
                        cx >= 0.0 && cy >= 0.0 && cx <= sw && cy <= sh
                    });
                }
                resolve(label, aim, under.as_ref(), &all)
            }
        };
        // Accessibility found no control by that name: ask the local
        // pointing model, and trust its point only as far as a hit
        // test at that point agrees.
        let r = match r {
            Resolved::Click { verified: false, .. } | Resolved::Refuse { .. } if !self.cfg.pointer_cmd.is_empty() => {
                let tp = Instant::now();
                let pointed = self.point_locally(label, aim);
                entry["point_ms"] = json!(ms(tp.elapsed()).round());
                match pointed {
                    Some(better) => better,
                    None => r,
                }
            }
            other => other,
        };
        (r, all)
    }

    fn glide(&self, find_ms: f64) {
        let wait = self.cfg.speed.glide_ms() as f64 - find_ms;
        if wait > 0.0 {
            std::thread::sleep(Duration::from_millis(wait as u64));
        }
    }

    fn execute(&mut self, call: &FnCall, think_ms: f64) -> Result<Next> {
        let a = &call.args;
        let mut entry = json!({"action": call.name, "args": a, "think_ms": think_ms.round()});
        // Running something twice repeats what it does (a shortcut that
        // sends a message sends it again). A second run is questioned once:
        // the first one's result is usually already on screen.
        // Closing a window or quitting in another app (cmd+w, cmd+q) can
        // throw away the user's own work: the planner once closed a browser
        // tab that came forward mid-task. Go back with open_app instead.
        if call.name == "key" && self.cfg.mode == Mode::Act {
            let combo = a["combo"].as_str().unwrap_or("").trim().to_lowercase().replace(' ', "");
            if matches!(combo.as_str(), "cmd+w" | "cmd+q" | "cmd+shift+w" | "cmd+option+w") {
                let front = self.d.front_app().unwrap_or_default();
                let work = self.work_app.clone().unwrap_or_default();
                let named = !front.is_empty() && self.cfg.task.to_lowercase().contains(&front.to_lowercase());
                if !front.is_empty() && !work.is_empty() && !front.eq_ignore_ascii_case(&work) && !named {
                    let v = json!({"ok": false, "not_done": format!(
                        "Not closed: {front} is not the app this task works in ({work}) and may hold the user's own work. \
                         Bring {work} back with open_app instead.")});
                    entry["result"] = v.clone();
                    (self.emit)(Event::Step { entry });
                    return Ok(Next::Failed(v));
                }
            }
        }
        let run = is_run(call);
        if run && self.cfg.mode == Mode::Act {
            if let (Some(at), false) = (self.ran_at, self.rerun_asked) {
                self.rerun_asked = true;
                let v = json!({"ok": false, "not_done": format!(
                    "This would run it a second time: it already ran after action {at}, and its result is usually already on screen \
                     (in Shortcuts, inside the editor below the actions). Read it with read_text first. \
                     Only if it truly must run again, call this same action again.")});
                entry["result"] = v.clone();
                (self.emit)(Event::Step { entry });
                return Ok(Next::Failed(v));
            }
        }
        let next = self.execute_inner(call, a, &mut entry)?;
        if run && matches!(next, Next::Ok(_)) {
            // Asked once per task: a run cut short by a permission prompt
            // or a click that missed may truly need another one.
            self.ran_at = Some(self.t.actions);
        }
        if matches!(next, Next::Ok(_)) && self.cfg.mode == Mode::Act {
            // Clicks, keys and opening apps may bring another app forward on
            // purpose, and so may typing a line into Spotlight. An app in
            // front that quit, or typing without Return, never does.
            let now = self.d.front_app();
            let old = self.expect_app.clone().unwrap_or_default();
            let typing = call.name == "type_text";
            let line = typing && a["text"].as_str().is_some_and(|t| t.ends_with('\n'));
            let quit = !old.is_empty() && now.as_deref() != Some(old.as_str()) && !self.d.app_running(&old);
            if !(quit || (typing && !line)) {
                self.expect_app = now;
            }
        }
        let mut next = next;
        // Stuck: the same action three times in a row with the screen not
        // changing. With no action limit, this is what ends a run that goes
        // nowhere.
        if let Next::Ok(v) = &next {
            // A game changes all the time and repeats keys on purpose.
            if !self.cfg.game && !matches!(call.name.as_str(), "wait" | "read_text" | "draw" | "ask_user") {
                let sig = format!("{}{}", call.name, a);
                // "Nothing changed" is judged inside the app's own windows:
                // another app animating (a video, a chat streaming) must not
                // hide that this one is going nowhere.
                let still = v["screen_changed_percent"].as_f64().is_some_and(|c| c < 0.5) || self.window_unchanged();
                if still && self.last_sig.as_deref() == Some(sig.as_str()) {
                    self.repeats += 1;
                } else {
                    self.repeats = 0;
                }
                self.last_sig = Some(sig);
                if self.repeats >= 2 {
                    let what = a["label"].as_str().or(a["combo"].as_str()).unwrap_or(call.name.as_str()).to_string();
                    next = Next::End(Outcome::NeedsYou, format!("I tried {} three times and nothing changed. Can you show me what to do?", safety::short(&what)));
                }
            }
        }
        // Remember the app the task works in after each action of ours.
        if matches!(next, Next::Ok(_)) && self.cfg.mode == Mode::Act && call.name != "open_url" {
            // An app just opened may not be in front yet: wait for it (1 s
            // at most) and record the name the system gives it.
            if call.name == "open_app" {
                let want = a["name"].as_str().unwrap_or("").trim().to_lowercase();
                let t = Instant::now();
                while t.elapsed() < Duration::from_secs(1) {
                    let f = self.d.front_app().unwrap_or_default().to_lowercase();
                    if !want.is_empty() && (f.contains(&want) || want.contains(&f) && !f.is_empty()) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(40));
                }
            }
            if let Some(now) = self.d.front_app().filter(|a| !a.is_empty() && !is_helper(a)) {
                self.work_app = Some(now);
            }
        }
        // What is in front now, read from the system in a few ms: a closed
        // window or dialog shows here without another look at the screen.
        if let Next::Ok(v) = &mut next {
            if self.cfg.mode == Mode::Act && matches!(call.name.as_str(), "click" | "drag" | "key" | "open_app") {
                let app = self.d.front_app().unwrap_or_default();
                let win = self.d.window_title().unwrap_or_default();
                let now = if win.is_empty() { app } else { format!("{app}: {win}") };
                if !now.is_empty() {
                    if self.last_front.as_deref().is_some_and(|l| l != now) {
                        v["front_changed_from"] = json!(self.last_front.clone());
                    }
                    v["in_front_now"] = json!(now.clone());
                    self.last_front = Some(now);
                }
            }
        }
        let result = match &next {
            Next::Ok(v) | Next::Failed(v) => v.clone(),
            Next::Done(s) => json!({"ok": true, "summary": s}),
            Next::End(_, s) => json!({"ok": false, "error": s}),
        };
        entry["result"] = result;
        (self.emit)(Event::Step { entry });
        Ok(next)
    }

    fn execute_inner(&mut self, call: &FnCall, a: &Value, entry: &mut Value) -> Result<Next> {
        let mode = self.cfg.mode;
        // Another app came forward without any action of ours (a closing
        // privacy prompt left Chrome in front of Shortcuts): bring the app
        // the task works in back before acting, so clicks land there.
        if mode == Mode::Act && matches!(call.name.as_str(), "click" | "drag" | "set_value" | "scroll" | "type_text" | "key") && self.private().is_none() {
            let front = self.d.front_app().unwrap_or_default();
            if let Some(work) = self.work_app.clone().filter(|w| !front.is_empty() && !w.eq_ignore_ascii_case(&front) && !is_helper(&front)) {
                if self.d.app_running(&work) && self.d.open_app(&work).is_ok() {
                    std::thread::sleep(Duration::from_millis(250));
                    entry["brought_back_to_front"] = json!(work);
                    self.expect_app = Some(work);
                }
            }
        }
        // Which app the step acted in, so a replay can bring it forward.
        if matches!(call.name.as_str(), "click" | "drag" | "type_text" | "key" | "scroll") {
            entry["app"] = json!(self.d.front_app().unwrap_or_default());
        }
        if let Some(app) = self.private().map(str::to_string) {
            if let Some(why) = self.private_refusal(&app, call, a) {
                return Ok(self.refuse(&call.name, format!("Private mode: {why}"), format!("not done: private mode shares only {app}; {why}")));
            }
        }
        if matches!(call.name.as_str(), "type_text" | "key") && mode == Mode::Act {
            let front = self.d.front_app().unwrap_or_default();
            if let Some(was) = self.expect_app.clone().filter(|w| !w.is_empty() && !front.is_empty() && *w != front) {
                self.expect_app = Some(front.clone());
                return Ok(self.refuse(
                    "keyboard focus",
                    format!("{was} is no longer in front ({front} is): I stopped typing"),
                    format!("not typed: {was} was in front, but now {front} is (it quit or a window closed on its own). Nothing was typed. Look at the screen again and decide whether to reopen {was}."),
                ));
            }
        }
        if matches!(call.name.as_str(), "click" | "drag" | "set_value" | "type_text" | "key") && mode == Mode::Act {
            if let Some(app) = self.excluded_app() {
                let label = a["label"].as_str().unwrap_or(&call.name).to_string();
                return Ok(self.refuse(&label, format!("{app} is on your excluded list"), format!("not done: {app} is excluded by the user; Oxidive does not act in it")));
            }
        }
        match call.name.as_str() {
            "click" => {
                let label = a["label"].as_str().unwrap_or("").to_string();
                let aim = (a["x"].as_f64().unwrap_or(0.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(0.0) / 1000.0 * self.points.1);
                let right = a["button"].as_str() == Some("right");
                let count = a["count"].as_u64().unwrap_or(1).clamp(1, 3) as u32;
                let t = Instant::now();
                let (r, all) = self.locate(&label, aim, entry);
                let find = ms(t.elapsed());
                self.t.find += find;
                entry["find_ms"] = json!((find * 10.0).round() / 10.0);
                let (x, y, what, how, verified, el) = match r {
                    Resolved::Refuse { there } => {
                        entry["refused"] = json!(there);
                        let hint = nearby_names(&all, aim, 15);
                        return Ok(self.refuse(
                            &label,
                            format!("I can't find {label} here"),
                            format!("not clicked: that point is on {there}, and no control named {label:?} was found. Named controls nearby: {hint}. Use one of these names exactly, or look at the screenshot again."),
                        ));
                    }
                    Resolved::Click { x, y, what, how, verified, el } => (x, y, what, how, verified, el),
                };
                if safety::inside(&self.ctl.own_rects(), x, y) {
                    return Ok(self.refuse(&label, "That is Oxidive's own control".into(), "not clicked: that is Oxidive's own control, which only the user can press".into()));
                }
                let (name, role, rect) = match &el {
                    Some(e) => (e.name.clone(), e.role.clone(), [e.x, e.y, e.w, e.h]),
                    None => (String::new(), String::new(), [x - 12.0, y - 12.0, 24.0, 24.0]),
                };
                let shown = safety::short(if name.is_empty() { &label } else { &name });
                let mut verdict = safety::click_verdict(&label, &name, &role, verified, self.cfg.strict);
                if self.cfg.confirm_all && verdict == Verdict::Free {
                    verdict = Verdict::Hold(format!("Click “{shown}”"));
                }
                if let Verdict::Refuse(why) = &verdict {
                    return Ok(self.refuse(&label, format!("I won't click {shown}: {why}"), format!("not clicked: {why}")));
                }
                if !verified {
                    self.t.unverified += 1;
                }
                entry["target"] = json!({"x": x.round(), "y": y.round(), "what": what, "how": how, "verified": verified, "aim_off_by": ((x - aim.0).powi(2) + (y - aim.1).powi(2)).sqrt().round()});
                let caption = match (right, count) {
                    (true, _) => format!("Right-click {shown}"),
                    (false, 2) => format!("Double-click {shown}"),
                    _ => format!("Click {shown}"),
                };
                (self.emit)(Event::Aim { kind: if mode == Mode::Guide { "guide" } else { "click" }.into(), caption: caption.clone(), x: rect[0], y: rect[1], w: rect[2], h: rect[3] });
                match mode {
                    Mode::DryRun => Ok(Next::Ok(json!({"ok": true, "dry_run": true, "would_click": what, "how": how, "verified": verified, "would_hold": matches!(verdict, Verdict::Hold(_))}))),
                    Mode::Guide => Ok(Next::Ok(self.wait_for_user_click(&caption, rect)?)),
                    Mode::Act => {
                        if let Verdict::Hold(text) = &verdict {
                            match self.wait_hold(text, rect, verified) {
                                None => return Ok(Next::End(Outcome::Stopped, "Stopped".into())),
                                Some(false) => return Ok(Next::Failed(json!({"ok": false, "error": "the user said no to this action"}))),
                                Some(true) => {}
                            }
                        } else {
                            self.glide(find);
                        }
                        self.state(State::Acting, caption);
                        let (px, py) = (x.round() as i32, y.round() as i32);
                        let at = ((x * self.scale) as i32, (y * self.scale) as i32);
                        let app = self.d.front_app().unwrap_or_default();
                        // Background: press through Accessibility and leave the
                        // pointer alone; real input only if that is not possible.
                        let background = self.cfg.background && !needs_real_input(&app);
                        let mut by_ax = false;
                        let plain = !right && count == 1;
                        let (changed, settle) = self.act(at, self.policy, |d| {
                            if plain && background && d.ax_press(x, y)? {
                                by_ax = true;
                                return Ok(());
                            }
                            if plain { d.click(px, py) } else { d.click_with(px, py, right, count) }
                        })?;
                        entry["by_accessibility"] = json!(by_ax);
                        // Switches and checkboxes flip back with a second click;
                        // other clicks may change things Undo cannot reach.
                        if plain && matches!(role.as_str(), "AXCheckBox" | "AXSwitch" | "AXRadioButton") {
                            self.t.undo.insert(0, UndoStep::Toggle { app, name: name.clone(), x, y });
                        } else if (count > 1 || changes_something(&role, &name)) && changed > 0.0 {
                            self.t.undo_partial = true;
                        }
                        // Where the pointer really is now (unchanged after a
                        // background press), so this is not taken for the user.
                        self.pointer = if by_ax { self.d.cursor() } else { Some((px, py)) };
                        entry["pointer_after"] = json!(self.d.cursor());
                        entry["settle_ms"] = json!(settle.round());
                        Ok(Next::Ok(json!({"ok": true, "clicked": what, "how": how, "verified": verified, "screen_changed_percent": round1(changed)})))
                    }
                }
            }
            "drag" => {
                let from_label = a["label"].as_str().unwrap_or("").to_string();
                let to_label = a["to_label"].as_str().unwrap_or("").to_string();
                let p = |k: &str, n: f64| a[k].as_f64().unwrap_or(0.0) / 1000.0 * n;
                let (aim, to_aim) = ((p("x", self.points.0), p("y", self.points.1)), (p("to_x", self.points.0), p("to_y", self.points.1)));
                let t = Instant::now();
                let (from, all_from) = self.locate(&from_label, aim, entry);
                let (to, all_to) = self.locate(&to_label, to_aim, entry);
                let find = ms(t.elapsed());
                self.t.find += find;
                entry["find_ms"] = json!((find * 10.0).round() / 10.0);
                let ends = match (from, to) {
                    (Resolved::Click { x, y, verified, el, .. }, Resolved::Click { x: tx, y: ty, verified: tv, el: tel, .. }) => ((x, y, verified, el), (tx, ty, tv, tel)),
                    (Resolved::Refuse { there }, _) => {
                        let hint = nearby_names(&all_from, aim, 15);
                        return Ok(self.refuse(&from_label, format!("I can't find {from_label} here"), format!("not dragged: the start is on {there}, and no control named {from_label:?} was found. Named controls nearby: {hint}.")));
                    }
                    (_, Resolved::Refuse { there }) => {
                        let hint = nearby_names(&all_to, to_aim, 15);
                        return Ok(self.refuse(&to_label, format!("I can't find {to_label} here"), format!("not dragged: the end is on {there}, and no control named {to_label:?} was found. Named controls nearby: {hint}.")));
                    }
                };
                let ((x, y, v1, e1), (tx, ty, v2, e2)) = ends;
                let own = self.ctl.own_rects();
                if safety::inside(&own, x, y) || safety::inside(&own, tx, ty) {
                    return Ok(self.refuse(&from_label, "That is Oxidive's own window".into(), "not dragged: one end is on Oxidive's own window".into()));
                }
                let name_role = |e: &Option<Element>| e.as_ref().map(|e| (e.name.clone(), e.role.clone())).unwrap_or_default();
                let ((n1, r1), (n2, r2)) = (name_role(&e1), name_role(&e2));
                let shown_from = safety::short(if n1.is_empty() { &from_label } else { &n1 });
                let shown_to = safety::short(if n2.is_empty() { &to_label } else { &n2 });
                let caption = format!("Drag {shown_from} to {shown_to}");
                // Either end decides: a slider knob, the Trash, a send button.
                let mut verdict = match safety::click_verdict(&from_label, &n1, &r1, v1, self.cfg.strict) {
                    Verdict::Free => safety::click_verdict(&to_label, &n2, &r2, v2, self.cfg.strict),
                    other => other,
                };
                if let Verdict::Hold(_) = verdict {
                    verdict = Verdict::Hold(caption.clone());
                }
                if self.cfg.confirm_all && verdict == Verdict::Free {
                    verdict = Verdict::Hold(caption.clone());
                }
                if let Verdict::Refuse(why) = &verdict {
                    return Ok(self.refuse(&from_label, format!("I won't drag that: {why}"), format!("not dragged: {why}")));
                }
                if !(v1 && v2) {
                    self.t.unverified += 1;
                }
                entry["target"] = json!({"from": [x.round(), y.round()], "to": [tx.round(), ty.round()], "verified": v1 && v2});
                let rect = e2.as_ref().map(|e| [e.x, e.y, e.w, e.h]).unwrap_or([tx - 12.0, ty - 12.0, 24.0, 24.0]);
                (self.emit)(Event::Aim { kind: if mode == Mode::Guide { "guide" } else { "click" }.into(), caption: caption.clone(), x: rect[0], y: rect[1], w: rect[2], h: rect[3] });
                match mode {
                    Mode::DryRun => Ok(Next::Ok(json!({"ok": true, "dry_run": true, "would_drag": caption, "would_hold": matches!(verdict, Verdict::Hold(_))}))),
                    Mode::Guide => Ok(Next::Ok(self.wait_for_user(&caption)?)),
                    Mode::Act => {
                        if let Verdict::Hold(text) = &verdict {
                            match self.wait_hold(text, rect, v1 && v2) {
                                None => return Ok(Next::End(Outcome::Stopped, "Stopped".into())),
                                Some(false) => return Ok(Next::Failed(json!({"ok": false, "error": "the user said no to this action"}))),
                                Some(true) => {}
                            }
                        } else {
                            self.glide(find);
                        }
                        self.state(State::Acting, caption.clone());
                        let (a0, a1) = ((x.round() as i32, y.round() as i32), (tx.round() as i32, ty.round() as i32));
                        let at = ((tx * self.scale) as i32, (ty * self.scale) as i32);
                        let (changed, settle) = self.act(at, self.policy, |d| d.drag(a0, a1))?;
                        if changed > 0.0 {
                            self.t.undo_partial = true;
                        }
                        self.pointer = Some(a1);
                        entry["settle_ms"] = json!(settle.round());
                        Ok(Next::Ok(json!({"ok": true, "dragged": caption, "verified": v1 && v2, "screen_changed_percent": round1(changed)})))
                    }
                }
            }
            "read_text" => {
                let label = a["label"].as_str().unwrap_or("").to_string();
                let aim = (a["x"].as_f64().unwrap_or(0.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(0.0) / 1000.0 * self.points.1);
                let (r, _) = self.locate(&label, aim, entry);
                let (x, y) = match r {
                    Resolved::Click { x, y, .. } => (x, y),
                    Resolved::Refuse { .. } => aim,
                };
                let here = self.d.text_at(x, y).unwrap_or_default();
                // A label often names only a title; the text worth reading
                // (a result, an article) is a long text elsewhere in the
                // window, which the control list leaves out for length.
                let mut longer: Vec<String> = Vec::new();
                if here.chars().count() < 60 {
                    for e in self.d.elements() {
                        let t = e.name.trim();
                        if t.chars().count() >= 60 && !longer.iter().any(|l| l == t) {
                            longer.push(t.chars().take(1500).collect());
                        }
                        if longer.len() >= 3 {
                            break;
                        }
                    }
                }
                if here.is_empty() && longer.is_empty() {
                    Ok(Next::Failed(json!({"ok": false, "error": format!("no readable text at {label:?}; read it from the screenshot")})))
                } else {
                    let text: String = here.chars().take(3000).collect();
                    Ok(Next::Ok(json!({"ok": true, "text": text, "longer_texts_in_window": longer})))
                }
            }
            "set_value" => {
                let label = a["label"].as_str().unwrap_or("").to_string();
                let value = a["value"].as_f64().unwrap_or(0.0);
                let aim = (a["x"].as_f64().unwrap_or(0.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(0.0) / 1000.0 * self.points.1);
                let t = Instant::now();
                let (r, all) = self.locate(&label, aim, entry);
                let find = ms(t.elapsed());
                self.t.find += find;
                let (x, y, el) = match r {
                    Resolved::Click { x, y, el, verified: true, .. } => (x, y, el),
                    _ => {
                        let hint = nearby_names(&all, aim, 15);
                        return Ok(self.refuse(&label, format!("I can't find the {label} slider"), format!("not set: no slider named {label:?} was found. Named controls nearby: {hint}.")));
                    }
                };
                let name = el.as_ref().map(|e| e.name.clone()).unwrap_or_default();
                let rect = el.as_ref().map(|e| [e.x, e.y, e.w, e.h]).unwrap_or([x - 12.0, y - 12.0, 24.0, 24.0]);
                let caption = format!("Set {} to {value}", if name.is_empty() { &label } else { &name });
                (self.emit)(Event::Aim { kind: if mode == Mode::Guide { "guide" } else { "click" }.into(), caption: caption.clone(), x: rect[0], y: rect[1], w: rect[2], h: rect[3] });
                let playhead = safety::is_playhead(&label) || safety::is_playhead(&name);
                match mode {
                    Mode::DryRun => Ok(Next::Ok(json!({"ok": true, "dry_run": true, "would_set": caption, "would_hold": !playhead}))),
                    Mode::Guide => Ok(Next::Ok(self.wait_for_user(&caption)?)),
                    Mode::Act => {
                        if !playhead || self.cfg.confirm_all {
                            match self.wait_hold(&caption, rect, true) {
                                None => return Ok(Next::End(Outcome::Stopped, "Stopped".into())),
                                Some(false) => return Ok(Next::Failed(json!({"ok": false, "error": "the user said no to this action"}))),
                                Some(true) => {}
                            }
                        }
                        self.state(State::Acting, caption.clone());
                        let at = ((x * self.scale) as i32, (y * self.scale) as i32);
                        let mut now = None;
                        // A player redraws the frame a little after the playhead
                        // moves: wait for a longer quiet spell than usual.
                        let mut policy = self.policy;
                        policy.quiet = policy.quiet.max(Duration::from_millis(400));
                        let (changed, settle) = self.act(at, policy, |d| {
                            now = d.set_value(x, y, value)?;
                            Ok(())
                        })?;
                        entry["settle_ms"] = json!(settle.round());
                        if !playhead && changed > 0.0 {
                            self.t.undo_partial = true;
                        }
                        Ok(match now {
                            Some(v) => Next::Ok(json!({"ok": true, "value_now": v, "screen_changed_percent": round1(changed)})),
                            None => Next::Failed(json!({"ok": false, "error": format!("{label} cannot be set directly; drag its knob or use the arrow keys")})),
                        })
                    }
                }
            }
            "type_text" | "key" => {
                let typing = call.name == "type_text";
                let v = a[if typing { "text" } else { "combo" }].as_str().unwrap_or("").to_string();
                let focused = self.d.focused();
                let mut verdict = if typing { safety::type_verdict(focused.as_ref().map_or("", |e| e.role.as_str()), &v) } else { safety::key_verdict(&v) };
                if self.cfg.confirm_all && verdict == Verdict::Free {
                    verdict = Verdict::Hold(if typing { format!("Type “{}”", v.trim_end()) } else { format!("Press {v}") });
                }
                let label = if typing { "the focused field".to_string() } else { v.clone() };
                if let Verdict::Refuse(why) = &verdict {
                    return Ok(self.refuse(&label, format!("I won't type there: {why}"), format!("not typed: {why}")));
                }
                let caption = if typing { format!("Type “{}”", v.trim_end()) } else { format!("Press {v}") };
                let r = match (&focused, typing) {
                    (Some(e), true) => [e.x, e.y, e.w, e.h],
                    _ => [-1.0, -1.0, 0.0, 0.0],
                };
                (self.emit)(Event::Aim { kind: if mode == Mode::Guide { "guide" } else if typing { "type" } else { "key" }.into(), caption: caption.clone(), x: r[0], y: r[1], w: r[2], h: r[3] });
                match mode {
                    Mode::DryRun => Ok(Next::Ok(json!({"ok": true, "dry_run": true, "would_hold": matches!(verdict, Verdict::Hold(_))}))),
                    Mode::Guide => Ok(Next::Ok(self.wait_for_user(&caption)?)),
                    Mode::Act => {
                        if let Verdict::Hold(text) = &verdict {
                            match self.wait_hold(text, r, true) {
                                None => return Ok(Next::End(Outcome::Stopped, "Stopped".into())),
                                Some(false) => return Ok(Next::Failed(json!({"ok": false, "error": "the user said no to this action"}))),
                                Some(true) => {}
                            }
                        }
                        self.state(State::Acting, caption);
                        let app = self.d.front_app().unwrap_or_default();
                        let window = if typing { self.d.window_title().unwrap_or_default() } else { String::new() };
                        // A key the Mac does not know is the model's mistake, not
                        // the end of the task: tell it and let it choose again.
                        // Replace clears a one-line field only: in a document
                        // (a text area) select-all would wipe what was written.
                        let one_line = focused.as_ref().is_some_and(|e| matches!(e.role.as_str(), "AXTextField" | "AXComboBox" | "AXSearchField"));
                        let replace = typing && a["replace"].as_bool() == Some(true) && one_line;
                        if typing && a["replace"].as_bool() == Some(true) && !one_line {
                            entry["replace_ignored"] = json!("the focused element is not a one-line field");
                        }
                        let background = self.cfg.background && !needs_real_input(&app);
                        let (changed, settle) = match self.act((-9999, -9999), self.policy, |d| {
                            if replace {
                                d.key("cmd+a")?;
                            }
                            // Background typing goes straight into the focused
                            // field; keystrokes only if it will not take it.
                            if typing && background && d.ax_insert(&v)? {
                                return Ok(());
                            }
                            if typing { d.type_text(&v) } else { d.key(&v) }
                        }) {
                            Ok(r) => r,
                            Err(e) => return Ok(Next::Failed(json!({"ok": false, "error": format!("{e:#}")}))),
                        };
                        if typing {
                            // Apps undo a typed run in one step, in the window it went to.
                            self.t.undo.insert(0, UndoStep::Keys { app: app.clone(), combo: "cmd+z".into(), window });
                        } else if safety::risky_key(&v) || v.contains("return") || v.contains("enter") {
                            self.t.undo_partial = true;
                        }
                        entry["settle_ms"] = json!(settle.round());
                        // Shortcuts keeps a new name only after Return.
                        if typing && replace && app == "Shortcuts" && focused.as_ref().is_some_and(|e| e.name.contains("Name")) {
                            let _ = self.d.key("return");
                            entry["pressed_return"] = json!(true);
                        }
                        let mut result = json!({"ok": true, "screen_changed_percent": round1(changed)});
                        // Read a one-line field back, so a name typed after
                        // what was already there ("Untitled.txtnotes") shows.
                        if typing && one_line {
                            // Only when it differs in a way that matters: some fields
                            // (Go to Folder) report just the tail of what was typed,
                            // which would look like a failure and cause retries.
                            if let Some(now) = self.d.focused_value().filter(|t| !t.is_empty() && *t != v && !v.ends_with(t.as_str())) {
                                let shown: String = now.chars().take(160).collect();
                                result["field_now_reads"] = json!(shown);
                            }
                        }
                        Ok(Next::Ok(result))
                    }
                }
            }
            "scroll" => {
                let mut at = (a["x"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.1);
                // Scroll where the named control is, not where the model aimed:
                // its aim can land on another window entirely.
                if let Some(label) = a["label"].as_str().filter(|l| !l.trim().is_empty()) {
                    let best = self
                        .cached
                        .iter()
                        .filter(|e| e.w > 0.0 && e.h > 0.0 && e.x >= 0.0 && e.y >= 0.0 && e.x + e.w <= self.points.0 && e.y + e.h <= self.points.1)
                        .map(|e| (match_score(label, &e.name), e))
                        .filter(|(sc, _)| *sc > 0)
                        .max_by_key(|(sc, _)| *sc);
                    if let Some((_, e)) = best {
                        at = e.center();
                        entry["scrolled_on"] = json!(e.describe());
                    }
                }
                let amount = a["amount"].as_i64().unwrap_or(3).clamp(-30, 30) as i32;
                if safety::inside(&self.ctl.own_rects(), at.0, at.1) {
                    return Ok(Next::Failed(json!({"ok": false, "error": "not scrolled: that point is on Oxidive's own window"})));
                }
                let caption = if amount >= 0 { "Scroll down" } else { "Scroll up" }.to_string();
                (self.emit)(Event::Aim { kind: "scroll".into(), caption: caption.clone(), x: at.0 - 12.0, y: at.1 - 12.0, w: 24.0, h: 24.0 });
                if mode != Mode::Act {
                    return Ok(Next::Ok(json!({"ok": true, "dry_run": mode == Mode::DryRun})));
                }
                self.state(State::Acting, caption);
                let (px, py) = (at.0.round() as i32, at.1.round() as i32);
                let (changed, settle) = self.act((-9999, -9999), self.policy, |d| d.scroll(px, py, amount))?;
                // Scrolling through Accessibility leaves the pointer where it
                // was: remember where it really is, so this is not taken for
                // the user moving the mouse.
                self.pointer = self.d.cursor();
                entry["settle_ms"] = json!(settle.round());
                let mut r = json!({"ok": true, "screen_changed_percent": round1(changed)});
                if let Some(on) = entry.get("scrolled_on") {
                    r["scrolled_the_area_holding"] = on.clone();
                }
                if changed < 0.5 {
                    r["note"] = json!("nothing moved: that area is already at its end, or the label is in a different area; name an item inside the list you mean");
                }
                Ok(Next::Ok(r))
            }
            "open_app" | "open_url" => {
                let app = call.name == "open_app";
                let v = a[if app { "name" } else { "url" }].as_str().unwrap_or("").trim().to_string();
                if app && safety::is_excluded(&v, &self.cfg.excluded_apps) {
                    return Ok(self.refuse(&v, format!("{v} is on your excluded list"), format!("not opened: {v} is excluded by the user")));
                }
                if !app && !(v.starts_with("https://") || v.starts_with("http://")) {
                    return Ok(Next::Failed(json!({"ok": false, "error": "only http and https addresses can be opened"})));
                }
                let caption = if app { format!("Open {v}") } else { format!("Open {v}") };
                (self.emit)(Event::Aim { kind: "open".into(), caption: caption.clone(), x: -1.0, y: -1.0, w: 0.0, h: 0.0 });
                if mode != Mode::Act {
                    return Ok(Next::Ok(json!({"ok": true, "dry_run": mode == Mode::DryRun})));
                }
                self.state(State::Acting, caption);
                let r = self.act((-9999, -9999), Policy { react: Duration::from_secs(3), ..self.policy }, |d| if app { d.open_app(&v) } else { d.open_url(&v) });
                match r {
                    Ok((changed, settle)) => {
                        entry["settle_ms"] = json!(settle.round());
                        Ok(Next::Ok(json!({"ok": true, "screen_changed_percent": round1(changed)})))
                    }
                    Err(e) => Ok(Next::Failed(json!({"ok": false, "error": format!("{e:#}")}))),
                }
            }
            "draw" => {
                // Drawing never acts, so it needs no gate; it still finds the
                // control by name so the ink lands on the real thing.
                let label = a["label"].as_str().unwrap_or("").to_string();
                let aim = (a["x"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.0, a["y"].as_f64().unwrap_or(500.0) / 1000.0 * self.points.1);
                let under = self.d.element_at(aim.0, aim.1);
                let mut all = self.cached.clone();
                if !all.iter().any(|e| match_score(&label, &e.name) > 0) {
                    all = self.d.elements_near(aim.0, aim.1);
                }
                let (sw, sh) = self.points;
                all.retain(|e| {
                    let (cx, cy) = e.center();
                    cx >= 0.0 && cy >= 0.0 && cx <= sw && cy <= sh
                });
                let rect = match resolve(&label, aim, under.as_ref(), &all) {
                    Resolved::Click { el: Some(e), .. } => [e.x, e.y, e.w, e.h],
                    _ => [aim.0 - 30.0, aim.1 - 15.0, 60.0, 30.0],
                };
                let shape = match a["shape"].as_str().unwrap_or("circle") {
                    s @ ("circle" | "arrow" | "highlight") => s.to_string(),
                    _ => "circle".into(),
                };
                let note = a["note"].as_str().unwrap_or("").trim().to_string();
                (self.emit)(Event::Ink { shape, note, x: rect[0], y: rect[1], w: rect[2], h: rect[3], clear: a["clear"].as_bool().unwrap_or(false) });
                Ok(Next::Ok(json!({"ok": true, "drawn_around": [rect[0].round(), rect[1].round(), rect[2].round(), rect[3].round()]})))
            }
            "ask_user" => {
                let q = a["question"].as_str().unwrap_or("Your turn").trim().to_string();
                if mode == Mode::DryRun {
                    return Ok(Next::Ok(json!({"ok": true, "dry_run": true})));
                }
                match self.wait_card("needs_you", &q, [-1.0, -1.0, 0.0, 0.0]) {
                    None => Ok(Next::End(Outcome::Stopped, "Stopped".into())),
                    Some(false) => Ok(Next::End(Outcome::NeedsYou, q)),
                    Some(true) => {
                        // The user had the mouse: forget where we left it.
                        self.pointer = None;
                        let reply = self.ctl.take_said().join(" ");
                        let mut r = json!({"ok": true, "note": "the user says they are done; look at the new screenshot before going on"});
                        if !reply.is_empty() {
                            r["user_says"] = json!(reply);
                        }
                        Ok(Next::Ok(r))
                    }
                }
            }
            "wait" => {
                if mode == Mode::DryRun {
                    return Ok(Next::Ok(json!({"ok": true, "dry_run": true})));
                }
                let (changed, settle) = self.act((-9999, -9999), self.policy, |_| Ok(()))?;
                entry["settle_ms"] = json!(settle.round());
                Ok(Next::Ok(json!({"ok": true, "screen_changed_percent": round1(changed)})))
            }
            "done" => {
                let summary = a["summary"].as_str().unwrap_or("").to_string();
                // Before a multi-step task ends, have the model check each
                // part of the request against the screen, once. Tasks that
                // drop a step (a value left at its sample, a name not saved,
                // an answer not read) are caught here, whatever the app.
                if mode == Mode::Act && self.t.actions >= 5 && !self.requirements_checked {
                    self.requirements_checked = true;
                    return Ok(Next::Failed(json!({"ok": false, "error": "not finished yet: first check the task part by part. For each thing the user asked for (every value, name, setting, file and answer), confirm it on the current screen or with read_text. Do whatever is missing, then call done again, giving the answer the user asked for in the summary."})));
                }
                if let Some(why) = self.doubt_done(&summary, entry) {
                    return Ok(Next::Failed(json!({"ok": false, "error": why})));
                }
                Ok(Next::Done(summary))
            }
            "hold_key" if self.cfg.game => {
                let combo = a["combo"].as_str().unwrap_or("").to_string();
                let held = a["ms"].as_u64().unwrap_or(200).clamp(10, 5000);
                if let Verdict::Refuse(why) | Verdict::Hold(why) = safety::key_verdict(&combo) {
                    return Ok(Next::Failed(json!({"ok": false, "error": format!("not in game mode: {why}")})));
                }
                (self.emit)(Event::Aim { kind: "key".into(), caption: format!("Hold {combo}"), x: -1.0, y: -1.0, w: 0.0, h: 0.0 });
                if mode != Mode::Act {
                    return Ok(Next::Ok(json!({"ok": true, "dry_run": true})));
                }
                self.state(State::Acting, format!("Hold {combo}"));
                let (changed, settle) = match self.act((-9999, -9999), self.policy, |d| d.key_hold(&combo, held)) {
                    Ok(r) => r,
                    Err(e) => return Ok(Next::Failed(json!({"ok": false, "error": format!("{e:#}")}))),
                };
                entry["settle_ms"] = json!(settle.round());
                Ok(Next::Ok(json!({"ok": true, "screen_changed_percent": round1(changed)})))
            }
            "reflex" if self.cfg.game => {
                let g = |k: &str, d: f64| a[k].as_f64().unwrap_or(d);
                let (pw, ph) = self.points;
                let mut alive = None;
                let mut area = (g("x", 0.0) / 1000.0 * pw, g("y", 0.0) / 1000.0 * ph, (g("w", 50.0) / 1000.0 * pw).max(4.0), (g("h", 50.0) / 1000.0 * ph).max(4.0));
                // Start (or restart) the game in the same step, so it does
                // not run unwatched while the planner thinks.
                if let Some(k) = a["start_key"].as_str().filter(|k| !k.is_empty()) {
                    if let Verdict::Refuse(why) | Verdict::Hold(why) = safety::key_verdict(k) {
                        return Ok(Next::Failed(json!({"ok": false, "error": format!("not in game mode: {why}")})));
                    }
                    if mode == Mode::Act {
                        let _ = self.d.key(k);
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
                // Placing a box by eye is 100 to 300 points off; with the
                // player's colour, the Mac finds the player and puts the box
                // just ahead of it.
                if let Some(c) = a["player_color"].as_str().filter(|c| !c.is_empty()) {
                    let Some(rgb) = crate::reflex::parse_color(c) else {
                        return Ok(Next::Failed(json!({"ok": false, "error": format!("unknown colour {c:?}: use red, green, blue, yellow, orange, purple, pink, white, black or #rrggbb")})));
                    };
                    // Only inside the app in front: other windows may hold red too.
                    let s = self.scale;
                    let front = self.d.front_app().unwrap_or_default();
                    let within: Vec<(usize, usize, usize, usize)> = self.d.app_windows(&front).iter().map(|r| ((r[0].max(0.0) * s) as usize, (r[1].max(0.0) * s) as usize, (r[2] * s) as usize, (r[3] * s) as usize)).collect();
                    let found = self.d.grab().ok().and_then(|f| crate::reflex::find_color(&f, rgb, &within));
                    let Some(p) = found else {
                        return Ok(Next::Failed(json!({"ok": false, "error": format!("no single {c} thing on screen: start the game first, or name the player's colour more exactly")})));
                    };
                    let player = (p.0 as f64 / s, p.1 as f64 / s, p.2 as f64 / s, p.3 as f64 / s);
                    area = crate::reflex::box_ahead(player, a["direction"].as_str().unwrap_or("right"), g("ahead", 20.0), g("reach", 100.0));
                    // The player and the ground under it move while the game
                    // runs; a still picture there means game over.
                    alive = Some((player.0 - player.2, player.1 - player.3, player.2 * 3.0, player.3 * 2.0 + 20.0));
                    entry["player_at"] = json!([player.0.round(), player.1.round(), player.2.round(), player.3.round()]);
                }
                let key = a["key"].as_str().unwrap_or("space").to_string();
                if let Verdict::Refuse(why) | Verdict::Hold(why) = safety::key_verdict(&key) {
                    return Ok(Next::Failed(json!({"ok": false, "error": format!("not in game mode: {why}")})));
                }
                let rule = crate::reflex::Rule {
                    area,
                    key: key.clone(),
                    hold_ms: a["hold_ms"].as_u64().unwrap_or(0).min(1000),
                    fill: g("fill", 0.04).clamp(0.005, 0.9),
                    cooldown: Duration::from_millis(a["cooldown_ms"].as_u64().unwrap_or(250).clamp(30, 3000)),
                    // With the player found, run until the game stops (5 min at most).
                    run_for: Duration::from_secs_f64(if alive.is_some() { 300.0 } else { g("seconds", 10.0).clamp(1.0, 30.0) }),
                    alive,
                };
                let caption = format!("Press {key} when something reaches the box");
                (self.emit)(Event::Aim { kind: "guide".into(), caption: caption.clone(), x: area.0, y: area.1, w: area.2, h: area.3 });
                if mode != Mode::Act {
                    return Ok(Next::Ok(json!({"ok": true, "dry_run": true})));
                }
                self.reflex_box = Some(area);
                // A box that is already full before anything moves covers
                // the ground, text or the player: it would press nonstop.
                if let Ok(f) = self.d.grab_region(area.0, area.1, area.2, area.3) {
                    let now = crate::reflex::fill(&f);
                    if now >= (rule.fill * 3.0).max(0.12) {
                        return Ok(Next::Failed(json!({"ok": false, "error": format!("not started: the box is already {:.0}% covered before anything moved, so it covers the ground, text or the player and would press nonstop. The box is drawn in magenta on the next screenshot: make it smaller and put it in the empty space just ahead of the player, where obstacles pass.", now * 100.0)})));
                    }
                }
                self.state(State::Acting, caption);
                let ctl = self.ctl;
                let st = match crate::reflex::run(&mut *self.d, &rule, &|| ctl.stopped()) {
                    Ok(s) => s,
                    Err(e) => return Ok(Next::Failed(json!({"ok": false, "error": format!("{e:#}")}))),
                };
                entry["reflex"] = json!({"presses": st.presses, "ticks": st.ticks, "tick_ms": round1(st.tick_ms), "max_fill": round1(st.max_fill * 100.0)});
                // A fresh frame for the next look.
                let _ = self.act((-9999, -9999), self.policy, |_| Ok(()));
                let mut r = json!({"ok": true, "presses": st.presses, "box_looked_at_every_ms": round1(st.tick_ms), "box_fullest_percent": round1(st.max_fill * 100.0), "ended": st.ended});
                if st.presses == 0 {
                    r["note"] = json!(if st.max_fill < rule.fill { "nothing ever entered the box: move it to where obstacles pass, or lower fill" } else { "nothing pressed" });
                }
                if st.ended == "stopped" {
                    return Ok(Next::End(Outcome::Stopped, "Stopped".into()));
                }
                Ok(Next::Ok(r))
            }
            other => Ok(Next::Failed(json!({"ok": false, "error": format!("unknown tool {other:?}")}))),
        }
    }

    /// Whether the front app's windows look the same after this action as
    /// after the one before (under 0.5% of sampled pixels differ).
    fn window_unchanged(&mut self) -> bool {
        let (Some(a), Some(b)) = (self.prev_after.as_ref(), self.last_after.as_ref()) else { return false };
        let app = self.d.front_app().unwrap_or_default();
        let wins = self.d.app_windows(&app);
        if wins.is_empty() {
            return false;
        }
        let sc = self.scale;
        wins.iter().all(|r| {
            let px = ((r[0].max(0.0) * sc) as usize, (r[1].max(0.0) * sc) as usize, (r[2] * sc) as usize, (r[3] * sc) as usize);
            vision::changed_in(a, b, px) < 0.005
        })
    }

    /// Before trusting a "done" after actions, ask Gemini Decision 2 whether
    /// the screen shows the task complete. Once per run: a second "done"
    /// stands. Any error (no key, no network) trusts the model.
    fn doubt_done(&mut self, summary: &str, entry: &mut Value) -> Option<String> {
        if !self.cfg.verify_done || self.cfg.mode != Mode::Act || self.t.actions <= 1 || self.done_doubted {
            return None;
        }
        let key = self.cfg.decision_key.clone().or_else(|| self.cfg.key.clone()).or_else(|| std::env::var("GEMINI_API_KEY").ok()).filter(|k| !k.is_empty())?;
        let url = std::env::var("OXIDIVE_DECISION_URL").unwrap_or_else(|_| crate::decision::URL.to_string());
        let jpeg = self.look().ok()?;
        let t = Instant::now();
        let context = format!("A screenshot of a Mac taken right after an assistant worked on this task for the user: {}
The assistant reports: {summary}", self.cfg.task.trim());
        let p = crate::decision::yes_probability(&url, &key, &jpeg, &context, "Does this screen show that the task has been completed as asked (or, for a question, that the answer is on screen)?");
        entry["done_check_ms"] = json!(ms(t.elapsed()).round());
        let p = p.map_err(|e| entry["done_check_error"] = json!(format!("{e:#}"))).ok()?;
        entry["done_check_yes"] = json!((p * 1000.0).round() / 1000.0);
        if p >= 0.3 {
            return None;
        }
        self.done_doubted = true;
        Some(format!("not finished yet: a check of the screen says the task does not look complete (probability {p:.2}). Look at the screen again; finish what is missing, or call done again if it really is complete."))
    }

    /// What the model should know besides the picture: the frontmost app
    /// and the names of its visible controls.
    fn context(&mut self) -> Value {
        let private = self.private().map(str::to_string);
        let app = private.clone().unwrap_or_else(|| self.d.front_app().unwrap_or_default());
        if private.is_none() {
            self.expect_app = Some(app.clone()).filter(|a| !a.is_empty());
        }
        let t = Instant::now();
        self.cached = match private.as_deref() {
            Some(p) => self.d.app_elements(p),
            None => self.d.elements(),
        };
        let names = visible_names(&self.cached, self.points, 150);
        self.t.find += ms(t.elapsed());
        let mut ctx = json!({"frontmost_app": app, "visible_controls": names});
        // Per-app notes, only for the app in front: the user's, then what
        // Oxidive knows about apps whose controls are not obvious.
        let mut notes: Vec<String> = Vec::new();
        if let Some(n) = self.cfg.app_notes.iter().find(|(k, _)| k.trim().eq_ignore_ascii_case(app.trim())).map(|(_, v)| v.trim()) {
            if !n.is_empty() {
                notes.push(n.to_string());
            }
        }
        if let Some(n) = builtin_app_notes(&app) {
            notes.push(n.to_string());
        }
        if !notes.is_empty() {
            ctx["notes_for_this_app"] = json!(notes.join(" "));
        }
        ctx
    }

    fn private(&self) -> Option<&str> {
        Some(self.cfg.private_app.trim()).filter(|a| !a.is_empty())
    }

    /// In private mode, whether a point lies in one of the private app's windows.
    fn in_private_app(&mut self, x: f64, y: f64) -> bool {
        let Some(app) = self.private().map(str::to_string) else { return true };
        safety::inside(&self.d.app_windows(&app), x, y)
    }

    fn look(&mut self) -> Result<Vec<u8>> {
        let mut f = self.d.grab()?;
        if let Some(app) = self.private().map(str::to_string) {
            let keep: Vec<(usize, usize, usize, usize)> = self
                .d
                .app_windows(&app)
                .iter()
                .map(|r| ((r[0].max(0.0) * self.scale) as usize, (r[1].max(0.0) * self.scale) as usize, (r[2] * self.scale) as usize, (r[3] * self.scale) as usize))
                .collect();
            vision::mask_outside(&mut f, &keep);
        }
        if let Some(b) = self.reflex_box {
            let s = self.scale;
            vision::draw_box(&mut f, ((b.0 * s) as usize, (b.1 * s) as usize, (b.2 * s) as usize, (b.3 * s) as usize), (6.0 * s) as usize);
        }
        let jpeg = vision::encode_jpeg(&f, None, self.cfg.width, 60)?;
        // For debugging what the planner sees: OXIDIVE_DUMP_FRAMES=<dir>.
        if let Some(dir) = std::env::var_os("OXIDIVE_DUMP_FRAMES") {
            let _ = std::fs::write(std::path::Path::new(&dir).join(format!("look-{:03}.jpg", self.t.looks)), &jpeg);
        }
        Ok(jpeg)
    }

    /// The planner session: Gemini Live for a ws:// address, an
    /// OpenAI-compatible chat API for an http(s):// one.
    fn connect(&self, handle: Option<&str>) -> Result<Box<dyn Session>> {
        // A prewarmed session has the ordinary tools, not the game ones.
        if handle.is_none() && !self.cfg.game {
            if let Some(s) = take_prewarmed(&self.planner.url, &self.cfg.model) {
                return Ok(s);
            }
        }
        if self.planner.url.starts_with("http://") || self.planner.url.starts_with("https://") {
            return Ok(Box::new(crate::http_planner::HttpSession::new(&self.planner.url, self.planner.key.as_deref(), &self.cfg.model, &system_for(self.cfg.game), &declarations_for(self.cfg.game))));
        }
        let setup = live::setup_message(&self.cfg.model, &system_for(self.cfg.game), declarations_for(self.cfg.game), handle);
        Ok(Box::new(Live::connect(&self.planner.url, self.planner.key.as_deref(), &setup)?))
    }

    /// Send the user's voice to the planner as it is spoken, until the talk
    /// key comes up (30 s at most). The session, screen and controls are
    /// already there, so the model starts the moment the voice ends.
    /// Returns whether the audio had a voice in it: at least 0.3 s of
    /// 100 ms windows louder than quiet-room noise. Silence or a hum once
    /// made the planner invent a task of its own.
    fn stream_spoken_task(&mut self, live: &mut Box<dyn Session>) -> Result<bool> {
        self.state(State::Thinking, "Listening");
        let start = Instant::now();
        let mut sent = 0usize;
        let mut loud_windows = 0usize;
        loop {
            if self.ctl.stopped() {
                return Ok(true);
            }
            let (chunks, done) = self.ctl.take_audio();
            for c in &chunks {
                live.send_audio(c)?;
                use base64::Engine as _;
                let pcm = base64::engine::general_purpose::STANDARD.decode(c).unwrap_or_default();
                for w in pcm.chunks(3200) {
                    let peak = w.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap_or(0);
                    if peak > 1500 {
                        loud_windows += 1;
                    }
                }
            }
            // OXIDIVE_DUMP_AUDIO=file keeps what was sent, to check the microphone path.
            if let Ok(path) = std::env::var("OXIDIVE_DUMP_AUDIO") {
                use base64::Engine as _;
                use std::io::Write as _;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                    for c in &chunks {
                        let _ = f.write_all(&base64::engine::general_purpose::STANDARD.decode(c).unwrap_or_default());
                    }
                }
            }
            sent += chunks.len();
            if done || start.elapsed() > Duration::from_secs(30) {
                live.end_audio()?;
                (self.emit)(Event::Step { entry: json!({"action": "listen", "args": {}, "result": {"ok": sent > 0, "audio_chunks": sent, "ms": ms(start.elapsed()).round()}}) });
                self.state(State::Thinking, "Looking at the screen");
                return Ok(loud_windows >= 3);
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }

    /// Open a new connection that resumes the session, and hand the model
    /// the task again with the screen as it is now.
    fn reconnect(&mut self, live: &mut Box<dyn Session>, note: &str) -> Result<()> {
        self.t.reconnects += 1;
        self.state(State::Thinking, "Reconnecting to the planner");
        let handle = live.handle();
        let fresh = self.connect(handle.as_deref())?;
        let old = std::mem::replace(live, fresh);
        old.close();
        let jpeg = self.look()?;
        live.send_frame(&jpeg)?;
        live.send_text(&format!("The connection was renewed. {}\n{note}\nContinue from the screen as it is now.", opening(self.cfg)))?;
        Ok(())
    }

    /// Run an instant command's actions through the same gate as the
    /// planner's, then refresh what the receipt shows.
    fn run_instant(&mut self, list: Vec<(String, Value)>) -> Result<(Outcome, String)> {
        self.state(State::Thinking, "Instant command");
        self.context();
        for (i, (name, args)) in list.into_iter().enumerate() {
            let call = FnCall { id: format!("instant-{i}"), name, args };
            self.t.actions += 1;
            match self.execute(&call, 0.0)? {
                Next::Ok(_) | Next::Done(_) => {}
                Next::Failed(v) => return Ok((Outcome::Failed, v["error"].as_str().unwrap_or("not done").to_string())),
                Next::End(o, s) => return Ok((o, s)),
            }
        }
        Ok((Outcome::Done, format!("Done: {}", self.cfg.task.trim())))
    }

    fn drive(&mut self) -> Result<(Outcome, String)> {
        let mut live = self.connect(None)?;
        (self.emit)(Event::Sharing { on: true });
        self.state(State::Thinking, "Looking at the screen");
        let jpeg = self.look()?;
        live.send_frame(&jpeg)?;
        let ctx = self.context();
        live.send_text(&format!(
            "{}\nThe frontmost app is {}; use what is already open instead of launching it again.\nIts visible controls, by name: {}{}",
            opening(self.cfg),
            ctx["frontmost_app"].as_str().unwrap_or("unknown"),
            ctx["visible_controls"].as_str().unwrap_or(""),
            ctx["notes_for_this_app"].as_str().map(|n| format!("\nThe user's notes for this app: {n}")).unwrap_or_default()
        ))?;
        if self.cfg.spoken && !self.stream_spoken_task(&mut live)? {
            let msg = if self.cfg.language.starts_with("vi") {
                "Mình chưa nghe thấy yêu cầu. Giữ phím Option bên phải, nói việc cần làm rồi thả ra."
            } else {
                "I didn't hear a task. Hold Right Option, say what to do, then let go."
            };
            return Ok((Outcome::NeedsYou, msg.into()));
        }
        let mut waiting_since = Instant::now();
        let mut said = String::new();
        let mut renew = false;
        let mut reconnects = 0;
        let mut nudges = 0;
        let ctl = self.ctl;
        loop {
            let events = live.next_events(Duration::from_secs(45), &|| ctl.stopped())?;
            let mut acted = false;
            for ev in events {
                match ev {
                    live::Event::Interrupted => return Ok((Outcome::Stopped, "Stopped".into())),
                    live::Event::Said(t) => {
                        said.push_str(&t);
                        (self.emit)(Event::Said { text: t });
                    }
                    live::Event::Heard(t) => (self.emit)(Event::Heard { text: t, done: false }),
                    live::Event::Audio(data) => {
                        if self.cfg.speak {
                            (self.emit)(Event::Speech { data });
                        }
                    }
                    live::Event::GoAway => renew = true,
                    live::Event::Closed => {
                        reconnects += 1;
                        if reconnects > 3 {
                            anyhow::bail!("the planner connection kept closing");
                        }
                        self.reconnect(&mut live, "")?;
                        waiting_since = Instant::now();
                        break;
                    }
                    live::Event::TurnComplete if acted => {}
                    live::Event::TurnComplete => {
                        // The model answered aloud instead of calling done: a
                        // statement after some work is a result, a question
                        // or silence needs the user.
                        let s = said.trim();
                        if s.is_empty() {
                            // A silent end of turn mid-task is a lapse, not an
                            // answer: nudge the model with a fresh look, twice at most.
                            if nudges < 2 {
                                nudges += 1;
                                let jpeg = self.look()?;
                                live.send_frame(&jpeg)?;
                                live.send_text("Continue the task from the screen as it is now. Call done only when it is complete.")?;
                                waiting_since = Instant::now();
                                break;
                            }
                            return Ok((Outcome::NeedsYou, "The planner stopped without finishing.".into()));
                        }
                        let outcome = if self.t.actions > 0 && !s.ends_with('?') { Outcome::Done } else { Outcome::NeedsYou };
                        return Ok((outcome, s.to_string()));
                    }
                    live::Event::Calls(calls) => {
                        acted = true;
                        said.clear();
                        let think = ms(waiting_since.elapsed());
                        self.t.looks += 1;
                        self.t.think += think;
                        let mut results: Vec<(FnCall, Value)> = Vec::new();
                        let mut finished = None;
                        let mut paused = false;
                        for (i, call) in calls.iter().enumerate() {
                            if self.ctl.stopped() {
                                return Ok((Outcome::Stopped, "Stopped".into()));
                            }
                            // In background mode the pointer is the user's to use.
                            let took_over = !self.cfg.background && self.user_took_over();
                            if self.cfg.mode != Mode::Guide && (self.ctl.paused() || took_over) {
                                self.ctl.pause();
                                if !self.wait_paused() {
                                    return Ok((Outcome::Stopped, "Stopped".into()));
                                }
                                paused = true;
                                results.extend(calls[i..].iter().map(|c| (c.clone(), skipped("the user paused the run"))));
                                break;
                            }
                            if self.t.actions >= self.cfg.max_actions {
                                return Ok((Outcome::NeedsYou, format!("Stopped at the limit of {} actions", self.cfg.max_actions)));
                            }
                            self.t.actions += 1;
                            match self.execute(call, think)? {
                                Next::Ok(v) => results.push((call.clone(), v)),
                                Next::Failed(v) => {
                                    results.push((call.clone(), v));
                                    results.extend(calls[i + 1..].iter().map(|c| (c.clone(), skipped("an earlier action in this reply did not run"))));
                                    break;
                                }
                                // A done that follows actions in the same reply was
                                // decided before their effect was seen: make the
                                // model look first.
                                Next::Done(_) if i > 0 && self.cfg.mode != Mode::DryRun => {
                                    results.push((call.clone(), json!({"ok": false, "error": "not finished yet: check the new screenshot first, then call done only if the request is really complete"})));
                                    break;
                                }
                                Next::Done(s) => {
                                    results.push((call.clone(), json!({"ok": true})));
                                    finished = Some(s);
                                    break;
                                }
                                Next::End(o, s) => return Ok((o, s)),
                            }
                        }
                        if let Some(s) = finished {
                            let _ = live.send_results(&results, None);
                            live.close();
                            return Ok((Outcome::Done, s));
                        }
                        if self.cfg.mode == Mode::DryRun {
                            live.close();
                            return Ok((Outcome::Done, format!("Dry run: the first look planned {} action(s). Nothing was clicked.", calls.len())));
                        }
                        self.state(State::Thinking, "Looking at the screen");
                        let more = self.ctl.take_said();
                        let ctx = self.context();
                        if let Some(first) = results.first_mut() {
                            first.1["frontmost_app"] = ctx["frontmost_app"].clone();
                            first.1["visible_controls"] = ctx["visible_controls"].clone();
                            if let Some(n) = ctx.get("notes_for_this_app") {
                                first.1["notes_for_this_app"] = n.clone();
                            }
                            if !more.is_empty() {
                                first.1["user_adds"] = json!(more.join(" "));
                            }
                            if paused {
                                first.1["note"] = json!("The user paused the run and may have changed the screen. Look again before acting.");
                            }
                        }
                        if renew {
                            renew = false;
                            let note = format!("Results of your last actions: {}", Value::Array(results.iter().map(|(c, r)| json!({"action": c.name, "result": r})).collect()));
                            self.reconnect(&mut live, &note)?;
                        } else {
                            let jpeg = self.look()?;
                            if self.cfg.frame_in_stream {
                                live.send_results(&results, None)?;
                                live.send_frame(&jpeg)?;
                            } else {
                                live.send_results(&results, Some(&jpeg))?;
                            }
                        }
                        waiting_since = Instant::now();
                    }
                }
            }
        }
    }
}

/// Named controls of the frontmost app that are on screen, for the model to
/// pick from by name. Capped so a busy app does not flood the context.
fn visible_names(all: &[crate::target::Element], screen: (f64, f64), n: usize) -> String {
    let mut names: Vec<String> = Vec::new();
    for e in all {
        let (cx, cy) = e.center();
        let on = cx >= 0.0 && cy >= 0.0 && cx <= screen.0 && cy <= screen.1 && e.w >= 4.0 && e.h >= 4.0;
        let name = e.name.trim();
        if on && !name.is_empty() && name.len() <= 40 && !names.iter().any(|x| x == name || x.starts_with(&format!("{name} ="))) {
            let v = e.value.trim();
            names.push(if v.is_empty() || v.len() > 30 { name.to_string() } else { format!("{name} = {v}") });
        }
        if names.len() >= n {
            break;
        }
    }
    names.join(" | ")
}

/// The names of the controls closest to a point, nearest first, without repeats.
fn nearby_names(all: &[crate::target::Element], aim: (f64, f64), n: usize) -> String {
    let mut v: Vec<&crate::target::Element> = all.iter().filter(|e| !e.name.trim().is_empty()).collect();
    let d = |e: &crate::target::Element| {
        let (cx, cy) = e.center();
        (cx - aim.0).powi(2) + (cy - aim.1).powi(2)
    };
    v.sort_by(|a, b| d(a).total_cmp(&d(b)));
    let mut names: Vec<String> = Vec::new();
    for e in v {
        let name = e.name.trim().to_string();
        if !names.contains(&name) {
            names.push(name);
        }
        if names.len() >= n {
            break;
        }
    }
    if names.is_empty() { "none found".into() } else { names.join(", ") }
}

/// Whether clicking this control may change something Undo cannot reach.
/// Labels, rows, tabs, links and menu titles only navigate; buttons and menu
/// commands may act, except the few that only move around or close.
fn changes_something(role: &str, name: &str) -> bool {
    const NAV: [&str; 9] = ["back", "forward", "done", "ok", "cancel", "close", "search", "show all", "new"];
    match role {
        "AXStaticText" | "AXRow" | "AXCell" | "AXMenuBarItem" | "AXLink" | "AXTab" | "AXOutlineRow" | "AXImage" | "AXGroup" => false,
        "AXButton" | "AXMenuItem" | "AXMenuButton" | "AXPopUpButton" => !NAV.contains(&name.trim().to_lowercase().as_str()),
        _ => true,
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Reverse a run's changes, newest first. A toggle is clicked again only if
/// the same control is still under that point. Returns what was done.
pub fn run_undo(steps: &[UndoStep], d: &mut dyn Desktop, emit: &dyn Fn(Event)) -> Result<String> {
    let mut done = 0;
    let mut skipped = 0;
    for s in steps {
        match s {
            UndoStep::Keys { app, window, .. } => {
                emit(Event::State { state: State::Acting, text: format!("Undo in {app}"), step: done + 1, elapsed_ms: 0 });
                match d.undo_in(app, window) {
                    Ok(()) => done += 1,
                    Err(_) => skipped += 1,
                }
            }
            UndoStep::Toggle { app, name, x, y } => {
                if !app.is_empty() && d.front_app().as_deref() != Some(app.as_str()) {
                    d.open_app(app)?;
                    std::thread::sleep(Duration::from_millis(400));
                }
                let still = d.element_at(*x, *y).is_some_and(|e| match_score(name, &e.name) > 0);
                if still {
                    emit(Event::State { state: State::Acting, text: format!("Switch {name} back"), step: done + 1, elapsed_ms: 0 });
                    d.click(x.round() as i32, y.round() as i32)?;
                    done += 1;
                } else {
                    skipped += 1;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(if skipped == 0 { format!("Undid {done} change(s)") } else { format!("Undid {done} change(s); {skipped} could not be found any more") })
}

/// Run one task and report it. Emits `Sharing`, `State`, `Aim`, `Hold`,
/// `Step`, `Refused`, `Said` along the way and `Done` at the end.
pub fn run_task(cfg: &TaskConfig, planner: &Planner, d: &mut dyn Desktop, ctl: &Control, policy: Policy, emit: &dyn Fn(Event)) -> Receipt {
    crate::pointer::warm(&cfg.pointer_cmd);
    let points = d.points();
    let scale = d.grab().map(|f| f.w as f64 / points.0.max(1.0)).unwrap_or(1.0);
    let mut run = Run {
        cfg,
        planner,
        d,
        ctl,
        emit,
        policy: if cfg.game { Policy::game() } else { Policy { near: (150.0 * scale) as i32, first_change: cfg.settle_first, ..policy } },
        points,
        scale,
        pointer: None,
        refusals: Vec::new(),
        cached: Vec::new(),
        expect_app: None,
        last_front: None,
        done_doubted: false,
        requirements_checked: false,
        work_app: None,
        last_sig: None,
        reflex_box: None,
        repeats: 0,
        ran_at: None,
        rerun_asked: false,
        last_after: None,
        prev_after: None,
        t: Totals::default(),
        start: Instant::now(),
    };
    // Instant commands run without the planner: no network, no key.
    let instant = crate::instant::parse(&cfg.task);
    let result = match instant {
        Some(list) => run.run_instant(list),
        None => run.drive(),
    };
    let (outcome, summary) = match result {
        Ok(r) => r,
        Err(e) => (Outcome::Failed, format!("{e:#}")),
    };
    emit(Event::Sharing { on: false });
    let t = &run.t;
    let receipt = Receipt {
        outcome,
        summary: summary.clone(),
        looks: t.looks,
        actions: t.actions,
        secs: (run.start.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        think_ms: t.think.round(),
        find_ms: t.find.round(),
        settle_ms: t.settle.round(),
        refused: t.refused,
        held: t.held,
        unverified: t.unverified,
        undo: t.undo.clone(),
        undo_partial: t.undo_partial,
        reconnects: t.reconnects,
    };
    run.state(State::Done, summary);
    emit(Event::Done(receipt.clone()));
    receipt
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeDesktop;
    use base64::Engine as _;
    use crate::live::{Turn, calls, mock_server};

    fn cfg(mode: Mode) -> TaskConfig {
        let mut c: TaskConfig = serde_json::from_value(json!({"task": "Open Appearance", "speed": "fast"})).unwrap();
        c.mode = mode;
        c
    }

    fn fast() -> Policy {
        Policy { quiet: Duration::from_millis(15), react: Duration::from_millis(60), patience: Duration::from_millis(60), timeout: Duration::from_millis(500), near: 0, first_change: false }
    }

    /// Run a script against the fake desktop. `react` sees every event and
    /// may answer through the control, as the user would. Returns the
    /// receipt, all events and the mock's received messages.
    fn run(script: Vec<Turn>, mode: Mode, d: &mut FakeDesktop, react: impl Fn(&Event, &Control)) -> (Receipt, Vec<Event>, Vec<Value>) {
        let m = mock_server(script, Duration::from_millis(1)).unwrap();
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let events = Mutex::new(Vec::new());
        let r = run_task(&cfg(mode), &Planner { url: m.url.clone(), key: None }, d, &ctl, fast(), &|e| {
            react(&e, &ctl);
            events.lock().unwrap().push(e);
        });
        // Let the stand-in finish reading what was sent last.
        std::thread::sleep(Duration::from_millis(100));
        let got = m.received.lock().unwrap().clone();
        (r, events.into_inner().unwrap(), got)
    }

    fn nothing(_: &Event, _: &Control) {}

    // Fake screen is 1000x600 points; a 0-999 grid maps x 1:1 and y by 0.6.
    fn at(x: f64, y: f64) -> (i64, i64) {
        (x as i64, (y / 0.6) as i64)
    }

    fn click(label: &str, p: (i64, i64)) -> (&'static str, Value) {
        ("click", json!({"label": label, "x": p.0, "y": p.1}))
    }

    #[test]
    fn a_task_clicks_the_verified_target_and_finishes() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0)), ("type_text", json!({"text": "dark"}))]), calls(&[("done", json!({"summary": "Appearance is open"}))])];
        let (r, ev, got) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!(r.outcome, Outcome::Done, "{}", r.summary);
        assert_eq!(r.summary, "Appearance is open");
        assert_eq!((r.looks, r.actions, r.refused, r.held), (2, 3, 0, 0));
        assert_eq!(d.clicks, vec![(50, 110)]);
        assert_eq!(d.typed, vec!["dark".to_string()]);
        assert!(ev.iter().any(|e| matches!(e, Event::Aim { caption, .. } if caption == "Click Appearance")));
        assert!(matches!(ev.first(), Some(Event::Sharing { on: true })));
        // The second look's screenshot went out as live video right after the results.
        let i = got.iter().position(|v| v.get("toolResponse").is_some()).unwrap();
        assert!(got[i + 1]["realtimeInput"]["video"]["data"].is_string());
    }

    #[test]
    fn a_bad_aim_snaps_to_the_named_control() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Wi-Fi", at(300.0, 300.0))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (r, _, _) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!(r.outcome, Outcome::Done);
        assert_eq!(d.clicks, vec![(100, 155)]); // centre of Wi-Fi
    }

    #[test]
    fn a_risky_click_waits_for_go_and_cancel_is_respected() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Send", at(820.0, 50.0))]), calls(&[("done", json!({"summary": "not sent"}))])];
        let (r, ev, got) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Hold { .. }) { c.answer_hold(false) });
        assert!(d.clicks.is_empty());
        assert_eq!((r.outcome, r.held), (Outcome::Done, 1));
        assert!(ev.iter().any(|e| matches!(e, Event::Hold { text, kind, .. } if text == "Click “Send”" && kind == "confirm")));
        let tr = got.iter().find(|v| v.get("toolResponse").is_some()).unwrap();
        assert_eq!(tr["toolResponse"]["functionResponses"][0]["response"]["error"], "the user said no to this action");

        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Send", at(820.0, 50.0))]), calls(&[("done", json!({"summary": "sent"}))])];
        let (r, _, _) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Hold { .. }) { c.answer_hold(true) });
        assert_eq!(d.clicks.len(), 1, "{}", r.summary);
    }

    #[test]
    fn password_fields_are_refused_and_a_second_refusal_asks_the_user() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Password", at(450.0, 310.0))]), calls(&[click("Password", at(450.0, 310.0))]), calls(&[("done", json!({"summary": "x"}))])];
        let (r, ev, _) = run(script, Mode::Act, &mut d, nothing);
        assert!(d.clicks.is_empty());
        assert_eq!((r.outcome, r.refused), (Outcome::NeedsYou, 2));
        assert!(ev.iter().any(|e| matches!(e, Event::Refused { .. })));
    }

    #[test]
    fn a_wrong_named_target_is_refused_and_the_batch_is_dropped() {
        let mut d = FakeDesktop::new();
        d.elements.retain(|e| e.name != "Wi-Fi");
        let script = vec![calls(&[click("Export", at(50.0, 110.0)), ("type_text", json!({"text": "x"}))]), calls(&[("done", json!({"summary": "gave up"}))])];
        let (r, _, got) = run(script, Mode::Act, &mut d, nothing);
        assert!(d.clicks.is_empty() && d.typed.is_empty());
        assert_eq!((r.outcome, r.refused), (Outcome::Done, 1));
        let tr = got.iter().find(|v| v.get("toolResponse").is_some()).unwrap();
        let rs = tr["toolResponse"]["functionResponses"].as_array().unwrap();
        assert_eq!(rs.len(), 2, "every call is answered");
        assert!(rs[1]["response"]["error"].as_str().unwrap().starts_with("not run"));
    }

    #[test]
    fn dry_run_touches_nothing_and_ends_after_one_look() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0)), click("Send", at(820.0, 50.0))])];
        let (r, ev, _) = run(script, Mode::DryRun, &mut d, nothing);
        assert!(d.clicks.is_empty());
        assert_eq!((r.outcome, r.looks, r.actions), (Outcome::Done, 1, 2));
        assert_eq!(ev.iter().filter(|e| matches!(e, Event::Aim { .. })).count(), 2);
        assert!(r.summary.starts_with("Dry run"));
    }

    #[test]
    fn moving_the_mouse_pauses_and_resume_takes_a_fresh_look() {
        let mut d = FakeDesktop::new();
        d.user_moves_after = Some(1);
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0)), click("Wi-Fi", at(50.0, 150.0))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (r, ev, got) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::State { state: State::Paused, .. }) { c.resume() });
        assert_eq!(d.clicks.len(), 1, "the second click was dropped");
        assert_eq!(r.outcome, Outcome::Done);
        assert!(ev.iter().any(|e| matches!(e, Event::State { state: State::Paused, .. })));
        let tr = got.iter().find(|v| v.get("toolResponse").is_some()).unwrap();
        assert!(tr["toolResponse"]["functionResponses"][0]["response"]["note"].is_string());
    }

    #[test]
    fn guide_waits_for_the_users_own_click_on_the_target() {
        let mut d = FakeDesktop::new();
        // A click elsewhere does not count; the one on Appearance does.
        d.user_clicks = vec![(900, 500), (60, 110)];
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0))]), calls(&[("done", json!({"summary": "shown"}))])];
        let (r, ev, _) = run(script, Mode::Guide, &mut d, nothing);
        assert!(d.clicks.is_empty(), "Guide never clicks");
        assert!(d.user_clicks.is_empty());
        assert_eq!(r.outcome, Outcome::Done);
        assert!(ev.iter().any(|e| matches!(e, Event::Aim { kind, .. } if kind == "guide")));
    }

    #[test]
    fn done_in_the_same_reply_as_actions_waits_for_a_fresh_look() {
        let mut d = FakeDesktop::new();
        let script = vec![
            calls(&[click("Appearance", at(50.0, 110.0)), ("done", json!({"summary": "too early"}))]),
            calls(&[("done", json!({"summary": "checked"}))]),
        ];
        let (r, _, got) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!((r.outcome, r.summary.as_str(), r.looks), (Outcome::Done, "checked", 2));
        let tr = got.iter().find(|v| v.get("toolResponse").is_some()).unwrap();
        assert!(tr["toolResponse"]["functionResponses"][1]["response"]["error"].as_str().unwrap().starts_with("not finished yet"));
        assert_eq!(tr["toolResponse"]["functionResponses"][0]["response"]["frontmost_app"], "System Settings");
    }

    #[test]
    fn scroll_and_open_app_run_and_excluded_apps_are_not_opened() {
        let mut d = FakeDesktop::new();
        let script = vec![
            calls(&[("open_app", json!({"name": "Notes"})), ("scroll", json!({"label": "nothing here", "x": 500, "y": 500, "amount": 5}))]),
            calls(&[("open_app", json!({"name": "1Password"}))]),
            calls(&[("done", json!({"summary": "ok"}))]),
        ];
        let m = mock_server(script, Duration::from_millis(1)).unwrap();
        let mut c = cfg(Mode::Act);
        c.excluded_apps = vec!["1Password".into()];
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let r = run_task(&c, &Planner { url: m.url, key: None }, &mut d, &ctl, fast(), &|_| {});
        assert_eq!(d.opened, vec!["Notes".to_string()]);
        assert_eq!(d.scrolls, vec![(500, 300, 5)]);
        assert_eq!((r.outcome, r.refused), (Outcome::Done, 1));
    }

    #[test]
    fn typing_is_recorded_for_undo_and_undo_replays_it() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[("type_text", json!({"text": "hello"}))]), calls(&[("done", json!({"summary": "typed"}))])];
        let (r, _, _) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!(r.undo, vec![UndoStep::Keys { app: "System Settings".into(), combo: "cmd+z".into(), window: String::new() }]);
        assert!(!r.undo_partial);
        let msg = run_undo(&r.undo, &mut d, &|_| {}).unwrap();
        assert_eq!(d.keys, vec!["cmd+z".to_string()]);
        assert_eq!(msg, "Undid 1 change(s)");
    }

    #[test]
    fn ask_user_waits_for_continue_and_confirm_all_holds_plain_clicks() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[("ask_user", json!({"question": "Please sign in"}))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (r, ev, got) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Hold { kind, .. } if kind == "needs_you") { c.answer_hold(true) });
        assert_eq!(r.outcome, Outcome::Done);
        assert!(ev.iter().any(|e| matches!(e, Event::Hold { text, .. } if text == "Please sign in")));
        let tr = got.iter().find(|v| v.get("toolResponse").is_some()).unwrap();
        assert!(tr["toolResponse"]["functionResponses"][0]["response"]["note"].is_string());

        let mut d = FakeDesktop::new();
        let m = mock_server(vec![calls(&[click("Appearance", at(50.0, 110.0))]), calls(&[("done", json!({"summary": "x"}))])], Duration::from_millis(1)).unwrap();
        let mut c = cfg(Mode::Act);
        c.confirm_all = true;
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let r = run_task(&c, &Planner { url: m.url, key: None }, &mut d, &ctl, fast(), &|e| if matches!(e, Event::Hold { .. }) { ctl.answer_hold(false) });
        assert!(d.clicks.is_empty());
        assert_eq!(r.held, 1);
    }

    #[test]
    fn scroll_goes_where_the_named_control_is() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[("scroll", json!({"label": "Wi-Fi", "x": 900, "y": 900, "amount": 10}))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (_, _, _) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!(d.scrolls, vec![(100, 155, 10)]);
    }

    #[test]
    fn type_text_can_replace_the_field() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[("type_text", json!({"text": "notes", "replace": true}))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (_, _, _) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!((d.keys.clone(), d.typed.clone()), (vec!["cmd+a".to_string()], vec!["notes".to_string()]));
    }

    #[test]
    fn replace_never_wipes_a_document() {
        let mut d = FakeDesktop::new();
        d.focused_role = "AXTextArea".into();
        let script = vec![calls(&[("type_text", json!({"text": "second line", "replace": true}))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (_, _, _) = run(script, Mode::Act, &mut d, nothing);
        assert!(d.keys.is_empty(), "no select-all in a document");
        assert_eq!(d.typed, vec!["second line".to_string()]);
    }

    #[test]
    fn background_mode_presses_and_types_through_accessibility() {
        let mut d = FakeDesktop::new();
        d.user_moves_after = Some(0);
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0)), ("type_text", json!({"text": "dark"}))]), calls(&[("done", json!({"summary": "ok"}))])];
        let m = mock_server(script, Duration::from_millis(1)).unwrap();
        let mut c = cfg(Mode::Act);
        c.background = true;
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let r = run_task(&c, &Planner { url: m.url, key: None }, &mut d, &ctl, fast(), &|_| {});
        assert_eq!(r.outcome, Outcome::Done, "{}", r.summary);
        assert!(d.clicks.is_empty(), "the pointer was never used");
        assert_eq!(d.ax_presses, vec![(50, 109)]);
        assert_eq!(d.ax_inserted, vec!["dark".to_string()]);
    }

    #[test]
    fn draw_puts_ink_on_the_named_control_and_never_acts() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[("draw", json!({"shape": "arrow", "label": "Wi-Fi", "x": 900, "y": 900, "note": "here"}))]), calls(&[("done", json!({"summary": "shown"}))])];
        let (_, ev, _) = run(script, Mode::Act, &mut d, nothing);
        assert!(d.clicks.is_empty() && d.ax_presses.is_empty());
        assert!(ev.iter().any(|e| matches!(e, Event::Ink { shape, x, y, note, .. } if shape == "arrow" && *x == 40.0 && *y == 140.0 && note == "here")));
    }

    #[test]
    fn private_mode_masks_other_apps_and_refuses_acting_outside() {
        let mut d = FakeDesktop::new();
        let script = vec![
            calls(&[("open_app", json!({"name": "Safari"}))]),
            calls(&[click("Send", at(820.0, 50.0))]),
            calls(&[click("Appearance", at(50.0, 110.0))]),
            calls(&[("done", json!({"summary": "ok"}))]),
        ];
        let m = mock_server(script, Duration::from_millis(1)).unwrap();
        let mut c = cfg(Mode::Act);
        c.private_app = "System Settings".into();
        // Only the controls of the private app's window (left half) count.
        d.elements.retain(|e| e.x < 500.0);
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let r = run_task(&c, &Planner { url: m.url.clone(), key: None }, &mut d, &ctl, fast(), &|_| {});
        assert!(d.opened.is_empty(), "Safari was not opened");
        assert_eq!(d.clicks.len(), 1, "only the click inside the app ran");
        assert_eq!(r.refused, 2);
        // The frames sent had the right half painted over.
        std::thread::sleep(Duration::from_millis(100));
        let got = m.received.lock().unwrap().clone();
        let frame = got.iter().find_map(|v| v["realtimeInput"]["video"]["data"].as_str()).unwrap();
        let jpeg = base64::engine::general_purpose::STANDARD.decode(frame).unwrap();
        let img = image::load_from_memory(&jpeg).unwrap().to_rgb8();
        let (w, h) = img.dimensions();
        assert!(img.get_pixel(w * 3 / 4, h / 2)[0] < 40, "outside the app is masked");
    }

    #[test]
    fn double_click_right_click_and_drag_land_on_named_controls() {
        let mut d = FakeDesktop::new();
        let script = vec![
            calls(&[("click", json!({"label": "Appearance", "x": 40, "y": 190, "count": 2}))]),
            calls(&[("click", json!({"label": "Wi-Fi", "x": 40, "y": 260, "button": "right"}))]),
            calls(&[("drag", json!({"label": "Appearance", "x": 40, "y": 190, "to_label": "Wi-Fi", "to_x": 40, "to_y": 260}))]),
            calls(&[("drag", json!({"label": "Appearance", "x": 40, "y": 190, "to_label": "Nowhere", "to_x": 990, "to_y": 990}))]),
            calls(&[("done", json!({"summary": "ok"}))]),
        ];
        // A drag to a spot nothing confirms is held (strict mode); say no.
        let (r, _, _) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Hold { .. }) { c.answer_hold(false) });
        assert_eq!(d.fancy_clicks.len(), 2);
        assert_eq!((d.fancy_clicks[0].2, d.fancy_clicks[0].3), (false, 2), "double click");
        assert_eq!((d.fancy_clicks[1].2, d.fancy_clicks[1].3), (true, 1), "right click");
        assert!((d.fancy_clicks[1].1 - 155).abs() < 20, "right click landed on Wi-Fi by name");
        assert_eq!(d.drags.len(), 1, "the drag to an unchecked spot waited for the user");
        assert_eq!(r.held, 1);
    }

    #[test]
    fn drag_onto_trash_is_held() {
        let mut d = FakeDesktop::new();
        d.elements.push(Element { role: "AXDockItem".into(), name: "Trash".into(), x: 900.0, y: 550.0, w: 40.0, h: 40.0, ..Default::default() });
        let script = vec![
            calls(&[("drag", json!({"label": "Appearance", "x": 40, "y": 190, "to_label": "Trash", "to_x": 920, "to_y": 950}))]),
            calls(&[("done", json!({"summary": "ok"}))]),
        ];
        let (_, ev, _) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Hold { .. }) { c.answer_hold(false) });
        assert!(ev.iter().any(|e| matches!(e, Event::Hold { text, .. } if text.contains("Trash"))), "dragging to the Trash asks first");
        assert!(d.drags.is_empty());
    }

    #[test]
    fn typing_stops_when_the_app_quits_mid_batch() {
        let mut d = FakeDesktop::new();
        d.front = "TextEdit".into();
        // After the second line, TextEdit quits and System Settings is in front.
        d.quit_after_types = Some((2, "System Settings".into()));
        let script = vec![
            calls(&[("type_text", json!({"text": "one "})), ("type_text", json!({"text": "two "})), ("type_text", json!({"text": "three "})), ("type_text", json!({"text": "four "}))]),
            calls(&[("done", json!({"summary": "ok"}))]),
        ];
        let (r, _, got) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!(d.typed.len(), 2, "nothing typed into the app that came forward: {:?}", d.typed);
        assert_eq!(r.refused, 1);
        assert!(got.iter().any(|v| v.to_string().contains("no longer") || v.to_string().contains("now System Settings is")));
    }

    #[test]
    fn set_value_scrubs_a_timeline_freely_and_holds_a_setting() {
        let mut d = FakeDesktop::new();
        d.elements.push(Element { role: "AXSlider".into(), name: "timeline".into(), x: 300.0, y: 500.0, w: 400.0, h: 20.0, ..Default::default() });
        d.elements.push(Element { role: "AXSlider".into(), name: "Brightness".into(), x: 300.0, y: 300.0, w: 400.0, h: 20.0, ..Default::default() });
        let script = vec![
            calls(&[("set_value", json!({"label": "timeline", "x": 500, "y": 850, "value": 13.5}))]),
            calls(&[("set_value", json!({"label": "Brightness", "x": 500, "y": 516, "value": 0.2}))]),
            calls(&[("done", json!({"summary": "ok"}))]),
        ];
        let (r, ev, _) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Hold { .. }) { c.answer_hold(false) });
        assert_eq!(d.set_values.len(), 1, "only the timeline moved");
        assert_eq!(d.set_values[0].2, 13.5);
        assert!(ev.iter().any(|e| matches!(e, Event::Hold { text, .. } if text.contains("Brightness"))));
        assert_eq!(r.held, 1);
    }

    /// A stand-in for the Decisions API that always answers `yes`.
    fn decision_stand_in(yes: f64) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1beta/decisions", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let mut buf = vec![0u8; 1 << 20];
                let mut got = 0;
                // Read headers and body (small requests in tests).
                loop {
                    let n = c.read(&mut buf[got..]).unwrap_or(0);
                    got += n;
                    let text = String::from_utf8_lossy(&buf[..got]).to_string();
                    if let Some(h) = text.find("\r\n\r\n") {
                        let len = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                        if got >= h + 4 + len || n == 0 {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let body = json!({"answers": {"q": {"type": "noul", "noul": yes, "confidence": yes.max(1.0 - yes)}}}).to_string();
                let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
            }
        });
        url
    }

    #[test]
    fn a_doubtful_done_is_sent_back_once() {
        let url = decision_stand_in(0.05);
        // SAFETY: tests that read this variable run in this process only.
        unsafe { std::env::set_var("OXIDIVE_DECISION_URL", &url) };
        let mut d = FakeDesktop::new();
        let script = vec![
            calls(&[click("Appearance", at(50.0, 110.0))]),
            calls(&[click("Wi-Fi", at(50.0, 150.0))]),
            calls(&[("done", json!({"summary": "first claim"}))]),
            calls(&[("done", json!({"summary": "second claim"}))]),
        ];
        let m = mock_server(script, Duration::from_millis(1)).unwrap();
        let mut c = cfg(Mode::Act);
        c.verify_done = true;
        c.decision_key = Some("test".into());
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let r = run_task(&c, &Planner { url: m.url.clone(), key: None }, &mut d, &ctl, fast(), &|_| {});
        unsafe { std::env::remove_var("OXIDIVE_DECISION_URL") };
        assert_eq!(r.summary, "second claim", "the first done was sent back, the second stands");
    }

    #[test]
    fn bypass_goes_ahead_without_a_card_but_still_refuses_passwords() {
        let mut d = FakeDesktop::new();
        let script = vec![
            calls(&[click("Send", at(820.0, 50.0))]),
            calls(&[click("Password", at(420.0, 310.0))]),
            calls(&[("done", json!({"summary": "ok"}))]),
        ];
        let m = mock_server(script, Duration::from_millis(1)).unwrap();
        let mut c = cfg(Mode::Act);
        c.bypass = true;
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let cards = std::sync::atomic::AtomicUsize::new(0);
        let r = run_task(&c, &Planner { url: m.url.clone(), key: None }, &mut d, &ctl, fast(), &|e| {
            if matches!(e, Event::Hold { .. }) {
                cards.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
        assert_eq!(cards.load(std::sync::atomic::Ordering::SeqCst), 0, "no card was shown");
        assert_eq!(d.clicks.len(), 1, "Send was clicked, the password field was not");
        assert_eq!(r.refused, 1);
    }

    #[test]
    fn the_same_action_three_times_with_nothing_changing_ends_the_run() {
        let mut d = FakeDesktop::new();
        d.static_screen = true;
        let k = || ("key", json!({"combo": "tab"}));
        let script = vec![calls(&[k()]), calls(&[k()]), calls(&[k()]), calls(&[k()]), calls(&[("done", json!({"summary": "ok"}))])];
        let (r, _, _) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!(d.keys.len(), 3, "stopped after the third no-op");
        assert!(matches!(r.outcome, Outcome::NeedsYou));
    }

    #[test]
    fn stop_ends_the_run_while_the_model_thinks() {
        let mut d = FakeDesktop::new();
        let m = mock_server(vec![calls(&[("done", json!({"summary": "late"}))])], Duration::from_secs(3)).unwrap();
        let ctl = Arc::new(Control::new(Arc::new(Mutex::new(Vec::new()))));
        let c2 = ctl.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            c2.stop();
        });
        let t = Instant::now();
        let r = run_task(&cfg(Mode::Act), &Planner { url: m.url, key: None }, &mut d, &ctl, fast(), &|_| {});
        assert_eq!(r.outcome, Outcome::Stopped);
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn a_dropped_connection_is_resumed_with_the_handle() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0))]), Turn::Close, calls(&[("done", json!({"summary": "ok after reconnect"}))])];
        let (r, _, got) = run(script, Mode::Act, &mut d, nothing);
        assert_eq!(r.outcome, Outcome::Done, "{}", r.summary);
        let setups: Vec<&Value> = got.iter().filter(|v| v.get("setup").is_some()).collect();
        assert_eq!(setups.len(), 2);
        assert_eq!(setups[1]["setup"]["sessionResumption"]["handle"], "handle-1");
    }

    #[test]
    fn excluded_apps_and_own_windows_are_never_clicked() {
        let mut d = FakeDesktop::new();
        d.front = "1Password".into();
        let mut c = cfg(Mode::Act);
        c.excluded_apps = vec!["1Password".into()];
        let m = mock_server(vec![calls(&[click("Appearance", at(50.0, 110.0))]), calls(&[("done", json!({"summary": "x"}))])], Duration::from_millis(1)).unwrap();
        let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
        let r = run_task(&c, &Planner { url: m.url, key: None }, &mut d, &ctl, fast(), &|_| {});
        assert!(d.clicks.is_empty());
        assert_eq!(r.refused, 1);

        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0))]), calls(&[("done", json!({"summary": "x"}))])];
        let (r, _, _) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Sharing { on: true }) { *c.own_rects.lock().unwrap() = vec![[0.0, 0.0, 300.0, 300.0]] });
        assert!(d.clicks.is_empty());
        assert_eq!(r.refused, 1);
    }

    #[test]
    fn words_said_during_a_run_reach_the_model_with_the_next_look() {
        let mut d = FakeDesktop::new();
        let script = vec![calls(&[click("Appearance", at(50.0, 110.0))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (_, _, got) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Sharing { on: true }) { c.say("and pick Dark") });
        let tr = got.iter().find(|v| v.get("toolResponse").is_some()).unwrap();
        assert_eq!(tr["toolResponse"]["functionResponses"][0]["response"]["user_adds"], "and pick Dark");
    }
}
