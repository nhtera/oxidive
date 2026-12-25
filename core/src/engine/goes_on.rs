//! The user takes the mouse in the middle of a task and lets go of it: does
//! the run go on by itself, when, and not while they still need the screen?
//! `cargo test -p oxidive-core goes_on -- --nocapture` prints the times.
use super::*;
use crate::fake::FakeDesktop;
use crate::live::{calls, mock_server};

struct Ran {
    outcome: Outcome,
    /// How often a click was made.
    clicks: usize,
    /// Seconds from taking the mouse to the click after it.
    back: Option<f64>,
    /// What the state line said while paused.
    paused: Vec<String>,
    /// All that the planner was told.
    told: String,
}

/// Two clicks in one reply; right after the first the user takes the mouse
/// and does `hand`. The second click must wait, and is planned again. `then`
/// runs beside the task from its first pause on; `most` seconds after its
/// start the task is stopped.
fn with_hand(on: bool, hand: &[(u64, &'static str)], again: bool, most: f64, then: impl Fn(&Control) + Sync) -> Ran {
    let click = |label: &str, y: i64| ("click", json!({"label": label, "x": 50, "y": y}));
    let done = calls(&[("done", json!({"summary": "ok"}))]);
    let m = mock_server(vec![calls(&[click("Appearance", 183), click("Wi-Fi", 250)]), calls(&[click("Wi-Fi", 250)]), done.clone(), done], Duration::from_millis(1)).unwrap();
    let mut d = FakeDesktop::new();
    (d.user_moves_after, d.hand, d.hand_again) = (Some(1), hand.to_vec(), again);
    let ctl = Control::new(Arc::new(Mutex::new(Vec::new())));
    ctl.goes_on.store(on, Ordering::SeqCst);
    let cfg: TaskConfig = serde_json::from_value(json!({"task": "Open Appearance, then Wi-Fi", "mode": "act"})).unwrap();
    let policy = Policy { quiet: Duration::from_millis(15), react: Duration::from_millis(60), patience: Duration::from_millis(60), timeout: Duration::from_millis(500), near: 0, first_change: false };
    let paused = Mutex::new(Vec::new());
    let ended = AtomicBool::new(false);
    let r = std::thread::scope(|s| {
        s.spawn(|| {
            let (t, mut told) = (Instant::now(), false);
            while !ended.load(Ordering::SeqCst) {
                if !told && !paused.lock().unwrap().is_empty() {
                    told = true;
                    then(&ctl);
                }
                if t.elapsed().as_secs_f64() > most {
                    ctl.stop();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let r = run_task(&cfg, &Planner { url: m.url.clone(), key: None }, &mut d, &ctl, policy, &|e| {
            if let Event::State { state: State::Paused, text, .. } = e {
                paused.lock().unwrap().push(text);
            }
        });
        ended.store(true, Ordering::SeqCst);
        r
    });
    std::thread::sleep(Duration::from_millis(100));
    let told = m.received.lock().unwrap().iter().map(|v| v.to_string()).collect();
    let back = (d.clicked.len() > 1).then(|| (d.clicked[1] - d.clicked[0]).as_secs_f64());
    println!("goes_on={on} {hand:?} again={again}: {:?}, {} clicks, next click after {back:?} s", r.outcome, d.clicks.len());
    Ran { outcome: r.outcome, clicks: d.clicks.len(), back, paused: paused.into_inner().unwrap(), told }
}

fn quiet(_: &Control) {}

const HAND: &str = "Paused while you use the mouse";

#[test]
fn goes_on_off_waits_for_resume() {
    let r = with_hand(false, &[(0, "move")], false, 6.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Stopped, 1));
    assert_eq!(r.paused, ["Paused"]);
}

#[test]
fn goes_on_two_seconds_after_the_mouse_is_still() {
    let r = with_hand(true, &[(0, "move"), (700, "move")], false, 15.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Done, 2));
    assert!(r.back.is_some_and(|b| (2.6..3.6).contains(&b)), "{:?}", r.back);
    assert_eq!(r.paused, [HAND]);
    assert!(r.told.contains("took the mouse for a moment"), "the planner is told to keep what they did");
}

#[test]
fn goes_on_later_after_a_click_of_theirs() {
    let r = with_hand(true, &[(0, "move"), (500, "press")], false, 15.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Done, 2));
    assert!(r.back.is_some_and(|b| (4.4..5.4).contains(&b)), "{:?}", r.back);
}

#[test]
fn goes_on_only_when_no_button_is_held() {
    let r = with_hand(true, &[(0, "move"), (100, "down"), (5000, "up")], false, 20.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Done, 2));
    assert!(r.back.is_some_and(|b| b >= 8.9), "{:?}", r.back);
}

#[test]
fn goes_on_only_back_in_the_app_it_works_in() {
    let r = with_hand(true, &[(0, "move"), (200, "front Mail")], false, 8.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Stopped, 1), "they are busy in another app");
    let r = with_hand(true, &[(0, "move"), (200, "front Mail"), (5000, "front System Settings")], false, 15.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Done, 2));
    assert!(r.back.is_some_and(|b| b >= 4.9), "{:?}", r.back);
}

#[test]
fn goes_on_never_while_a_password_is_typed() {
    let r = with_hand(true, &[(0, "move"), (200, "password")], false, 8.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Stopped, 1));
}

#[test]
fn goes_on_once_and_then_waits_when_the_mouse_is_taken_again() {
    let r = with_hand(true, &[(0, "move")], true, 9.0, quiet);
    assert_eq!((r.outcome, r.clicks), (Outcome::Stopped, 2));
    assert_eq!(r.paused, [HAND, "Paused"]);
}

/// Pause, or the talk key, during the wait: only Resume ends it.
#[test]
fn goes_on_not_after_a_pause_that_was_asked_for() {
    let r = with_hand(true, &[(0, "move")], false, 6.0, |c| c.pause());
    assert_eq!((r.outcome, r.clicks), (Outcome::Stopped, 1));
    assert_eq!(r.paused, [HAND, "Paused"]);
}

#[test]
fn goes_on_at_once_on_resume_or_new_words() {
    let r = with_hand(true, &[(0, "move"), (1000, "move"), (2000, "move")], false, 9.0, |c| c.resume());
    assert!(r.outcome == Outcome::Done && r.back.is_some_and(|b| b < 1.5), "{:?}", r.back);
    let r = with_hand(true, &[(0, "move"), (1000, "move"), (2000, "move")], false, 9.0, |c| c.say("the Wi-Fi one"));
    assert!(r.outcome == Outcome::Done && r.back.is_some_and(|b| b < 1.5), "{:?}", r.back);
    assert!(r.told.contains("the Wi-Fi one"));
}
