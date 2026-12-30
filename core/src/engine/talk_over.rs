//! Talking over a running task: how soon the words are taken, what still ran
//! after them, and whether any were lost. Stand-ins for Claude Code, Codex, a
//! chat API and Gemini Live, on a pretend desktop. The numbers:
//!     cargo test -p oxidive-core talk_over -- --nocapture --test-threads 1

use super::tests::{NEXT_SESSION, at, cfg, click, fast, slow_api};
use super::*;
use crate::cli_planner::{CliSession, Kind};
use crate::fake::FakeDesktop;
use crate::live::{Turn, calls, mock_server};


const WORDS: &str = "no, open Appearance instead";
/// How long the answer to the first turn takes (under a second: tests give up a
/// silent CLI after one), and when the user speaks.
const THINKS: Duration = Duration::from_millis(800);
const SPEAKS: Duration = Duration::from_millis(200);
/// More than a look and a send need, and far less than the answer.
const SOON: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Claude,
    /// One that does not know the order to stop.
    DeafClaude,
    Codex,
    ChatApi,
    GeminiLive,
}

#[derive(Debug)]
struct Seen {
    outcome: Outcome,
    /// From the words to when they were taken; None: never.
    taken: Option<Duration>,
    /// Presses of the control that the words took back.
    wrong: usize,
    right: usize,
    lost: bool,
    reconnects: usize,
}

/// One answer of a command-line planner.
fn line(kind: Kind, call: &(&str, Value)) -> String {
    let text = if call.0 == "say" { json!({"say": call.1, "calls": []}) } else { json!({"say": "", "calls": [{"name": call.0, "args": call.1}]}) }.to_string();
    match kind {
        Kind::Claude => json!({"type": "assistant", "message": {"model": "x", "content": [{"type": "text", "text": text}]}}).to_string(),
        Kind::Codex => json!({"method": "item/completed", "params": {"item": {"type": "agentMessage", "text": text}}}).to_string(),
    }
}

/// A shell script that answers `first` after `THINKS`, unless it is told to
/// stop, then `then`, then done.
fn script(by: By, first: &(&str, Value), then: &(&str, Value)) -> CliSession {
    let done = ("done", json!({"summary": "ok"}));
    let secs = THINKS.as_secs_f64();
    if by == By::Codex {
        let began = |n: usize| json!({"method": "turn/started", "params": {"turn": {"id": format!("t{n}")}}});
        let end = |how: &str| json!({"method": "turn/completed", "params": {"turn": {"status": how}}});
        let l = |c| line(Kind::Codex, c);
        return CliSession::scripted_as(Kind::Codex, &format!(
            "read a; echo '{}'; (sleep {secs}; echo '{}'; echo '{}') & read b; case \"$b\" in *turn/interrupt*) kill $!; echo '{}'; read b;; esac; \
             echo '{}'; echo '{}'; echo '{}'; read c; echo '{}'; echo '{}'; echo '{}'; sleep 5",
            began(1), l(first), end("completed"), end("interrupted"), began(2), l(then), end("completed"), began(3), l(&done), end("completed")
        ));
    }
    let end = r#"{"type":"result","is_error":false,"result":""}"#;
    let cut = r#"{"type":"result","subtype":"error_during_execution","is_error":true}"#;
    let l = |c| line(Kind::Claude, c);
    let stop = if by == By::DeafClaude { "wait $!".to_string() } else { format!("kill $!; echo '{cut}'") };
    CliSession::scripted(&format!(
        "read a; (sleep {secs}; echo '{}'; echo '{end}') & read b; case \"$b\" in *interrupt*) {stop}; read b;; esac; \
         echo '{}'; echo '{end}'; read c; echo '{}'; echo '{end}'; sleep 5",
        l(first), l(then), l(&done)
    ))
}

/// The task starts, the planner thinks, `speak` acts as the user. Its first
/// answer is `first`; the one after the words opens Appearance.
fn run(by: By, first: (&'static str, Value), speak: impl FnOnce(&Control) + Send + 'static) -> Seen {
    let then = click("Appearance", at(50.0, 110.0));
    let done = ("done", json!({"summary": "ok"}));
    let steps = vec![first.clone(), then.clone(), done.clone()];
    // Held to the end: a stand-in is over when it is dropped.
    let mut server = None;
    let (url, key) = match by {
        By::Claude | By::DeafClaude | By::Codex => {
            NEXT_SESSION.with(|n| n.replace(Some(Box::new(script(by, &first, &then)))));
            // For a renewed connection, which none of these should need.
            (server.insert(mock_server(vec![calls(&[done])], Duration::from_millis(1)).unwrap()).url.clone(), None)
        }
        By::ChatApi => (format!("{}/v1", slow_api(steps, |n| if n == 1 { THINKS } else { Duration::ZERO }).0), Some("k".into())),
        By::GeminiLive => {
            let turns = steps.iter().map(|s| if s.0 == "say" { Turn::Said(s.1.as_str().unwrap().into()) } else { calls(std::slice::from_ref(s)) }).collect();
            (server.insert(mock_server(turns, THINKS).unwrap()).url.clone(), None)
        }
    };
    let ctl = Arc::new(Control::new(Arc::new(Mutex::new(Vec::new()))));
    let spoke: Arc<Mutex<Option<Instant>>> = Arc::default();
    let taken = Mutex::new(None);
    let speak = Mutex::new(Some(speak));
    let mut d = FakeDesktop::new();
    let r = run_task(&cfg(Mode::Act), &Planner { url, key }, &mut d, &ctl, fast(), &|e| {
        // The screen is shared: the first turn is on its way.
        if matches!(e, Event::Sharing { on: true }) && let Some(speak) = speak.lock().unwrap().take() {
            let (c, s) = (ctl.clone(), spoke.clone());
            std::thread::spawn(move || {
                std::thread::sleep(SPEAKS);
                *s.lock().unwrap() = Some(Instant::now());
                speak(&c);
            });
        }
        if let Event::Step { entry } = &e && entry["action"] == "user_adds" {
            taken.lock().unwrap().get_or_insert_with(|| spoke.lock().unwrap().unwrap().elapsed());
        }
    });
    drop(server);
    let pressed = |y: i32| d.clicks.iter().chain(&d.ax_presses).filter(|c| (c.1 - y).abs() < 15).count();
    let seen = Seen { outcome: r.outcome, taken: taken.into_inner().unwrap(), wrong: pressed(150), right: pressed(110), lost: ctl.has_said(), reconnects: r.reconnects };
    println!("TALK-OVER {by:?}: {seen:?}");
    seen
}

fn wrong() -> (&'static str, Value) {
    click("Wi-Fi", at(50.0, 150.0))
}

fn right(s: &Seen) {
    assert_eq!((s.outcome, s.wrong, s.right, s.lost, s.reconnects), (Outcome::Done, 0, 1, false, 0), "{s:?}");
}

#[test]
fn words_end_the_wait_for_an_answer_thought_out_without_them() {
    for by in [By::Claude, By::Codex, By::ChatApi] {
        let s = run(by, wrong(), |c| c.say(WORDS));
        right(&s);
        assert!(s.taken.unwrap() < SOON, "{by:?}: {s:?}");
    }
}

#[test]
fn an_answer_that_cannot_be_stopped_is_waited_for_and_not_carried_out() {
    for by in [By::DeafClaude, By::GeminiLive] {
        right(&run(by, wrong(), |c| c.say(WORDS)));
    }
}

#[test]
fn words_during_a_last_answer_in_plain_words_keep_the_task_going() {
    for by in [By::Claude, By::DeafClaude, By::Codex, By::ChatApi, By::GeminiLive] {
        right(&run(by, ("say", json!("Wi-Fi is open now.")), |c| c.say(WORDS)));
    }
}

/// The talk key: the app pauses the run, sends the words, resumes it.
#[test]
fn an_answer_that_comes_while_the_talk_key_is_down_waits_for_the_words() {
    for by in [By::Claude, By::Codex, By::ChatApi, By::GeminiLive] {
        for first in [wrong(), ("say", json!("Wi-Fi is open now."))] {
            // Down until well past the end of the answer.
            right(&run(by, first, |c| {
                c.pause();
                std::thread::sleep(THINKS + Duration::from_millis(400));
                c.say(WORDS);
                c.resume();
            }));
        }
    }
}

#[test]
fn a_talk_key_let_go_without_words_gives_up_no_answer() {
    for by in [By::Claude, By::Codex, By::ChatApi] {
        let s = run(by, click("Appearance", at(50.0, 110.0)), |c| {
            c.pause();
            std::thread::sleep(Duration::from_millis(200));
            c.resume();
        });
        assert_eq!((s.outcome, s.wrong, s.taken, s.reconnects), (Outcome::Done, 0, None, 0), "{s:?}");
        assert!(s.right >= 1, "{s:?}");
    }
}

#[test]
fn stop_still_ends_a_task_whose_planner_thinks() {
    for by in [By::Claude, By::Codex, By::ChatApi, By::GeminiLive] {
        for first in [wrong(), ("say", json!("Wi-Fi is open now."))] {
            let s = run(by, first, |c| c.stop());
            assert_eq!((s.outcome, s.wrong, s.right), (Outcome::Stopped, 0, 0), "{s:?}");
        }
    }
}

#[test]
fn stop_while_the_talk_key_is_down_ends_a_task_that_was_just_answered() {
    let s = run(By::Claude, ("say", json!("Wi-Fi is open now.")), |c| {
        c.pause();
        std::thread::sleep(THINKS + Duration::from_millis(400));
        c.stop();
    });
    assert_eq!((s.outcome, s.wrong, s.right), (Outcome::Stopped, 0, 0), "{s:?}");
}

#[test]
fn words_said_twice_are_both_taken() {
    for by in [By::Claude, By::ChatApi] {
        let s = run(by, wrong(), |c| {
            c.say("no, not that one");
            c.say(WORDS);
        });
        right(&s);
    }
}

/// Words that come between the check of "done" and the end of the task.
#[test]
fn words_that_come_with_done_keep_the_task_going() {
    let script = vec![calls(&[("done", json!({"summary": "Wi-Fi is open"}))]), calls(&[click("Appearance", at(50.0, 110.0))]), calls(&[("done", json!({"summary": "ok"}))])];
    let m = mock_server(script, Duration::from_millis(1)).unwrap();
    let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
    let mut d = FakeDesktop::new();
    let spoke = std::cell::Cell::new(false);
    let r = run_task(&cfg(Mode::Act), &Planner { url: m.url.clone(), key: None }, &mut d, &ctl, fast(), &|e| {
        if let Event::Step { entry } = &e && entry["action"] == "done" && !spoke.replace(true) {
            ctl.say(WORDS);
        }
    });
    assert_eq!((r.outcome, r.summary.as_str(), ctl.has_said()), (Outcome::Done, "ok", false));
    assert_eq!(d.clicks.len() + d.ax_presses.len(), 1, "{:?} {:?}", d.clicks, d.ax_presses);
}
