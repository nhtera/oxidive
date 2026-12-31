//! `oxidive-core serve`: JSON lines on stdin and stdout, for the app shell.
//! `oxidive-core run --task "..." [--mode dry_run|act|guide]`: one task from
//! a terminal, printing events. `--fake` in either uses a pretend desktop and
//! a local stand-in planner, so nothing on the Mac is touched.
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::json;

use oxidive_core::desktop::Desktop;
use oxidive_core::engine::{Control, Planner, run_task, run_undo};
use oxidive_core::fake::FakeDesktop;
use oxidive_core::live::{GOOGLE_WS, MockServer, Turn, calls, mock_server};
use oxidive_core::protocol::{Command, Event, Mode, Outcome, Receipt, TaskConfig, UndoStep};
use oxidive_core::recent::{Recent, Words};
use oxidive_core::settle::Policy;

type Emit = Arc<dyn Fn(Event) + Send + Sync>;

/// A canned task for the fake desktop: a verified click, a typed word, a
/// risky click that is held, then done.
fn fake_planner() -> Result<MockServer> {
    let script = vec![
        calls(&[("click", json!({"label": "Appearance", "x": 100, "y": 192})), ("type_text", json!({"text": "dark"}))]),
        calls(&[("click", json!({"label": "Send", "x": 860, "y": 92}))]),
        calls(&[("done", json!({"summary": "Finished the practice task on the pretend screen"}))]),
    ];
    mock_server(script, Duration::from_millis(600))
}

/// The desktop for a task: a web task with the background setting on gets a
/// window of its own in Chrome; anything else, or a failure there, gets the
/// real desktop.
fn open_desktop_for(cfg: &TaskConfig, fake: bool) -> Result<Box<dyn Desktop>> {
    // Navigation is about the window the user is looking at.
    let nav = oxidive_core::nav::parse(&cfg.task).is_some();
    if !fake && !nav && let Some(d) = oxidive_core::browser_lane::BrowserDesktop::for_task(cfg) {
        return Ok(Box::new(d));
    }
    open_desktop(fake)
}

/// Voice tests without a screen (debug builds): one long page for every task,
/// whose position goes to `path`, a line with the time and place per change.
#[cfg(debug_assertions)]
fn fake_page(path: String) -> Arc<Mutex<oxidive_core::fake::FakePage>> {
    static PAGE: std::sync::OnceLock<Arc<Mutex<oxidive_core::fake::FakePage>>> = std::sync::OnceLock::new();
    PAGE.get_or_init(|| {
        let page = oxidive_core::fake::FakePage::new(100_000.0);
        let p = page.clone();
        std::thread::spawn(move || {
            let mut was = -1.0;
            while let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
                let now = p.lock().map(|p| p.pos).unwrap_or(was);
                if now != was {
                    was = now;
                    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
                    let _ = writeln!(f, "{t:.3} {now}");
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        page
    })
    .clone()
}

fn open_desktop(fake: bool) -> Result<Box<dyn Desktop>> {
    if fake {
        #[allow(unused_mut)]
        let mut d = FakeDesktop::new();
        #[cfg(debug_assertions)]
        {
            d.shot = std::env::var("OXIDIVE_FAKE_SHOT").ok();
            if let Ok(dir) = std::env::var("OXIDIVE_FAKE_DECK") {
                let dir = PathBuf::from(dir);
                let screens = serde_json::from_str(&std::fs::read_to_string(dir.join("deck.json"))?)?;
                let log = PathBuf::from(std::env::var("OXIDIVE_FAKE_DECK_LOG").unwrap_or_default());
                d.deck = Some(oxidive_core::fake::Deck { dir, screens, at: 0, log });
                d.front = "Safari".into();
                d.show_screen(0);
            }
        }
        #[cfg(debug_assertions)]
        if let Ok(path) = std::env::var("OXIDIVE_FAKE_PAGE") {
            d.page = Some(fake_page(path));
            // Its titles, "Pricing|Bảng giá", and three matches for any search.
            if let Ok(list) = std::env::var("OXIDIVE_FAKE_HEADINGS") {
                d.headings = list.split('|').enumerate().map(|(i, t)| oxidive_core::nav::Part { text: t.into(), kind: "heading".into(), y: 900.0 * (i + 1) as f64 }).collect();
                d.find_count = Some((1, 3));
                d.focused_role = "AXTextField".into();
            }
            if let Ok(app) = std::env::var("OXIDIVE_FAKE_FRONT") {
                d.slideshow = Some(app == "Keynote");
                d.front = app;
            }
        }
        return Ok(Box::new(d));
    }
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(oxidive_core::macos::MacDesktop::open()?))
    }
    #[cfg(not(target_os = "macos"))]
    bail!("only macOS has a real desktop; pass --fake")
}

const GEMINI_OPENAI: &str = "https://generativelanguage.googleapis.com/v1beta/openai";

/// Hard tasks go to a stronger planner. Only for Gemini Live with a key,
/// typed tasks, and never for instant commands or replays. Returns a note
/// for the user when it switched.
fn route(cfg: &mut TaskConfig) -> Option<String> {
    if !cfg.route || cfg.spoken || !cfg.planner_url.trim().is_empty() || oxidive_core::instant::is_undo(&cfg.task) || oxidive_core::instant::parse(&cfg.task).is_some() {
        return None;
    }
    let nav = oxidive_core::nav::parse(&cfg.task).is_some();
    let key = cfg.key.clone().filter(|k| !k.is_empty()).or_else(|| std::env::var("GEMINI_API_KEY").ok())?;
    let model = Some(cfg.hard_model.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or_else(|| "gemini-3.8-flash".into());
    let url = std::env::var("OXIDIVE_DECISION_URL").unwrap_or_else(|_| oxidive_core::decision::URL.to_string());
    cfg.key = Some(key.clone());
    // "Scroll down" needs no judging; if it is handed over after all, the
    // stronger model still stands by.
    // Nor does "play this game": a plan made without seeing the screen went
    // looking for a browser and left the game that was in front.
    if nav || oxidive_core::game::in_front(&cfg.task) {
        cfg.escalate_model = model;
        return None;
    }
    // Hard tasks plan with the stronger model from the start: measured,
    // letting Gemini Live try first made them slower (it often claimed a
    // result it did not have). Easy ones stay on Live, and the stronger
    // model takes over only if Live gets stuck or gives up.
    if oxidive_core::decision::is_hard(&url, &key, &cfg.task).unwrap_or(false) {
        // The user's own Claude Code or Codex plan, when picked in Settings.
        if let Some((kind, _)) = oxidive_core::cli_planner::parse(&model) {
            cfg.planner_url = model.clone();
            cfg.model = String::new();
            return Some(format!("A multi-step task: planning with {}", oxidive_core::cli_planner::label(kind)));
        }
        // Plan with the stronger model once, then let Gemini Live carry the
        // plan out step by step (fast), with the stronger model taking over
        // if Live goes nowhere. OXIDIVE_PLAN_FIRST=0 plans every step with
        // the stronger model instead.
        if std::env::var("OXIDIVE_PLAN_FIRST").map(|v| v != "0").unwrap_or(true) {
            if let Some(plan) = plan_once(&key, &model, &cfg.task, &cfg.recent, &cfg.language) {
                cfg.task = format!("{}\n\nA plan for this task from a stronger model (follow it, adapt it to what the screen shows, and check the result before done):\n{plan}", cfg.task);
                cfg.escalate_model = model.clone();
                return Some(format!("A multi-step task: planned with {model}\n{plan}"));
            }
        }
        cfg.planner_url = GEMINI_OPENAI.into();
        cfg.model = model.clone();
        return Some(format!("A multi-step task: planning with {model}"));
    }
    cfg.escalate_model = model;
    None
}

/// A short numbered plan of UI steps, from the stronger model, text only.
fn plan_once(key: &str, model: &str, task: &str, recent: &str, language: &str) -> Option<String> {
    let lang = if language.starts_with("vi") { " Write the steps in Vietnamese." } else { "" };
    let body = json!({
        "model": model,
        "reasoning_effort": "low",
        "max_tokens": 400,
        "messages": [
            {"role": "system", "content": format!("You plan tasks for an assistant that operates a Mac's apps with clicks, typing and keys. Reply with a numbered list of at most 8 short, concrete UI steps (which app, which control, what to type, which shortcut), and nothing else. Prefer keyboard shortcuts and direct addresses where they are reliable.{lang}")},
            {"role": "user", "content": if recent.is_empty() { task.to_string() } else { format!("{task}\n\n{recent}") }},
        ],
    });
    let v = oxidive_core::http_planner::post_with_retries(&format!("{GEMINI_OPENAI}/chat/completions"), Some(key), &body, &[800]).ok()?;
    let text = v["choices"][0]["message"]["content"].as_str()?.trim().to_string();
    (text.lines().filter(|l| l.trim_start().chars().next().is_some_and(|c| c.is_ascii_digit())).count() >= 2).then_some(text)
}

fn planner_for(cfg: &TaskConfig, fake: bool) -> Result<(Planner, Option<MockServer>)> {
    // Instant commands never reach a planner, so they need no key.
    if oxidive_core::instant::parse(&cfg.task).is_some() {
        return Ok((Planner { url: String::new(), key: None }, None));
    }
    // Voice navigation may hand its request over, but works without a key.
    if !cfg.spoken && oxidive_core::nav::parse(&cfg.task).is_some() {
        return planner_with_key(cfg, fake).or_else(|_| Ok((Planner { url: String::new(), key: None }, None)));
    }
    planner_with_key(cfg, fake)
}

fn planner_with_key(cfg: &TaskConfig, fake: bool) -> Result<(Planner, Option<MockServer>)> {
    // For testing the whole app on the real desktop without a key.
    if let Ok(labels) = std::env::var("OXIDIVE_STAND_IN") {
        let m = stand_in(&labels)?;
        return Ok((Planner { url: m.url.clone(), key: None }, Some(m)));
    }
    // OXIDIVE_FAKE_PLANNER=real: the real planner over the pretend screen, to
    // see what it makes of speech (debug builds).
    let real = cfg!(debug_assertions) && std::env::var("OXIDIVE_FAKE_PLANNER").is_ok_and(|v| v == "real");
    if fake && !real {
        let m = fake_planner()?;
        return Ok((Planner { url: m.url.clone(), key: None }, Some(m)));
    }
    // Replay a recorded run: no model, no key.
    if let Some(path) = cfg.planner_url.trim().strip_prefix("replay:") {
        let log = std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
        let (_, turns) = oxidive_core::live::replay_script(&log)?;
        let m = oxidive_core::live::mock_server(turns, std::time::Duration::from_millis(0))?;
        return Ok((Planner { url: m.url.clone(), key: None }, Some(m)));
    }
    // Claude Code or Codex, signed in on this Mac: no key of Oxidive's.
    if oxidive_core::cli_planner::parse(&cfg.planner_url).is_some() {
        return Ok((Planner { url: cfg.planner_url.trim().to_string(), key: None }, None));
    }
    // Another provider: its own address, and a key unless it runs locally.
    if !cfg.planner_url.trim().is_empty() {
        let local = cfg.planner_url.contains("://localhost") || cfg.planner_url.contains("://127.0.0.1");
        let key = cfg.key.clone().filter(|k| !k.is_empty()).or_else(|| std::env::var("OXIDIVE_PLANNER_KEY").ok());
        if key.is_none() && !local {
            bail!("no key for {}: add it in Oxidive settings", cfg.planner_url);
        }
        return Ok((Planner { url: cfg.planner_url.trim().to_string(), key }, None));
    }
    let key = cfg.key.clone().filter(|k| !k.is_empty()).or_else(|| std::env::var("GEMINI_API_KEY").ok()).context("no Gemini API key: add it in Oxidive settings")?;
    let url = std::env::var("OXIDIVE_LIVE_URL").unwrap_or_else(|_| GOOGLE_WS.to_string());
    Ok((Planner { url, key: Some(key) }, None))
}

fn runs_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join("Library/Application Support/Oxidive/runs")
}

/// Every event of a task goes to a JSON lines file, for the flight recorder.
fn recorder(task: &str) -> Option<Arc<Mutex<std::fs::File>>> {
    let dir = runs_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    let mut f = std::fs::File::create(dir.join(format!("{stamp}.jsonl"))).ok()?;
    let _ = writeln!(f, "{}", json!({"ev": "task", "task": task, "at": stamp}));
    Some(Arc::new(Mutex::new(f)))
}

fn status() -> Event {
    #[cfg(target_os = "macos")]
    {
        Event::Status { accessibility: oxidive_core::macos::accessibility_trusted(), screen_recording: oxidive_core::macos::screen_recording_allowed() }
    }
    #[cfg(not(target_os = "macos"))]
    Event::Status { accessibility: false, screen_recording: false }
}

fn serve(fake: bool) -> Result<()> {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let emit: Emit = {
        let out = out.clone();
        Arc::new(move |e: Event| {
            if let (Ok(line), Ok(mut o)) = (serde_json::to_string(&e), out.lock()) {
                let _ = writeln!(o, "{line}");
                let _ = o.flush();
            }
        })
    };
    emit(Event::Ready { version: env!("CARGO_PKG_VERSION").into() });
    let own_rects = Arc::new(Mutex::new(Vec::new()));
    // The voice lane runs on its own thread and connection.
    let (voice_tx, voice_rx) = std::sync::mpsc::channel::<oxidive_core::voice::VoiceMsg>();
    {
        let emit = emit.clone();
        let url = std::env::var("OXIDIVE_LIVE_URL").unwrap_or_else(|_| GOOGLE_WS.to_string());
        std::thread::spawn(move || oxidive_core::voice::run(&url, voice_rx, &*emit));
    }
    // The last run's undo plan and when it ended, kept for an Undo from the
    // receipt card, or for "hoàn tác" right after work on files.
    let last_undo: Arc<Mutex<(Vec<UndoStep>, std::time::Instant)>> = Arc::new(Mutex::new((Vec::new(), std::time::Instant::now())));
    // The last few requests and their results, for the next task to refer to.
    let recent: Arc<Mutex<Recent>> = Arc::default();
    let mut current: Option<(Arc<Control>, std::thread::JoinHandle<()>)> = None;
    // Held by a task for as long as its thread lives, so two never act at once.
    let turn: Arc<Mutex<()>> = Arc::new(Mutex::new(()));
    // The running task was spoken: the talk key's audio goes to it.
    let mut spoken_task = false;
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let cmd: Command = match serde_json::from_str(&line) {
            Ok(c) => c,
            // Never echo the line: it may carry the key.
            Err(e) => {
                emit(Event::Error { text: format!("bad command: {}", e.to_string().split(" at line").next().unwrap_or("")) });
                continue;
            }
        };
        let running = current.as_ref().filter(|(_, h)| !h.is_finished()).map(|(c, _)| c.clone());
        match cmd {
            Command::Start(cfg) => {
                // One that was told to stop, or has said it is done, is on its
                // way out: the new one waits for it on its own thread, where
                // Stop still reaches it.
                if running.as_ref().is_some_and(|c| !c.stopped() && !c.is_over()) {
                    emit(Event::Error { text: "a task is already running".into() });
                    continue;
                }
                spoken_task = cfg.spoken;
                if cfg.task.trim().is_empty() && !cfg.spoken {
                    emit(Event::Error { text: "the task is empty".into() });
                    continue;
                }
                let ctl = Arc::new(Control::new(own_rects.clone()));
                let (c2, emit2, undo2) = (ctl.clone(), emit.clone(), last_undo.clone());
                let recent2 = recent.clone();
                let mut cfg = cfg;
                let turn = turn.clone();
                let handle = std::thread::spawn(move || {
                    let _turn = match my_turn(&turn, &c2) {
                        Ok(g) => g,
                        Err((outcome, why)) => {
                            emit2(ended(outcome, why));
                            return;
                        }
                    };
                    if let Ok(u) = undo2.lock() {
                        cfg.last_files = files_to_undo(&u.0);
                        cfg.last_files_old = u.1.elapsed().as_secs() >= 120;
                    }
                    // Private mode neither uses nor adds to them; switched
                    // off, those kept so far go too.
                    let keep = cfg.recent_tasks && cfg.private_app.trim().is_empty();
                    if let Ok(mut r) = recent2.lock() {
                        if !cfg.recent_tasks {
                            r.clear();
                        }
                        cfg.recent = if keep { r.text() } else { String::new() };
                    }
                    let words = Arc::new(Mutex::new(Words::of(&cfg.task)));
                    let words2 = words.clone();
                    let rec = recorder(&cfg.task);
                    let emit3 = emit2.clone();
                    let c3 = c2.clone();
                    let log = move |e: Event| {
                        if let Ok(mut w) = words2.lock() {
                            w.see(&e);
                        }
                        if matches!(e, Event::Done(_)) {
                            c3.over();
                        }
                        if let Some(r) = &rec {
                            if let (Ok(line), Ok(mut f)) = (serde_json::to_string(&e), r.lock()) {
                                let _ = writeln!(f, "{line}");
                            }
                        }
                        emit3(e);
                    };
                    if let Some(note) = route(&mut cfg) {
                        // The first line is the note; any lines after it are the plan.
                        let mut lines = note.lines();
                        let head = lines.next().unwrap_or("").to_string();
                        let steps: Vec<String> = lines.map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                        log(Event::State { state: oxidive_core::protocol::State::Thinking, text: head, step: 0, elapsed_ms: 0 });
                        if !steps.is_empty() {
                            log(Event::Plan { steps });
                        }
                    }
                    let started = planner_for(&cfg, fake).and_then(|(p, m)| open_desktop_for(&cfg, fake).map(|d| (p, m, d)));
                    match started {
                        Ok((planner, _mock, mut d)) => {
                            let r = run_task(&cfg, &planner, d.as_mut(), &c2, Policy::default(), &log);
                            if let (true, Ok(mut all), Ok(w)) = (keep, recent2.lock(), words.lock()) {
                                all.add(&w, &r);
                            }
                            if let Ok(mut u) = undo2.lock() {
                                // "Hoàn tất" asked about, or nothing heard: the
                                // task before is still the last one that did anything.
                                if r.actions > 0 || !r.undo.is_empty() {
                                    *u = (r.undo, std::time::Instant::now());
                                }
                            }
                        }
                        Err(e) => {
                            log(Event::Error { text: format!("{e:#}") });
                        }
                    }
                });
                current = Some((ctl, handle));
            }
            Command::Stop => {
                if let Some(c) = running {
                    c.stop();
                    // The talk key's audio is no longer its own.
                    spoken_task = false;
                }
            }
            Command::Pause => {
                if let Some(c) = running {
                    c.pause();
                }
            }
            Command::Resume => {
                if let Some(c) = running {
                    c.resume();
                }
            }
            Command::Hold { go } => {
                if let Some(c) = running {
                    c.answer_hold(go);
                }
            }
            Command::Say { text, hands_free } => {
                if let Some(c) = running {
                    if hands_free {
                        c.heard_hands_free();
                    }
                    c.say(&text);
                }
            }
            Command::OwnRects { rects } => {
                if let Ok(mut r) = own_rects.lock() {
                    *r = rects;
                }
            }
            Command::Status => emit(status()),
            Command::Ping => emit(Event::Pong),
            Command::Prewarm(cfg) => {
                if running.is_none() {
                    std::thread::spawn(move || {
                        // Only a real planner: a stand-in lives with its task.
                        if let Ok((planner, None)) = planner_for(&cfg, fake) {
                            oxidive_core::engine::prewarm(&planner, &cfg.model, cfg.web_link, cfg.mac_sound, &cfg.language);
                        }
                    });
                }
            }
            Command::VoiceStart { key, local, hint, language } => {
                let key = key.filter(|k| !k.is_empty()).or_else(|| std::env::var("GEMINI_API_KEY").ok());
                let _ = voice_tx.send(oxidive_core::voice::VoiceMsg::Start { key, local, hint, language });
            }
            Command::VoiceAudio { data } => match running.as_ref().filter(|_| spoken_task) {
                Some(c) => c.push_audio(data),
                None => {
                    let _ = voice_tx.send(oxidive_core::voice::VoiceMsg::Audio(data));
                }
            },
            Command::VoicePartial { text } => {
                if oxidive_core::nav::whole_command(&text) {
                    emit(Event::Whole { text: text.clone() });
                }
                if let Some(c) = running.as_ref() {
                    if c.gliding() {
                        c.talk_words(&text);
                    } else if spoken_task {
                        c.set_partial(&text);
                    }
                }
            }
            Command::VoiceAlso { text, done } => {
                if let Some(c) = running.as_ref() {
                    c.set_also(&text, done);
                }
            }
            Command::MacHeard { id, text, why } => {
                if let Some(c) = running {
                    c.mac_heard(id, text, why);
                }
            }
            Command::MacSaid { text } => {
                if let Some(c) = running {
                    c.mac_said(&text);
                }
            }
            Command::VoiceFinal { text } => {
                if let Some(c) = running {
                    c.set_final(&text);
                }
            }
            Command::Talk { on, hands_free, text, more } => {
                if let Some(c) = running {
                    c.talk(on, hands_free, &text, more);
                }
            }
            Command::Renew => {
                oxidive_core::engine::drop_prewarmed();
                let _ = voice_tx.send(oxidive_core::voice::VoiceMsg::Renew);
            }
            Command::VoiceEnd { drop } => match running.as_ref().filter(|_| spoken_task) {
                Some(c) => {
                    c.end_audio();
                    spoken_task = false;
                }
                None => {
                    let _ = voice_tx.send(if drop { oxidive_core::voice::VoiceMsg::Drop } else { oxidive_core::voice::VoiceMsg::End });
                }
            },
            Command::Undo => {
                if running.is_some() {
                    emit(Event::Error { text: "stop the running task before undoing".into() });
                    continue;
                }
                let steps = last_undo.lock().map(|mut u| std::mem::take(&mut u.0)).unwrap_or_default();
                if steps.is_empty() {
                    emit(Event::Error { text: "nothing to undo".into() });
                    continue;
                }
                if let Ok(mut r) = recent.lock() {
                    r.undone();
                }
                let emit2 = emit.clone();
                let turn = turn.clone();
                let handle = std::thread::spawn(move || {
                    let _turn = turn.lock().unwrap_or_else(|e| e.into_inner());
                    let result = open_desktop(fake).and_then(|mut d| run_undo(&steps, d.as_mut(), &*emit2));
                    let summary = result.unwrap_or_else(|e| format!("Undo failed: {e:#}"));
                    emit2(ended(Outcome::Done, summary));
                });
                current = Some((Arc::new(Control::new(own_rects.clone())), handle));
            }
            Command::Quit => break,
        }
    }
    if let Some((c, h)) = current {
        c.stop();
        let _ = h.join();
    }
    Ok(())
}

/// The whole undo plan of the last task that did anything, when it worked on
/// files.
fn files_to_undo(steps: &[UndoStep]) -> Vec<UndoStep> {
    if steps.iter().any(UndoStep::is_file) { steps.to_vec() } else { Vec::new() }
}

/// Wait up to 2 s for the task before this one, which was told to stop.
fn my_turn<'a>(turn: &'a Mutex<()>, ctl: &Control) -> std::result::Result<std::sync::MutexGuard<'a, ()>, (Outcome, String)> {
    let t = std::time::Instant::now();
    loop {
        match turn.try_lock() {
            Ok(g) => return Ok(g),
            // A task that panicked is over too.
            Err(std::sync::TryLockError::Poisoned(e)) => return Ok(e.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => {}
        }
        if ctl.stopped() {
            return Err((Outcome::Stopped, "Stopped".into()));
        }
        if t.elapsed() > Duration::from_secs(2) {
            return Err((Outcome::Failed, "The task before this one is still stopping, so this one did not start. Try again in a moment.".into()));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A receipt for something that took no looks and no actions of its own.
fn ended(outcome: Outcome, summary: String) -> Event {
    Event::Done(Receipt {
        outcome, summary, looks: 0, actions: 0, secs: 0.0, think_ms: 0.0, find_ms: 0.0, settle_ms: 0.0, look_ms: 0.0,
        refused: 0, held: 0, unverified: 0, undo: vec![], undo_partial: false, reconnects: 0,
    })
}

fn arg(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
}

/// A stand-in planner that clicks each named control in turn, one per look,
/// aiming at the screen centre so the resolver has to find it by name.
fn stand_in(labels: &str) -> Result<MockServer> {
    let mut script: Vec<Turn> = labels.split(',').map(|l| calls(&[("click", json!({"label": l.trim(), "x": 500, "y": 500}))])).collect();
    script.push(calls(&[("done", json!({"summary": "stand-in script finished"}))]));
    mock_server(script, Duration::from_millis(300))
}

/// One call of the files tool, without a planner: `files '{"op":…}'`. Only in
/// a test copy that was built for one temporary folder, to show that it
/// reaches nothing else. Every question is answered yes.
fn files(args: &[String]) -> Result<()> {
    use oxidive_core::files;
    if files::BUILT_FOR.is_none() {
        bail!("only for a test copy built with OXIDIVE_BUILD_FILES_ROOT");
    }
    let call: serde_json::Value = serde_json::from_str(args.get(1).context("give the call as JSON")?)?;
    let mut undo = Vec::new();
    match files::run(&call, &files::home(), &|| false, &mut |b| { println!("ASKED: {} {} files, {} to {}", b.op, b.count(), b.from, b.to); Some(true) }, &mut undo) {
        Ok((v, _)) => println!("{v}"),
        Err(e) => println!("REFUSED: {e:#}"),
    }
    Ok(())
}

/// One task from a terminal. Live clicking needs `--mode act`.
/// `--stand-in "A,B"` drives the real desktop with a scripted planner.
fn run(args: &[String], fake: bool) -> Result<()> {
    let task = arg(args, "--task").context("pass --task \"what to do\"")?;
    let mode = arg(args, "--mode").unwrap_or_else(|| "dry_run".into());
    let cfg: TaskConfig = serde_json::from_value(json!({
        "task": task, "mode": mode,
        "speed": arg(args, "--speed").unwrap_or_else(|| "balanced".into()),
        "width": arg(args, "--width").and_then(|w| w.parse::<usize>().ok()).unwrap_or(512),
        "square_look": !args.iter().any(|a| a == "--no-square-look"),
        "frame_in_stream": arg(args, "--frame-in").as_deref() != Some("response"),
        "max_actions": arg(args, "--max-actions").and_then(|w| w.parse::<usize>().ok()).unwrap_or(40),
        "pointer_cmd": std::env::var("OXIDIVE_POINTER").unwrap_or_default(),
        "background": args.iter().any(|a| a == "--background"),
        "planner_url": arg(args, "--planner-url").unwrap_or_default(),
        "private_app": arg(args, "--private-app").unwrap_or_default(),
        "spoken": arg(args, "--audio").is_some(),
        "verify_done": args.iter().any(|a| a == "--verify-done"),
        "route": args.iter().any(|a| a == "--route"),
        "game": args.iter().any(|a| a == "--game"),
        "web_link": args.iter().any(|a| a == "--web-link"),
        "bg_web": args.iter().any(|a| a == "--bg-web"),
        "language": arg(args, "--language").unwrap_or_default(),
        // --mcp-config <file>: the user's MCP servers, as mcpServers JSON.
        "mcp_servers": arg(args, "--mcp-config").and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).unwrap_or_default(),
        "settle_first": arg(args, "--settle").as_deref() == Some("first"),
        "model": arg(args, "--model").unwrap_or_else(|| "gemini-3.8-live".into()),
    }))?;
    if cfg.mode == Mode::Act && !fake {
        eprintln!("LIVE: this will click and type. Move the mouse to pause, Ctrl-C to stop.");
    }
    let mut cfg = cfg;
    if let Some(note) = route(&mut cfg) {
        eprintln!("ROUTE: {note}");
    }
    let (planner, _mock) = match arg(args, "--stand-in") {
        Some(labels) => {
            let m = stand_in(&labels)?;
            (Planner { url: m.url.clone(), key: None }, Some(m))
        }
        None => planner_for(&cfg, fake)?,
    };
    let mut d = open_desktop_for(&cfg, fake)?;
    let yes_holds = args.iter().any(|a| a == "--yes-holds");
    let ctl = Arc::new(Control::new(Arc::new(Mutex::new(Vec::new()))));
    // --audio speech.raw (PCM16 mono 16 kHz): say the task to the planner in
    // real time, as the talk key would, instead of typing it.
    if let Some(path) = arg(args, "--audio") {
        use base64::Engine as _;
        let pcm = std::fs::read(&path)?;
        let c = ctl.clone();
        std::thread::spawn(move || {
            for chunk in pcm.chunks(3200) {
                c.push_audio(base64::engine::general_purpose::STANDARD.encode(chunk));
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            c.end_audio();
            eprintln!("(talk key released)");
        });
    }
    // --partials words.tsv: what the Mac's recognizer heard and when, one
    // "milliseconds<TAB>text so far" per line, replayed alongside --audio
    // (a recording of a real recognizer run, for repeatable tests).
    if let Some(path) = arg(args, "--partials") {
        let lines: Vec<(u64, String)> = std::fs::read_to_string(&path)?
            .lines()
            .filter_map(|l| l.split_once('\t').and_then(|(t, x)| Some((t.trim().parse().ok()?, x.to_string()))))
            .collect();
        let c = ctl.clone();
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            for (at, text) in lines {
                let wait = std::time::Duration::from_millis(at).saturating_sub(t0.elapsed());
                std::thread::sleep(wait);
                c.set_partial(&text);
            }
        });
    }
    // --prewarm: open the planner session first, as the command bar does.
    if args.iter().any(|a| a == "--prewarm") {
        oxidive_core::engine::prewarm(&planner, &cfg.model, cfg.web_link, cfg.mac_sound, &cfg.language);
    }
    // Terminal runs are recorded too, so they can be replayed.
    let rec = if fake { None } else { recorder(&cfg.task) };
    let receipt = run_task(&cfg, &planner, d.as_mut(), &ctl, Policy::default(), &|e| {
        if let (Some(r), Ok(line)) = (&rec, serde_json::to_string(&e)) {
            if let Ok(mut f) = r.lock() {
                let _ = writeln!(f, "{line}");
            }
        }
        // Nobody can press Resume in a terminal run: a pause ends it.
        if let Event::State { state: oxidive_core::protocol::State::Paused, .. } = &e {
            eprintln!("PAUSED (the pointer moved): stopping the terminal run.");
            ctl.stop();
        }
        if let Event::Hold { text, kind, .. } = &e {
            // --yes-holds is for supervised test runs only. It never approves
            // what text on screen asked for (an injection hold).
            let go = yes_holds && kind != "injection";
            eprintln!("HOLD: {text}. Answering {}.", if go { "go (--yes-holds)" } else { "no (terminal runs confirm only with --yes-holds)" });
            ctl.answer_hold(go);
        }
        if let Ok(line) = serde_json::to_string(&e) {
            println!("{line}");
        }
    });
    if let Ok(expr) = std::env::var("OXIDIVE_BG_CHECK") {
        eprintln!("BG_CHECK {}", d.page_eval(&expr).unwrap_or(serde_json::Value::Null));
    }
    eprintln!("\n{:?}: {} ({} looks, {} actions, {:.1} s)", receipt.outcome, receipt.summary, receipt.looks, receipt.actions, receipt.secs);
    Ok(())
}

/// Transcribe a raw PCM16 mono 16 kHz file through the voice lane, as if the
/// talk key were held for its length. For testing without a microphone.
fn transcribe(args: &[String]) -> Result<()> {
    use base64::Engine as _;
    let path = arg(args, "--file").context("pass --file audio.raw (PCM16 mono 16 kHz)")?;
    let pcm = std::fs::read(path)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let url = std::env::var("OXIDIVE_LIVE_URL").unwrap_or_else(|_| GOOGLE_WS.to_string());
    let done = Arc::new(Mutex::new(None::<String>));
    let d2 = done.clone();
    let t0 = std::time::Instant::now();
    std::thread::spawn(move || {
        oxidive_core::voice::run(&url, rx, &move |e| {
            if let Event::Heard { text, done, .. } = &e {
                println!("{:>6.0} ms  {} {text}", t0.elapsed().as_secs_f64() * 1e3, if *done { "FINAL" } else { "     " });
                if *done {
                    *d2.lock().unwrap() = Some(text.clone());
                }
            }
            if let Event::Error { text } = &e {
                eprintln!("error: {text}");
            }
        })
    });
    tx.send(oxidive_core::voice::VoiceMsg::Start { key: std::env::var("GEMINI_API_KEY").ok(), local: std::env::var("OXIDIVE_STT").ok(), hint: std::env::var("OXIDIVE_STT_HINT").unwrap_or_default(), language: arg(args, "--language").unwrap_or_default() })?;
    // 100 ms chunks in real time, as a microphone would deliver them.
    for chunk in pcm.chunks(3200) {
        tx.send(oxidive_core::voice::VoiceMsg::Audio(base64::engine::general_purpose::STANDARD.encode(chunk)))?;
        std::thread::sleep(Duration::from_millis(100));
    }
    let released = std::time::Instant::now();
    tx.send(oxidive_core::voice::VoiceMsg::End)?;
    while done.lock().unwrap().is_none() && released.elapsed() < Duration::from_secs(120) {
        std::thread::sleep(Duration::from_millis(20));
    }
    eprintln!("final text {:.0} ms after the key came up", released.elapsed().as_secs_f64() * 1e3);
    Ok(())
}

/// Ask the local pointing model where a target is in an image (for testing).
fn point(args: &[String]) -> Result<()> {
    let cmd = std::env::var("OXIDIVE_POINTER").context("set OXIDIVE_POINTER to the helper's command")?;
    let image = arg(args, "--image").context("pass --image crop.png")?;
    let target = arg(args, "--target").context("pass --target \"the Save button\"")?;
    let t = std::time::Instant::now();
    let mut p = oxidive_core::pointer::Pointer::start(&cmd)?;
    eprintln!("helper ready in {:.1} s", t.elapsed().as_secs_f64());
    for _ in 0..3 {
        let t = std::time::Instant::now();
        let (x, y) = p.point(&image, &target)?;
        println!("{target}: ({x}, {y}) on the 0-1000 grid, {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    }
    Ok(())
}

/// What is missing, and how to fix it, in plain words.
fn doctor() -> Result<()> {
    let ok = |b: bool| if b { "ok  " } else { "FIX " };
    #[cfg(target_os = "macos")]
    {
        let ax = oxidive_core::macos::accessibility_trusted();
        let sr = oxidive_core::macos::screen_recording_allowed();
        println!("{} Accessibility permission{}", ok(ax), if ax { "" } else { ": System Settings > Privacy & Security > Accessibility" });
        println!("{} Screen Recording permission{}", ok(sr), if sr { "" } else { ": System Settings > Privacy & Security > Screen & System Audio Recording" });
    }
    let key = std::env::var("GEMINI_API_KEY").ok().filter(|k| !k.is_empty());
    println!("{} Gemini key in GEMINI_API_KEY{}", ok(key.is_some()), if key.is_some() { "" } else { " (the app keeps it in the Keychain instead)" });
    if let Some(k) = key.as_deref() {
        let url = std::env::var("OXIDIVE_LIVE_URL").unwrap_or_else(|_| GOOGLE_WS.to_string());
        let t = std::time::Instant::now();
        // OXIDIVE_MODEL checks another Live model with the same setup.
        let model = std::env::var("OXIDIVE_MODEL").ok().filter(|m| !m.trim().is_empty()).unwrap_or_else(|| "gemini-3.8-live".into());
        let planner = oxidive_core::live::Live::connect(&url, Some(k), &oxidive_core::live::setup_message(&model, "ping", oxidive_core::engine::declarations(), None, ""));
        match planner {
            Ok(l) => {
                println!("ok   planner {model} answers ({:.0} ms)", t.elapsed().as_secs_f64() * 1e3);
                l.close();
            }
            Err(e) => println!("FIX  planner: {e:#}"),
        }
        let t = std::time::Instant::now();
        match oxidive_core::live::Live::connect(&url, Some(k), &oxidive_core::voice::setup(true, "vi-VN")) {
            Ok(l) => {
                println!("ok   voice {} answers ({:.0} ms)", oxidive_core::voice::MODEL, t.elapsed().as_secs_f64() * 1e3);
                l.close();
            }
            Err(e) => println!("FIX  voice: {e:#}"),
        }
    }
    match std::env::var("OXIDIVE_POINTER").ok().filter(|c| !c.trim().is_empty()) {
        Some(cmd) => match oxidive_core::pointer::Pointer::start(&cmd) {
            Ok(_) => println!("ok   local pointing model starts"),
            Err(e) => println!("FIX  local pointing model: {e:#}"),
        },
        None => println!("--   local pointing model not configured (optional; see docs/DEVELOPMENT.md)"),
    }
    Ok(())
}

/// Run the local reflex loop alone, with no planner: measure how fast it
/// looks and whether it keeps a game going. `--area x,y,w,h` in points.
fn reflex(args: &[String], fake: bool) -> Result<()> {
    let a: Vec<f64> = arg(args, "--area").context("pass --area x,y,w,h (points)")?.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    anyhow::ensure!(a.len() == 4, "--area needs four numbers");
    let rule = oxidive_core::reflex::Rule {
        area: (a[0], a[1], a[2], a[3]),
        key: arg(args, "--key").unwrap_or_else(|| "space".into()),
        hold_ms: arg(args, "--hold-ms").and_then(|v| v.parse().ok()).unwrap_or(0),
        fill: arg(args, "--fill").and_then(|v| v.parse().ok()).unwrap_or(0.04),
        cooldown: Duration::from_millis(arg(args, "--cooldown-ms").and_then(|v| v.parse().ok()).unwrap_or(250)),
        run_for: Duration::from_secs_f64(arg(args, "--secs").and_then(|v| v.parse().ok()).unwrap_or(10.0)),
        alive: None,
    };
    let mut d = open_desktop(fake)?;
    if args.iter().any(|x| x == "--dry") {
        // Only look: report the box's fill over time, press nothing.
        let t = std::time::Instant::now();
        let mut n = 0;
        let mut max: f64 = 0.0;
        while t.elapsed() < rule.run_for {
            let f = d.grab_region(rule.area.0, rule.area.1, rule.area.2, rule.area.3)?;
            max = max.max(oxidive_core::reflex::fill(&f));
            n += 1;
        }
        println!("{{\"ticks\": {n}, \"tick_ms\": {:.1}, \"max_fill\": {:.3}}}", t.elapsed().as_secs_f64() * 1e3 / n.max(1) as f64, max);
        return Ok(());
    }
    if args.iter().any(|x| x == "--press-first") {
        d.key(&rule.key)?;
    }
    let s = oxidive_core::reflex::run(&mut *d, &rule, &mut |_, _| false)?;
    println!("{}", json!({"presses": s.presses, "ticks": s.ticks, "tick_ms": (s.tick_ms * 10.0).round() / 10.0, "max_fill": (s.max_fill * 1000.0).round() / 1000.0, "ended": s.ended}));
    Ok(())
}

/// Play an endless runner (Chrome's Dino) with the tracking reflex alone, no
/// planner: `oxidive-core runner --start-key space --drop-key down --games 3`.
/// The game must be in the front window, or in `--area x,y,w,h` (points).
/// `--pipe` plays a game that another program shows frame by frame (tests).
fn runner(args: &[String], fake: bool) -> Result<()> {
    use oxidive_core::runner::{self, Config, Host};
    let num = |k: &str, d: f64| arg(args, k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let cfg = Config {
        jump_key: arg(args, "--key").unwrap_or_else(|| "space".into()),
        drop_key: arg(args, "--drop-key"),
        start_key: arg(args, "--start-key"),
        intro_secs: num("--intro-secs", 2.6),
        games: num("--games", 1.0) as usize,
        max_secs: num("--secs", 300.0),
        lag_secs: num("--lag-ms", 50.0) / 1e3,
        air_secs: num("--air-ms", 600.0) / 1e3,
    };
    let area: Option<Vec<f64>> = arg(args, "--area").map(|a| a.split(',').filter_map(|v| v.trim().parse().ok()).collect());
    let games = if args.iter().any(|a| a == "--pipe") {
        let a = area.context("--pipe needs --area x,y,w,h")?;
        runner::run(&mut PipeHost { t: 0.0 }, &cfg, (a[0], a[1], a[2], a[3]), &|| false)?
    } else {
        let mut d = open_desktop(fake)?;
        let area = game_area(args, &mut *d)?;
        let mut host = runner::DesktopHost::new(&mut *d);
        let _ = host.now();
        runner::run(&mut host, &cfg, area, &|| false)?
    };
    for g in &games {
        println!(
            "{}",
            json!({"secs": (g.secs * 10.0).round() / 10.0, "jumps": g.jumps, "drops": g.drops, "retries": g.retries, "obstacles": g.obstacles,
                "tick_ms": (g.tick_ms * 10.0).round() / 10.0, "lag_ms": g.lag_ms.round(), "air_ms": g.air_ms.round(), "peak_heights": (g.peak * 100.0).round() / 100.0,
                "speed_first": (g.speed_first * 100.0).round() / 100.0, "speed_last": (g.speed_last * 100.0).round() / 100.0, "ended": g.ended})
        );
    }
    Ok(())
}

/// The area to play in: `--area x,y,w,h` (points), else the front window.
fn game_area(args: &[String], d: &mut dyn Desktop) -> Result<(f64, f64, f64, f64)> {
    if let Some(a) = arg(args, "--area") {
        let a: Vec<f64> = a.split(',').filter_map(|v| v.trim().parse().ok()).collect();
        anyhow::ensure!(a.len() == 4, "--area needs four numbers");
        return Ok((a[0], a[1], a[2], a[3]));
    }
    let front = d.front_app().unwrap_or_default();
    let (pw, ph) = d.points();
    // No window found under the front app's name: the whole screen will do.
    Ok(d.app_windows(&front).first().map_or((0.0, 0.0, pw, ph), |w| (w[0].max(0.0), w[1].max(0.0), w[2].min(pw), w[3].min(ph))))
}

/// Play a fly-through-the-gaps game with the flyer reflex alone:
/// `oxidive-core flyer --key space --games 3`. `--pipe` as for `runner`.
fn flyer(args: &[String], fake: bool) -> Result<()> {
    use oxidive_core::flyer::{self, Config};
    let num = |k: &str, d: f64| arg(args, k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let cfg = Config { key: arg(args, "--key").unwrap_or_else(|| "space".into()), start_key: arg(args, "--start-key"), games: num("--games", 1.0) as usize, max_secs: num("--secs", 300.0), lag_secs: num("--lag-ms", 50.0) / 1e3 };
    let games = if args.iter().any(|a| a == "--pipe") {
        let mut d = FakeDesktop::new();
        flyer::run(&mut PipeHost { t: 0.0 }, &cfg, game_area(args, &mut d)?, &|| false)?
    } else {
        let mut d = open_desktop(fake)?;
        let area = game_area(args, &mut *d)?;
        let mut host = oxidive_core::runner::DesktopHost::new(&mut *d);
        flyer::run(&mut host, &cfg, area, &|| false)?
    };
    for g in &games {
        println!("{}", json!({"secs": (g.secs * 10.0).round() / 10.0, "presses": g.presses, "gates": g.gates, "tick_ms": (g.tick_ms * 10.0).round() / 10.0, "lag_ms": g.lag_ms.round(), "gravity_heights": g.gravity.round(), "lift_heights": (g.lift * 100.0).round() / 100.0, "ended": g.ended}));
    }
    Ok(())
}

/// Play a platform runner (run by itself, one key jumps, blocks to land on
/// and spikes to avoid) with the look-ahead reflex alone:
/// `oxidive-core platformer --key space --games 6`. `--pipe` as for `runner`.
fn platformer(args: &[String], fake: bool) -> Result<()> {
    use oxidive_core::platformer::{self, Config};
    let num = |k: &str, d: f64| arg(args, k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let cfg = Config {
        key: arg(args, "--key").unwrap_or_else(|| "space".into()),
        games: num("--games", 1.0) as usize,
        max_secs: num("--secs", 300.0),
        lag_secs: num("--lag-ms", 30.0) / 1e3,
        forgive: num("--forgive", 0.12),
        learn: args.iter().any(|a| a == "--learn"),
    };
    let games = if args.iter().any(|a| a == "--pipe") {
        let mut d = FakeDesktop::new();
        platformer::run(&mut PipeHost { t: 0.0 }, &cfg, game_area(args, &mut d)?, &|| false)?
    } else {
        let mut d = open_desktop(fake)?;
        let area = game_area(args, &mut *d)?;
        let mut host = oxidive_core::runner::DesktopHost::new(&mut *d);
        platformer::run(&mut host, &cfg, area, &|| false)?
    };
    for g in &games {
        println!("{}", json!({"secs": (g.secs * 10.0).round() / 10.0, "jumps": g.jumps, "looks": g.looks, "look_ms": (g.look_ms * 10.0).round() / 10.0, "lag_ms": g.lag_ms.round(),
            "speed": (g.speed * 100.0).round() / 100.0, "gravity": (g.gravity * 10.0).round() / 10.0, "takeoff": (g.takeoff * 100.0).round() / 100.0, "ended": g.ended}));
    }
    Ok(())
}

/// Play a worm game on a board of cells with the local player alone:
/// `oxidive-core steer --target red --count 10 --keys up,down,left,right`.
fn steer(args: &[String], fake: bool) -> Result<()> {
    use oxidive_core::steer::{self, Config};
    let mut cfg = Config { target: arg(args, "--target").and_then(|c| oxidive_core::reflex::parse_color(&c)), start_key: arg(args, "--start-key"), count: arg(args, "--count").and_then(|v| v.parse().ok()).unwrap_or(0), max_secs: arg(args, "--secs").and_then(|v| v.parse().ok()).unwrap_or(300.0), ..Default::default() };
    if let Some(k) = arg(args, "--keys") {
        cfg.keys = k.split(',').map(|k| k.trim().to_string()).collect::<Vec<_>>().try_into().ok().context("--keys needs four: up,down,left,right")?;
    }
    let mut d = open_desktop(fake)?;
    let window = game_area(args, &mut *d)?;
    let area = oxidive_core::engine::canvas_in(&d.elements(), window).unwrap_or(window);
    let mut host = oxidive_core::runner::DesktopHost::new(&mut *d);
    let g = steer::run(&mut host, &cfg, area, &|| false)?;
    println!("{}", json!({"secs": (g.secs * 10.0).round() / 10.0, "collected": g.eaten, "steps": g.steps, "turns": g.turns, "tick_ms": g.tick_ms.round(), "step_ms": g.step_ms.round(), "ended": g.ended}));
    Ok(())
}

/// Play a bubble shooter with the local player alone:
/// `oxidive-core aim --keys left,right,up`.
fn aim(args: &[String], fake: bool) -> Result<()> {
    use oxidive_core::shooter::{self, Config};
    let mut cfg = Config { start_key: arg(args, "--start-key"), max_secs: arg(args, "--secs").and_then(|v| v.parse().ok()).unwrap_or(300.0), ..Default::default() };
    if let Some(k) = arg(args, "--keys") {
        cfg.keys = k.split(',').map(|k| k.trim().to_string()).collect::<Vec<_>>().try_into().ok().context("--keys needs three: left,right,shoot")?;
    }
    let mut d = open_desktop(fake)?;
    let window = game_area(args, &mut *d)?;
    let area = oxidive_core::engine::canvas_in(&d.elements(), window).unwrap_or(window);
    let mut host = oxidive_core::runner::DesktopHost::new(&mut *d);
    let g = shooter::run(&mut host, &cfg, area, &|| false)?;
    println!("{}", json!({"secs": (g.secs * 10.0).round() / 10.0, "shots": g.shots, "hits": g.hits, "left": g.left, "turning": g.turning.round(), "ended": g.ended}));
    Ok(())
}

/// Play a falling-pieces game with the local player alone:
/// `oxidive-core stack --rows 4 --keys left,right,up,space`.
fn stack(args: &[String], fake: bool) -> Result<()> {
    use oxidive_core::stacker::{self, Config};
    let mut cfg = Config { start_key: arg(args, "--start-key"), rows: arg(args, "--rows").and_then(|v| v.parse().ok()).unwrap_or(0), max_secs: arg(args, "--secs").and_then(|v| v.parse().ok()).unwrap_or(300.0), ..Default::default() };
    if let Some(k) = arg(args, "--keys") {
        cfg.keys = k.split(',').map(|k| k.trim().to_string()).collect::<Vec<_>>().try_into().ok().context("--keys needs four: left,right,turn,drop")?;
    }
    let mut d = open_desktop(fake)?;
    let window = game_area(args, &mut *d)?;
    let area = oxidive_core::engine::canvas_in(&d.elements(), window).unwrap_or(window);
    let mut host = oxidive_core::runner::DesktopHost::new(&mut *d);
    let g = stacker::run(&mut host, &cfg, area, &|| false)?;
    println!("{}", json!({"secs": (g.secs * 10.0).round() / 10.0, "rows": g.rows, "pieces": g.pieces, "tick_ms": g.tick_ms.round(), "well": [g.well.0, g.well.1], "ended": g.ended}));
    Ok(())
}

/// Play a tap-timing game with the tapper reflex alone:
/// `oxidive-core tapper --keys d,f,j,k --start-key space`. `--pipe` as for `runner`.
fn tapper(args: &[String], fake: bool) -> Result<()> {
    use oxidive_core::tapper::{self, Config};
    let num = |k: &str, d: f64| arg(args, k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let cfg = Config {
        keys: arg(args, "--keys").context("pass --keys, one per lane, left to right: d,f,j,k")?.split(',').map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).collect(),
        start_key: arg(args, "--start-key"),
        max_secs: num("--secs", 300.0),
        quiet_secs: num("--quiet-secs", 5.0),
        lag_secs: num("--lag-ms", 50.0) / 1e3,
    };
    let g = if args.iter().any(|a| a == "--pipe") {
        let mut d = FakeDesktop::new();
        tapper::run(&mut PipeHost { t: 0.0 }, &cfg, game_area(args, &mut d)?, &|| false)?
    } else {
        let mut d = open_desktop(fake)?;
        let area = game_area(args, &mut *d)?;
        let mut host = oxidive_core::runner::DesktopHost::new(&mut *d);
        tapper::run(&mut host, &cfg, area, &|| false)?
    };
    println!("{}", json!({"secs": (g.secs * 10.0).round() / 10.0, "presses": g.presses, "tick_ms": (g.tick_ms * 10.0).round() / 10.0, "lag_ms": g.lag_ms.round(), "speed_first": g.speed_first.round(), "speed_last": g.speed_last.round(), "ended": g.ended}));
    Ok(())
}

/// A game shown by another program over stdin and stdout: each request is one
/// line out, each answer one line in (a frame's line is followed by its
/// pixels, 4 bytes each). The other program owns the clock.
struct PipeHost {
    t: f64,
}

impl PipeHost {
    fn ask(&mut self, line: &str) -> Result<String> {
        use std::io::{BufRead, Write};
        let mut out = std::io::stdout().lock();
        writeln!(out, "{line}")?;
        out.flush()?;
        let mut s = String::new();
        std::io::stdin().lock().read_line(&mut s)?;
        anyhow::ensure!(!s.is_empty(), "the other end closed");
        Ok(s.trim().to_string())
    }
}

impl oxidive_core::runner::Host for PipeHost {
    fn grab(&mut self, r: oxidive_core::runner::Rect) -> Result<oxidive_core::vision::Frame> {
        use std::io::Read;
        let head = self.ask(&format!("grab {} {} {} {}", r.0, r.1, r.2, r.3))?;
        let v: Vec<f64> = head.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        anyhow::ensure!(v.len() == 3, "bad frame line {head:?}");
        self.t = v[0];
        let (w, h) = (v[1] as usize, v[2] as usize);
        let mut data = vec![0u8; w * h * 4];
        std::io::stdin().lock().read_exact(&mut data)?;
        Ok(oxidive_core::vision::Frame { w, h, data, bgra: false })
    }
    fn tap(&mut self, key: &str) -> Result<()> {
        self.t = self.ask(&format!("tap {key}"))?.parse()?;
        Ok(())
    }
    fn key_down(&mut self, key: &str) -> Result<()> {
        self.t = self.ask(&format!("down {key}"))?.parse()?;
        Ok(())
    }
    fn key_up(&mut self, key: &str) -> Result<()> {
        self.t = self.ask(&format!("up {key}"))?.parse()?;
        Ok(())
    }
    fn now(&mut self) -> f64 {
        self.t
    }
    fn sleep(&mut self, secs: f64) {
        if let Ok(Ok(t)) = self.ask(&format!("sleep {secs}")).map(|s| s.parse()) {
            self.t = t;
        }
    }
}

/// A panic prints where it happened and the call stack to stderr (the app
/// keeps it in ~/Library/Logs/Oxidive/core.log) and to core-panic.log, so a
/// crash on another Mac leaves a trace.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let text = format!(
            "PANIC in oxidive-core {} on thread {thread}: {info}\n{bt}\n",
            env!("CARGO_PKG_VERSION")
        );
        eprintln!("{text}");
        if let Some(home) = std::env::var_os("HOME") {
            let dir = std::path::Path::new(&home).join("Library/Logs/Oxidive");
            let _ = std::fs::create_dir_all(&dir);
            use std::io::Write as _;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("core-panic.log")) {
                let _ = writeln!(f, "{} {text}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
            }
        }
    }));
}

/// The models a planner offers, one JSON array on stdout:
/// `oxidive-core models --planner-url <cli:claude|cli:codex|https://…/v1|"">`.
/// An API's list needs its key in OXIDIVE_PLANNER_KEY (or GEMINI_API_KEY
/// for Gemini, whose address is empty).
fn models(args: &[String]) -> Result<()> {
    let url = arg(args, "--planner-url").unwrap_or_default();
    use oxidive_core::cli_planner::Listed;
    let list: Vec<Listed> = if let Some((kind, _)) = oxidive_core::cli_planner::parse(&url) {
        oxidive_core::cli_planner::list_models(kind)?
    } else {
        let gemini = url.trim().is_empty();
        let base = if gemini { GEMINI_OPENAI.to_string() } else { url.trim().trim_end_matches('/').to_string() };
        let key = std::env::var(if gemini { "GEMINI_API_KEY" } else { "OXIDIVE_PLANNER_KEY" }).ok().filter(|k| !k.is_empty());
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build().into();
        let mut req = agent.get(&format!("{base}/models"));
        if let Some(k) = &key {
            req = req.header("authorization", &format!("Bearer {k}"));
        }
        let v: serde_json::Value = req.call().map_err(|e| anyhow::anyhow!("listing models: {}", e.to_string().replace(key.as_deref().unwrap_or("\u{0}"), "<key>")))?.into_body().read_json()?;
        let mut out: Vec<String> = v["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["id"].as_str())
            .map(|id| id.trim_start_matches("models/").to_string())
            .collect();
        out.sort();
        out.dedup();
        out.into_iter().map(|id| Listed { name: id.clone(), exact: id.clone(), id, default: false }).collect()
    };
    let arr: Vec<serde_json::Value> = list.into_iter().map(|m| json!({"id": m.id, "name": m.name, "exact": m.exact, "default": m.default})).collect();
    println!("{}", serde_json::Value::Array(arr));
    Ok(())
}

/// The Chrome link by hand, to check it and to time it:
/// `oxidive-core web [--app "Google Chrome"] [--url PREFIX] [--timeout S] status | tools | call NAME JSON | click TEXT | fill LABEL=VALUE... | eval JS`.
/// Each line printed is JSON with the step's time in ms.
fn web(args: &[String]) -> Result<()> {
    // Never hang a script: the whole command has a deadline (default 20 s).
    let secs = arg(args, "--timeout").and_then(|s| s.parse::<f64>().ok()).unwrap_or(20.0);
    let owned: Vec<String> = args.to_vec();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(web_inner(&owned));
    });
    match rx.recv_timeout(std::time::Duration::from_secs_f64(secs)) {
        Ok(r) => r,
        Err(_) => {
            println!("{}", serde_json::json!({"error": format!("no answer from Chrome in {secs} s"), "out": null}));
            std::process::exit(2);
        }
    }
}

fn web_inner(args: &[String]) -> Result<()> {
    use oxidive_core::chrome;
    let app = arg(args, "--app").unwrap_or_else(|| "Google Chrome".into());
    let rest: Vec<&String> = {
        let mut v = Vec::new();
        let mut skip = false;
        for a in &args[1..] {
            if skip {
                skip = false;
                continue;
            }
            if a == "--app" || a == "--title" || a == "--url" || a == "--timeout" {
                skip = true;
                continue;
            }
            v.push(a);
        }
        v
    };
    let title = arg(args, "--title").unwrap_or_default();
    let what = rest.first().map(|s| s.as_str()).unwrap_or("status");
    let t = std::time::Instant::now();
    let url = arg(args, "--url").unwrap_or_default();
    let page = chrome::with_link(&app, |c| c.front_page_at(&title, &url))?;
    let link_ms = t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let out: serde_json::Value = match what {
        "status" => chrome::with_link(&app, |c| Ok(serde_json::json!({"endpoint": c.endpoint, "page": page, "url": c.evaluate(&page, "location.href")?})))?,
        "tools" => {
            let tools = chrome::with_link(&app, |c| c.tools(&page))?;
            serde_json::json!(tools.iter().map(chrome::WebTool::line).collect::<Vec<_>>())
        }
        "call" => {
            let name = rest.get(1).map(|s| s.as_str()).unwrap_or("");
            let input: serde_json::Value = serde_json::from_str(rest.get(2).map(|s| s.as_str()).unwrap_or("{}"))?;
            let o = chrome::with_link(&app, |c| c.call_tool(&page, name, &input, std::time::Duration::from_secs(30)))?;
            serde_json::json!({"ok": o.ok, "text": o.text, "navigated": o.navigated})
        }
        "click" => {
            let text = rest.get(1).map(|s| s.as_str()).unwrap_or("");
            let f = chrome::with_link(&app, |c| {
                let f = c.find_clickable(&page, text)?;
                c.click_found(&page)?;
                Ok(f)
            })?;
            serde_json::json!({"clicked": f.name, "role": f.role})
        }
        "fill" => {
            let mut done = Vec::new();
            for pair in &rest[1..] {
                let (l, v) = pair.split_once('=').unwrap_or((pair.as_str(), ""));
                done.push(serde_json::json!({"label": l, "now": chrome::with_link(&app, |c| c.fill(&page, l, v))?}));
            }
            serde_json::json!(done)
        }
        "eval" => chrome::with_link(&app, |c| c.evaluate(&page, rest.get(1).map(|s| s.as_str()).unwrap_or("1")))?,
        other => bail!("unknown web command {other:?}"),
    };
    println!("{}", serde_json::json!({"what": what, "link_ms": (link_ms * 10.0).round() / 10.0, "ms": (t.elapsed().as_secs_f64() * 10000.0).round() / 10.0, "out": out}));
    Ok(())
}

/// Jarhead trick A, measured without input: for each app (by pid), the
/// old walk against one-call-per-element walks (depth and breadth first),
/// interleaved, `--runs` times each; and whether they find the same controls.
#[cfg(target_os = "macos")]
fn ax_multi_bench(args: &[String]) -> Result<()> {
    use oxidive_core::macos::{Walk, ax_snapshot_with};
    let pids: Vec<i32> = arg(args, "--pids").unwrap_or_default().split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let runs: usize = arg(args, "--runs").and_then(|r| r.parse().ok()).unwrap_or(20);
    let key = |e: &oxidive_core::target::Element| format!("{}|{}|{}|{},{},{},{}", e.role, e.name, e.value, e.x.round(), e.y.round(), e.w.round(), e.h.round());
    let stats = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        let at = |q: f64| v[((v.len() as f64 - 1.0) * q).round() as usize];
        (at(0.5), at(0.95))
    };
    for pid in pids {
        let modes = [Walk::Old, Walk::MultiDfs, Walk::MultiBfs, Walk::MultiBfsVisible];
        let nm = modes.len();
        let mut times: Vec<Vec<f64>> = vec![Vec::new(); nm];
        let mut counts: Vec<Vec<f64>> = vec![Vec::new(); nm];
        let mut visited: Vec<Vec<f64>> = vec![Vec::new(); nm];
        let mut cut = [0usize; 4];
        let mut last: Vec<Vec<String>> = vec![Vec::new(); nm];
        let mut same_as_old = [0usize; 4];
        // Warm the app's Accessibility once, not counted.
        let _ = ax_snapshot_with(pid, Walk::Old);
        for r in 0..runs {
            let mut sets: Vec<Vec<String>> = Vec::new();
            // Rotate the order each run so drift does not favour one walk.
            for k in 0..nm {
                let i = (k + r) % nm;
                let (s, n) = ax_snapshot_with(pid, modes[i]);
                times[i].push(s.ms);
                counts[i].push(s.elements.len() as f64);
                visited[i].push(n as f64);
                cut[i] += s.truncated as usize;
                let mut keys: Vec<String> = s.elements.iter().map(key).collect();
                keys.sort();
                last[i] = keys.clone();
                sets.push(keys);
                let _ = i;
            }
            // sets are in run order; map back to mode order.
            let mut by_mode = vec![Vec::new(); nm];
            for k in 0..nm {
                by_mode[(k + r) % nm] = sets[k].clone();
            }
            for i in 0..nm {
                same_as_old[i] += (by_mode[i] == by_mode[0]) as usize;
            }
        }
        // With no limits (50x), the walks must find exactly the same controls.
        let full: Vec<Vec<String>> = modes
            .iter()
            .map(|m| {
                let mut k: Vec<String> = oxidive_core::macos::ax_snapshot_limits(pid, *m, 50).0.elements.iter().map(key).collect();
                k.sort();
                k
            })
            .collect();
        let missing = |i: usize| last[0].iter().filter(|k| !last[i].contains(k)).take(3).cloned().collect::<Vec<_>>();
        let extra = |i: usize| last[i].iter().filter(|k| !last[0].contains(k)).take(3).cloned().collect::<Vec<_>>();
        let mut row = serde_json::Map::new();
        row.insert("pid".into(), serde_json::json!(pid));
        row.insert("unlimited_elements".into(), serde_json::json!(full.iter().map(|f| f.len()).collect::<Vec<_>>()));
        row.insert("unlimited_same".into(), serde_json::json!([full[1] == full[0], full[2] == full[0], full[3] == full[0]]));
        let diff = |i: usize| full[0].iter().filter(|k| !full[i].contains(k)).chain(full[i].iter().filter(|k| !full[0].contains(k))).take(4).cloned().collect::<Vec<_>>();
        row.insert("unlimited_diff".into(), serde_json::json!([diff(1), diff(2), diff(3)]));
        for (i, name) in ["old", "multi_dfs", "multi_bfs", "visible_rows"].iter().enumerate() {
            let (m, p95) = stats(times[i].clone());
            let (cm, _) = stats(counts[i].clone());
            let (vm, _) = stats(visited[i].clone());
            row.insert(name.to_string(), serde_json::json!({"median_ms": (m * 10.0).round() / 10.0, "p95_ms": (p95 * 10.0).round() / 10.0, "elements": cm, "visited": vm, "truncated_runs": cut[i], "same_set_as_old_runs": same_as_old[i], "last_missing_vs_old": missing(i), "last_extra_vs_old": extra(i)}));
        }
        // Idea E must not lose a control that shows: everything the old walk
        // finds with no limits, inside the window and on screen, must be in
        // the visible-rows walk.
        let (sw, sh) = (oxidive_core::macos::screen_points().0, oxidive_core::macos::screen_points().1);
        let win = oxidive_core::macos::ax_snapshot_with(pid, Walk::Old).0.window;
        let shows = |k: &String| {
            let p: Vec<f64> = k.rsplit('|').next().unwrap_or("").split(',').filter_map(|v| v.parse().ok()).collect();
            if p.len() != 4 { return false; }
            let (cx, cy) = (p[0] + p[2] / 2.0, p[1] + p[3] / 2.0);
            let in_win = win.as_ref().is_none_or(|w| cx >= w.x && cx <= w.x + w.w && cy >= w.y && cy <= w.y + w.h);
            cx >= 0.0 && cy >= 0.0 && cx <= sw && cy <= sh && (in_win || k.starts_with("AXMenuBarItem"))
        };
        let lost: Vec<String> = full[0].iter().filter(|k| shows(k) && !full[3].contains(k)).cloned().collect();
        row.insert("visible_rows_lost_shown".into(), serde_json::json!({"count": lost.len(), "of": full[0].iter().filter(|k| shows(k)).count(), "examples": lost.iter().take(4).collect::<Vec<_>>()}));
        println!("{}", serde_json::Value::Object(row));
    }
    Ok(())
}

/// Jarhead trick B, measured without input: how often the control found by
/// name is not what a hit test finds at its centre, and what the check costs.
#[cfg(target_os = "macos")]
fn hit_bench(args: &[String]) -> Result<()> {
    let pids: Vec<i32> = arg(args, "--pids").unwrap_or_default().split(',').filter_map(|p| p.trim().parse().ok()).collect();
    let mut front = Vec::new();
    for _ in 0..30 {
        let t = std::time::Instant::now();
        let _ = oxidive_core::macos::focused_app_pid();
        front.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    front.sort_by(f64::total_cmp);
    println!("{}", serde_json::json!({"front_check_ms_median": (front[15] * 100.0).round() / 100.0, "front_check_ms_p95": (front[28] * 100.0).round() / 100.0}));
    for pid in pids {
        let (counts, examples, mut times) = oxidive_core::macos::hit_survey(pid);
        times.sort_by(f64::total_cmp);
        let q = |f: f64| if times.is_empty() { 0.0 } else { (times[((times.len() - 1) as f64 * f).round() as usize] * 100.0).round() / 100.0 };
        println!("{}", serde_json::json!({"pid": pid, "counts": counts, "hit_ms_median": q(0.5), "hit_ms_p95": q(0.95), "different_examples": examples}));
    }
    Ok(())
}

/// Rival idea 1, measured without input: for each app (by pid), how long a
/// read of its controls takes, and what "click <name>" would do for every
/// name in it, by today's early rule and by the strict one.
#[cfg(target_os = "macos")]
fn ax_bench(args: &[String]) -> Result<()> {
    use oxidive_core::engine::early;
    let pids: Vec<i32> = arg(args, "--pids").unwrap_or_default().split(',').filter_map(|p| p.trim().parse().ok()).collect();
    for pid in pids {
        let mut times = Vec::new();
        let mut snap = oxidive_core::macos::ax_snapshot(pid);
        for _ in 0..4 {
            let s = oxidive_core::macos::ax_snapshot(pid);
            times.push(s.ms);
            snap = s;
        }
        times.sort_by(f64::total_cmp);
        let els = &snap.elements;
        let mut names: Vec<String> = els.iter().map(|e| e.name.clone()).collect();
        names.sort();
        names.dedup();
        let inside = |e: &oxidive_core::target::Element| {
            let (x, y) = e.center();
            e.role == "AXMenuBarItem" || snap.window.as_ref().is_none_or(|w| x >= w.x && x <= w.x + w.w && y >= w.y && y <= w.y + w.h)
        };
        let (mut cur, mut cur_text, mut cur_off, mut strict, mut strict_off_role, mut safe_names, mut dup) = (0, 0, 0, 0, 0, 0, 0);
        let mut examples: Vec<String> = Vec::new();
        for n in &names {
            let clause = format!("click {}", n.to_lowercase());
            if early::click_target(&clause).is_none() {
                continue;
            }
            safe_names += 1;
            let exact: Vec<_> = els.iter().filter(|e| e.w > 0.0 && e.h > 0.0 && oxidive_core::target::match_score(&clause[6..], &e.name) == 2).collect();
            if exact.len() > 1 {
                dup += 1;
            }
            if let Some(list) = early::action(&clause, els, (1.0, 1.0)) {
                if list[0].0 == "click" {
                    cur += 1;
                    let e = exact[0];
                    if !early::INTERACTIVE.contains(&e.role.as_str()) {
                        cur_text += 1;
                        if examples.len() < 6 {
                            examples.push(format!("text:{}:{}", e.role, safety_short(&e.name)));
                        }
                    }
                    if !inside(e) {
                        cur_off += 1;
                        if examples.len() < 12 {
                            examples.push(format!("off:{}:{}", e.role, safety_short(&e.name)));
                        }
                    }
                }
            }
            if early::strict_click(&clause, els, snap.window.as_ref(), snap.truncated).is_some() {
                strict += 1;
            } else if early::strict_click(&clause, els, snap.window.as_ref(), false).is_some() {
                strict_off_role += 1; // only the truncation kept it back
            }
        }
        println!(
            "{}",
            json!({"pid": pid, "elements": els.len(), "truncated": snap.truncated, "read_ms_median": times[times.len() / 2], "read_ms_max": times[times.len() - 1],
                "safe_click_names": safe_names, "dup_names": dup, "current_fires": cur, "current_on_text": cur_text, "current_off_window": cur_off,
                "strict_fires": strict, "strict_blocked_by_truncation": strict_off_role, "examples": examples})
        );
    }
    Ok(())
}

/// What watching the front window between looks costs and catches: reads it
/// as a task would for `--secs`, and prints each text with when it was first
/// and last there.
#[cfg(target_os = "macos")]
fn watch_bench(args: &[String]) -> Result<()> {
    use std::time::{Duration, Instant};
    let secs: u64 = arg(args, "--secs").and_then(|v| v.parse().ok()).unwrap_or(60);
    // CPU seconds used so far by a process, from ps ("0:01.23").
    let cpu = |pid: &str| -> f64 {
        let out = std::process::Command::new("/bin/ps").args(["-o", "time=", "-p", pid]).output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
        out.split(':').fold(0.0, |a, p| a * 60.0 + p.parse::<f64>().unwrap_or(0.0))
    };
    let me = std::process::id().to_string();
    let mut d = open_desktop(false)?;
    let app = d.front_app().unwrap_or_default();
    let mut read = d.watcher(Vec::new()).context("nothing to watch")?;
    // The first reading loads macOS's text model: measured apart.
    let t = Instant::now();
    let first = read().map_or(0, |t| t.len());
    let first_ms = t.elapsed().as_secs_f64() * 1e3;
    let (c0, t0) = (cpu(&me), Instant::now());
    let mut seen: std::collections::BTreeMap<String, (u64, u64)> = Default::default();
    let mut ms: Vec<f64> = Vec::new();
    while t0.elapsed() < Duration::from_secs(secs) {
        let t = Instant::now();
        let at = t0.elapsed().as_millis() as u64;
        for (text, _) in read().unwrap_or_default() {
            seen.entry(text).or_insert((at, at)).1 = at;
        }
        let took = t.elapsed();
        ms.push(took.as_secs_f64() * 1e3);
        std::thread::sleep(oxidive_core::watch::pause(took));
    }
    let wall = t0.elapsed().as_secs_f64();
    ms.sort_by(f64::total_cmp);
    println!("{}", json!({"app": app, "first_texts": first, "first_ms": first_ms, "readings": ms.len(), "read_ms_median": ms[ms.len() / 2], "read_ms_most": ms.last(),
        "cpu_percent": (cpu(&me) - c0) / wall * 100.0, "seen": seen}));
    Ok(())
}

/// Rival idea 3, measured without input: how often the screen changes in
/// the time a planner thinks, as a whole, as a window list, and around the
/// front app's controls (where a planned click would land).
#[cfg(target_os = "macos")]
fn stale_bench(args: &[String]) -> Result<()> {
    use oxidive_core::vision;
    const ROLES: [&str; 12] = ["AXButton", "AXLink", "AXMenuItem", "AXTab", "AXCheckBox", "AXRadioButton", "AXTextField", "AXSearchField", "AXPopUpButton", "AXRow", "AXCell", "AXComboBox"];
    let n: usize = arg(args, "--pairs").and_then(|v| v.parse().ok()).unwrap_or(50);
    let gap: u64 = arg(args, "--gap-ms").and_then(|v| v.parse().ok()).unwrap_or(800);
    let mut d = open_desktop(false)?;
    let (pw, _) = d.points();
    for i in 0..n {
        let a = d.grab()?;
        let sig_a = d.window_signature();
        let app_a = d.front_app().unwrap_or_default();
        let els = d.elements();
        std::thread::sleep(std::time::Duration::from_millis(gap));
        let t = std::time::Instant::now();
        let b = d.grab()?;
        let grab_ms = t.elapsed().as_secs_f64() * 1000.0;
        let sig_b = d.window_signature();
        let app_b = d.front_app().unwrap_or_default();
        let s = a.w as f64 / pw;
        let whole = vision::tile_diff(&a, &b).fraction();
        let ctrls: Vec<_> = els.iter().filter(|e| ROLES.contains(&e.role.as_str()) && e.w > 4.0 && e.h > 4.0).collect();
        let step = (ctrls.len() / 8).max(1);
        let mut regions = 0;
        let mut changed = 0;
        let mut changed_strong = 0;
        for e in ctrls.iter().step_by(step).take(8) {
            let (cx, cy) = e.center();
            let r = (((cx - 60.0).max(0.0) * s) as usize, ((cy - 30.0).max(0.0) * s) as usize, (120.0 * s) as usize, (60.0 * s) as usize);
            let c = vision::changed_in(&a, &b, r);
            regions += 1;
            if c > 0.02 {
                changed += 1;
            }
            if c > 0.25 {
                changed_strong += 1;
            }
        }
        println!("{}", json!({"i": i, "app_a": app_a, "same_app": app_a == app_b, "windows_changed": sig_a != sig_b, "whole_changed": whole, "regions": regions, "regions_changed": changed, "regions_changed_25": changed_strong, "grab_ms": grab_ms}));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn safety_short(s: &str) -> String {
    s.chars().take(30).collect()
}

fn main() -> Result<()> {
    install_panic_hook();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let fake = args.iter().any(|a| a == "--fake");
    match args.first().map(String::as_str) {
        None | Some("serve") => serve(fake),
        Some("run") => run(&args, fake),
        Some("transcribe") => transcribe(&args),
        Some("point") => point(&args),
        Some("doctor") => doctor(),
        Some("models") => models(&args),
        Some("files") => files(&args),
        // Checks the panic hook: oxidive-core panic-test
        Some("panic-test") => panic!("panic-test asked for a panic"),
        Some("reflex") => reflex(&args, fake),
        Some("runner") => runner(&args, fake),
        Some("flyer") => flyer(&args, fake),
        Some("platformer") => platformer(&args, fake),
        Some("tapper") => tapper(&args, fake),
        Some("steer") => steer(&args, fake),
        Some("aim") => aim(&args, fake),
        Some("stack") => stack(&args, fake),
        Some("web") => web(&args),
        #[cfg(target_os = "macos")]
        Some("ax-bench") => ax_bench(&args),
        #[cfg(target_os = "macos")]
        Some("ax-multi-bench") => ax_multi_bench(&args),
        #[cfg(target_os = "macos")]
        Some("hit-bench") => hit_bench(&args),
        #[cfg(target_os = "macos")]
        Some("watch-bench") => watch_bench(&args),
        #[cfg(target_os = "macos")]
        Some("stale-bench") => stale_bench(&args),
        // The resident Chrome link holder (started by the first user of the link).
        #[cfg(unix)]
        Some("web-link") => {
            let path = oxidive_core::chrome_hold::socket_path();
            match oxidive_core::chrome_hold::bind(&path)? {
                Some(l) => oxidive_core::chrome_hold::serve(l, &path, Some(oxidive_core::chrome_hold::idle())),
                None => Ok(()),
            }
        }
        Some("mcp") => oxidive_core::mcp::serve(&|cfg| planner_for(cfg, fake).map(|(p, m)| {
            // Keep a stand-in planner alive for the whole call.
            std::mem::forget(m);
            p
        }), &|| open_desktop(fake)),
        Some(other) => bail!("unknown command {other:?}; use serve or run"),
    }
}
