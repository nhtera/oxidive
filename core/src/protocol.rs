//! The JSON lines the app shell and the core exchange. Commands come in on
//! stdin, events go out on stdout, one JSON object per line.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Do the task.
    #[default]
    Act,
    /// Ring each control and wait for the user to do it.
    Guide,
    /// Plan the first look and click nothing.
    DryRun,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Speed {
    Fast,
    #[default]
    Balanced,
    Deliberate,
}

impl Speed {
    /// How long the ghost cursor gets to reach a target before the click.
    pub fn glide_ms(self) -> u64 {
        match self {
            Speed::Fast => 0,
            Speed::Balanced => 200,
            Speed::Deliberate => 600,
        }
    }
}

fn yes() -> bool {
    true
}
fn default_model() -> String {
    "gemini-3.8-live".into()
}
fn default_width() -> usize {
    // Measured on the M4 Pro: 512 wide sent as live video after the tool
    // results is the fastest setting, and accuracy holds because clicks are
    // resolved by name.
    512
}
fn default_max_actions() -> usize {
    40
}

#[derive(Clone, Deserialize)]
pub struct TaskConfig {
    pub task: String,
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub speed: Speed,
    /// Hold every click that Accessibility could not confirm.
    #[serde(default = "yes")]
    pub strict: bool,
    #[serde(default)]
    pub excluded_apps: Vec<String>,
    /// Standing instructions from settings.
    #[serde(default)]
    pub instructions: String,
    /// The user's language (BCP 47, e.g. vi-VN): answers, questions and
    /// what Oxidive types for the user follow it.
    #[serde(default)]
    pub language: String,
    #[serde(default = "default_model")]
    pub model: String,
    /// An OpenAI-compatible chat API to plan with instead of Gemini Live,
    /// such as https://api.openai.com/v1, https://openrouter.ai/api/v1,
    /// https://ai-gateway.vercel.sh/v1 or http://localhost:11434/v1 (Ollama).
    /// Empty means Gemini Live.
    #[serde(default)]
    pub planner_url: String,
    /// Width of the screenshots sent to the model.
    #[serde(default = "default_width")]
    pub width: usize,
    /// Pad the screenshot to a square (black, below or to the right), for
    /// Claude Code, which can measure y with the ruler of x. Other planners
    /// are not affected. On unless turned off.
    #[serde(default = "yes")]
    pub square_look: bool,
    #[serde(default = "default_max_actions")]
    pub max_actions: usize,
    /// Send the fresh screenshot as live video after the tool results,
    /// instead of inside them (faster in measurements).
    #[serde(default = "yes")]
    pub frame_in_stream: bool,
    /// Background: act through Accessibility so the pointer never moves and
    /// the user can keep working; falls back to real input only when a
    /// control offers no Accessibility action.
    #[serde(default)]
    pub background: bool,
    /// Notes the planner follows in one app only, by app name. Sent only
    /// while that app is in front.
    #[serde(default)]
    pub app_notes: std::collections::HashMap<String, String>,
    /// Private mode: only this app's windows are sent (everything else is
    /// painted over), only its controls are read, and nothing outside it is
    /// clicked or opened. Empty shares the whole screen.
    #[serde(default)]
    pub private_app: String,
    /// The task is spoken: its audio comes with `voice_audio` commands and
    /// goes straight to the planner (Gemini Live), with no speech to text.
    #[serde(default)]
    pub spoken: bool,
    /// The words came from the open microphone, with no key held: anyone in
    /// the room may have said them. Such a task asks before it sends, spends,
    /// deletes or grants access, also when `bypass` is on.
    #[serde(default)]
    pub hands_free: bool,
    /// The Mac's own recognizer listens to this spoken task too, and its
    /// words come as `voice_partial` and `voice_final`.
    #[serde(default)]
    pub local_words: bool,
    /// The user was just asked "Bạn muốn hoàn tác?", and holds the talk key
    /// for this turn: "ừ" is the answer.
    #[serde(default)]
    pub undo_asked: bool,
    /// How to reverse the task before this one, when it worked on files:
    /// "hoàn tác" then means those, not a key press. Filled in by the core,
    /// never by the app.
    #[serde(skip)]
    pub last_files: Vec<UndoStep>,
    /// That was a while ago: "hoàn tác" asks first which undo is meant.
    #[serde(skip)]
    pub last_files_old: bool,
    /// Tell the planner the last few requests and their results, so a task
    /// can refer to them. The user can turn it off.
    #[serde(default = "yes")]
    pub recent_tasks: bool,
    /// Those requests as text (`recent.rs`). Filled in by the core.
    #[serde(skip)]
    pub recent: String,
    /// What an earlier pass of this task wrote down, for the planner that
    /// takes over. Filled in by the core.
    #[serde(skip)]
    pub notebook: crate::notebook::Notebook,
    /// Play the model's voice; the transcript is shown either way.
    #[serde(default)]
    pub speak: bool,
    /// Command line of the local pointing helper (scripts/pointer.py), used
    /// when Accessibility has no named control for a click. Empty turns it off.
    #[serde(default)]
    pub pointer_cmd: String,
    /// Ask before every click, keystroke and typed text, not only risky ones.
    #[serde(default)]
    pub confirm_all: bool,
    /// Check each "done" against the screen with Gemini Decision 2 before
    /// trusting it (needs a Gemini key: `decision_key`, else `key`).
    #[serde(default)]
    pub verify_done: bool,
    /// Never ask: confirmation holds go ahead at once (the user chose this
    /// in Settings). Password fields are still never touched, and "needs
    /// you" hand-overs still wait.
    #[serde(default)]
    pub bypass: bool,
    /// Route hard tasks (judged by Gemini Decision 2) to a stronger planner
    /// (`hard_model` through Gemini's OpenAI-compatible API); easy ones stay
    /// on Gemini Live.
    #[serde(default)]
    pub route: bool,
    /// Game mode for real-time games: short bounded waits that ignore what
    /// moves by itself, keys held for a time, and a local reflex loop the
    /// planner can set ("when something enters this box, press space").
    #[serde(default)]
    pub game: bool,
    /// The Game mode setting behind `game`, once the task has begun.
    #[serde(skip)]
    pub game_choice: Option<crate::game::Choice>,
    /// The local player the first look chose, with its key.
    #[serde(skip)]
    pub game_player: Option<(String, String)>,
    /// Reasoning effort for OpenAI-style planners (none, low, medium, high);
    /// empty keeps the default.
    #[serde(default)]
    pub reasoning: String,
    /// After an action, stop waiting at the first answer on screen instead
    /// of waiting for the screen to go still.
    #[serde(default)]
    pub settle_first: bool,
    #[serde(default)]
    pub hard_model: String,
    /// Set by routing: the stronger model that takes over if the first
    /// planner gets stuck or gives up. Empty: no hand-over.
    #[serde(default)]
    pub escalate_model: String,
    /// A saved recipe (planner_url "replay:<file>") that meets a screen it
    /// does not expect hands the task to Gemini Live from there.
    #[serde(default)]
    pub recipe_fallback: bool,
    /// After orders addressed to an AI are read on screen, sending, deleting,
    /// paying and opening addresses not in the request ask the user first.
    #[serde(default = "yes")]
    pub injection_guard: bool,
    /// Chrome link (beta): when a Chromium browser is in front and the user
    /// allowed remote debugging in it, offer the page's WebMCP tools and
    /// click and fill page elements by name through the page itself.
    #[serde(default)]
    pub web_link: bool,
    /// Web tasks in the background: with the Chrome link on, a task that
    /// only needs web pages runs in a window of its own behind the user's
    /// work, driven through the page itself, never the mouse or keyboard.
    #[serde(default)]
    pub bg_web: bool,
    /// Game mode turns on by itself for a task that plays a real-time game
    /// (the default; the user can choose Off or Always on instead).
    #[serde(default = "yes")]
    pub auto_game: bool,
    /// The app keeps the last two minutes of the Mac's own sound (a video, a
    /// call) and can write down what was said in it: the planner may ask for
    /// it with `hear_mac`. Off unless the user turned it on.
    #[serde(default)]
    pub mac_sound: bool,
    /// Folder for the control log (`control_log.rs`): the control names each
    /// click chose from, kept on this Mac. Empty (the default) writes nothing.
    #[serde(default)]
    pub control_log: String,
    /// The user's MCP servers (`mcpServers` JSON), offered as extra tools.
    #[serde(default)]
    pub mcp_servers: serde_json::Value,
    /// Before a click on a plain button ("OK", "Continue", "Confirm"), ask
    /// Gemini Decision 2 whether, with the text around it, the click sends,
    /// pays or deletes; if so it waits for the user like any risky click.
    #[serde(default = "yes")]
    pub check_risky: bool,
    #[serde(default)]
    pub decision_key: Option<String>,
    /// The Gemini API key. Comes over the pipe from the Keychain; never
    /// printed, logged or echoed.
    #[serde(default)]
    pub key: Option<String>,
}

impl std::fmt::Debug for TaskConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskConfig")
            .field("task", &self.task)
            .field("mode", &self.mode)
            .field("speed", &self.speed)
            .field("strict", &self.strict)
            .field("model", &self.model)
            .field("key", &self.key.as_ref().map(|_| "<set>"))
            .field("verify_done", &self.verify_done)
            .field("check_risky", &self.check_risky)
            .finish()
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum Command {
    Start(TaskConfig),
    Stop,
    Pause,
    Resume,
    /// The user's answer to a hold.
    Hold { go: bool },
    /// More words from the user during a run; they reach the model with the
    /// next look.
    Say {
        text: String,
        /// See `TaskConfig::hands_free`; from here on it holds for the run.
        #[serde(default)]
        hands_free: bool,
    },
    /// Oxidive's own windows, (x, y, w, h) in top-left screen points. Clicks
    /// there are refused.
    OwnRects { rects: Vec<[f64; 4]> },
    /// Report permissions.
    Status,
    /// The command bar opened: connect to the planner now, so the task that
    /// follows starts without waiting for the connection.
    Prewarm(TaskConfig),
    /// Reverse what the last run changed, where it can be reversed.
    Undo,
    /// Push-to-talk: the talk key went down. `key` is the Gemini key.
    VoiceStart {
        #[serde(default)]
        key: Option<String>,
        /// The on-device speech-to-text helper's command; when set, audio
        /// stays on the Mac.
        #[serde(default)]
        local: Option<String>,
        /// On-device only: names likely to be spoken (apps, controls), so
        /// Whisper spells them right, and the language code (vi, en).
        #[serde(default)]
        hint: String,
        #[serde(default)]
        language: String,
    },
    /// Base64 PCM16 mono 16 kHz audio while the talk key is held.
    VoiceAudio { data: String },
    /// The talk key came up. `drop`: nobody wants the words any more.
    VoiceEnd {
        #[serde(default)]
        drop: bool,
    },
    /// The Mac woke up or its network changed: connections opened ahead go.
    Renew,
    /// The user began to speak while the page scrolls by itself (`on`), or
    /// finished: `text` is what the Mac's recognizer made of it, and `more`
    /// says that another transcript follows as `say`.
    Talk {
        on: bool,
        #[serde(default)]
        hands_free: bool,
        #[serde(default)]
        text: String,
        #[serde(default)]
        more: bool,
    },
    /// The Mac's recognizer finished a spoken task: its last words. They come
    /// before `voice_end` or shortly after it.
    VoiceFinal { text: String },
    /// A short sentence as the Mac's English recognizer hears it, when the
    /// user's language is another one: asked only when the words in their
    /// language are no command. Sent empty when that begins, and with `done`
    /// when the words are in.
    VoiceAlso {
        text: String,
        #[serde(default)]
        done: bool,
    },
    /// The answer to `Event::HearMac`: what was said in the Mac's own sound,
    /// or why there are no words (`why`).
    MacHeard {
        id: u64,
        #[serde(default)]
        text: String,
        #[serde(default)]
        why: Option<String>,
    },
    /// Something said in the Mac's own sound after the first `HearMac` of a
    /// task. Never the user's words: it is told to the planner as data.
    MacSaid { text: String },
    /// What the Mac's own recognizer has heard so far of a spoken task, as
    /// the user speaks (the whole text so far, not only the new words).
    VoicePartial { text: String },
    Quit,
    /// The app's heartbeat; answered with a pong.
    Ping,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Thinking,
    Acting,
    Settling,
    Holding,
    Paused,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Done,
    Stopped,
    /// The run stopped because it needs the user (two refusals, a question).
    NeedsYou,
    Failed,
}

#[derive(Debug, Clone, Serialize)]
pub struct Receipt {
    pub outcome: Outcome,
    pub summary: String,
    pub looks: usize,
    pub actions: usize,
    pub secs: f64,
    pub think_ms: f64,
    pub find_ms: f64,
    pub settle_ms: f64,
    /// Screen grabs, encoding and reading the controls, in all.
    #[serde(default)]
    pub look_ms: f64,
    pub refused: usize,
    pub held: usize,
    pub unverified: usize,
    /// How to reverse what this run changed, newest first; empty when there
    /// is nothing to undo.
    pub undo: Vec<UndoStep>,
    /// True when the run did something Undo cannot reverse.
    pub undo_partial: bool,
    /// How many times the planner connection was renewed mid-task.
    #[serde(default)]
    pub reconnects: usize,
}

/// A field's text before and after some typing.
#[derive(Clone, PartialEq)]
pub struct Typed {
    pub before: String,
    pub after: String,
}

impl std::fmt::Debug for Typed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Typed({} to {} characters)", self.before.chars().count(), self.after.chars().count())
    }
}

impl Typed {
    /// What to take out of the text as it is now, and what to put back there:
    /// (start, length, old words) in UTF-16 units, as Accessibility counts.
    /// `None` when the typed words are no longer there as they were typed.
    pub fn reverse(&self, now: &str) -> Option<(usize, usize, String)> {
        let (b, a): (Vec<char>, Vec<char>) = (self.before.chars().collect(), self.after.chars().collect());
        let head = b.iter().zip(&a).take_while(|(x, y)| x == y).count();
        let tail = b[head..].iter().rev().zip(a[head..].iter().rev()).take_while(|(x, y)| x == y).count();
        let (new, old): (String, String) = (a[head..a.len() - tail].iter().collect(), b[head..b.len() - tail].iter().collect());
        let units = |s: &str| s.encode_utf16().count();
        if now == self.after {
            return Some((a[..head].iter().map(|c| c.len_utf16()).sum(), units(&new), old));
        }
        // The user wrote something since: only words that are found once, with
        // what stood before them.
        if new.trim().is_empty() {
            return None;
        }
        let lead: String = a[head.saturating_sub(12)..head].iter().collect();
        let want = format!("{lead}{new}");
        let mut at = now.match_indices(&want).map(|(i, _)| i);
        let i = at.next().filter(|_| at.next().is_none())? + lead.len();
        Some((units(&now[..i]), units(&new), old))
    }
}

impl UndoStep {
    pub fn is_file(&self) -> bool {
        matches!(self, UndoStep::MoveBack { .. } | UndoStep::RemoveCopy { .. } | UndoStep::RemoveFolder { .. })
    }
}

/// One step that reverses one change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UndoStep {
    /// Undo typing in an app's window: its own Edit > Undo, in that window.
    Keys {
        app: String,
        combo: String,
        #[serde(default)]
        window: String,
        /// The field's text around this typing. Kept in memory only: never
        /// sent, written down or logged.
        #[serde(skip)]
        text: Option<Typed>,
    },
    /// Click a switch or checkbox again, if it is still there under this name.
    Toggle { app: String, name: String, x: f64, y: f64 },
    /// A file that was moved or renamed goes back, if its place is free.
    MoveBack { from: String, to: String },
    /// A copy goes to the Trash, if nobody changed it since.
    RemoveCopy { path: String, stamp: String },
    /// A folder that was made goes, if it is empty.
    RemoveFolder { path: String },
}

/// What a card asks about: the thing itself, not the key or button pressed.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct About {
    /// "delete", "send" or "pay"; empty when the label does not say.
    pub deed: String,
    /// The first few names of what is selected, and how many there are.
    pub items: Vec<String>,
    pub count: usize,
    /// The folder or window it is in.
    pub place: String,
    /// What the dialog with the button asks, in its own words.
    pub question: String,
    /// Stands for all that is selected, also what the card does not name.
    #[serde(skip)]
    pub mark: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum Event {
    Ready { version: String },
    Pong,
    Status { accessibility: bool, screen_recording: bool },
    State { state: State, text: String, step: usize, elapsed_ms: u64 },
    /// Where the ghost cursor goes and what the caption says. Points, top-left origin.
    Aim { kind: String, caption: String, x: f64, y: f64, w: f64, h: f64 },
    /// Oxidive's own bar covers what is to be clicked: please clear this spot
    /// (points, top-left origin). `own_rects` tells once it is free.
    MakeRoom { x: f64, y: f64, w: f64, h: f64 },
    /// Ink on the overlay (Guide): a circle, arrow or highlight around a
    /// control, with a short note. Points, top-left origin. `clear` wipes
    /// earlier ink first.
    Ink { shape: String, note: String, x: f64, y: f64, w: f64, h: f64, clear: bool },
    /// An action waits for the user's go.
    /// `kind` is "confirm" (Go or Cancel; "confirm_unchecked" when the
    /// target could not be checked, which never auto-confirms) or "needs_you" (the user does
    /// something only they can do, then Continue).
    /// `pay` is there when the held click spends money, `about` when it is
    /// known or worth saying what the action is about.
    Hold {
        kind: String,
        text: String,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        pay: Option<crate::pay::PayInfo>,
        #[serde(skip_serializing_if = "Option::is_none")]
        about: Option<About>,
    },
    /// What the model said, as text.
    Said { text: String },
    /// The plan a multi-step task follows, one short step per line.
    Plan { steps: Vec<String> },
    /// The model that plans from here on: its exact id, that id as people
    /// write it, and the CLI it runs through ("Claude Code"), or empty.
    Planner { model: String, name: String, via: String },
    /// One action and its timings, for the flight recorder.
    Step { entry: serde_json::Value },
    /// Steps of a reply that were not carried out, by name, with the reason
    /// the planner was given. For the log: none of them reached the screen.
    Dropped { steps: Vec<String>, why: String },
    Refused { text: String },
    /// Screen frames are (or are no longer) being sent to the planner.
    Sharing { on: bool },
    Done(Receipt),
    /// The model's spoken reply, base64 PCM16 mono 24 kHz, sent only when
    /// spoken replies are on.
    Speech { data: String },
    /// The words so far (`voice_partial`) are a whole command that runs on
    /// this Mac: a short pause ends the turn.
    Whole { text: String },
    /// "Hoàn tất" was heard, perhaps for "hoàn tác": nothing was done, and
    /// the app asks which.
    MaybeUndo { text: String },
    /// What the user said, all of it so far; `done` when no more comes. Empty
    /// and done: nothing clear was heard. `command`: the words were carried
    /// out here as this command, without the planner.
    Heard {
        text: String,
        done: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        /// These are the running task's own words, not a turn of the voice
        /// lane whose words are still to be handled.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        task: bool,
        /// There are no words because the speech service failed, in words for the user.
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<String>,
    },
    Error { text: String },
    /// The page scrolls by itself (`on`), or stopped. While it does, speech
    /// steers it (`talk`). `next`: words that ended it and are a request of
    /// their own, to be started now.
    Glide {
        on: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        next: Option<String>,
    },
    /// Game mode: whether it is on for this task now, and the setting;
    /// `changed`: the user's words just changed the setting.
    GameMode { active: bool, choice: crate::game::Choice, changed: bool },
    /// The planner wants to know what the Mac's own sound said in the last
    /// `seconds`, in this language (a code such as en; empty: the user's).
    /// Answered with `mac_heard`; until the task ends, what is said later
    /// comes as `mac_said`.
    HearMac { id: u64, seconds: u64, language: String },
    /// What the user asked to be told about has happened, or can't be watched
    /// any more (`tell.rs`); comes long after the task's `done`.
    Told { text: String },
    /// A navigation request was carried out here, without the planner.
    Navigated { what: String },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_parse_with_defaults() {
        let c: Command = serde_json::from_str(r#"{"cmd":"start","task":"Open Settings"}"#).unwrap();
        let Command::Start(t) = c else { panic!() };
        assert_eq!((t.mode, t.speed, t.strict, t.width, t.model.as_str()), (Mode::Act, Speed::Balanced, true, 512, "gemini-3.8-live"));
        let c: Command = serde_json::from_str(r#"{"cmd":"start","task":"x","mode":"dry_run","speed":"fast","strict":false}"#).unwrap();
        assert!(matches!(c, Command::Start(TaskConfig { mode: Mode::DryRun, speed: Speed::Fast, strict: false, .. })));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"hold","go":true}"#).unwrap(), Command::Hold { go: true }));
        assert!(matches!(serde_json::from_str(r#"{"cmd":"own_rects","rects":[[1,2,3,4]]}"#).unwrap(), Command::OwnRects { .. }));
    }

    #[test]
    fn the_key_never_shows_in_debug_output() {
        let c: Command = serde_json::from_str(r#"{"cmd":"start","task":"x","key":"SECRET-123"}"#).unwrap();
        assert!(!format!("{c:?}").contains("SECRET-123"));
    }

    #[test]
    fn events_are_tagged_flat_objects() {
        let e = serde_json::to_value(Event::State { state: State::Thinking, text: "Looking at the screen".into(), step: 0, elapsed_ms: 5 }).unwrap();
        assert_eq!(e["ev"], "state");
        assert_eq!(e["state"], "thinking");
        let r = Receipt { outcome: Outcome::Done, summary: "ok".into(), looks: 1, actions: 2, secs: 1.0, think_ms: 0.0, find_ms: 0.0, settle_ms: 0.0, look_ms: 0.0, refused: 0, held: 0, unverified: 0, undo: vec![], undo_partial: false, reconnects: 0 };
        let e = serde_json::to_value(Event::Done(r)).unwrap();
        assert_eq!((e["ev"].as_str(), e["outcome"].as_str()), (Some("done"), Some("done")));
    }
}
