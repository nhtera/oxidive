//! A click goes to the window it was decided for, or nowhere.
use super::*;
use super::tests::{at, cfg, click, run_cfg};
use crate::fake::{Comes, FakeDesktop};
use crate::live::calls;

fn button(name: &str) -> Element {
    Element { role: "AXButton".into(), name: name.into(), x: 400.0, y: 300.0, w: 120.0, h: 24.0, ..Default::default() }
}

/// One click on `name`, tried again after a refusal when `again`. What was
/// pressed, and what the planner was told.
fn press(name: &str, drawn: bool, background: bool, again: bool, comes: Option<(Comes, &str, u32, &str)>) -> (FakeDesktop, String) {
    let mut d = FakeDesktop::new();
    (d.front, d.window, d.title) = ("Notes".into(), 11, "Plants".into());
    d.elements = if drawn { vec![] } else { vec![button(name)] };
    d.comes_over = comes.map(|(when, app, window, el)| (when, app.into(), window, vec![button(el)]));
    d.goes_again = again.then(|| (11, d.elements.clone()));
    let card = d.hold_shown.clone();
    let mut c = cfg(Mode::Act);
    (c.task, c.background) = (format!("Tidy my notes with {name}"), background);
    let step = || calls(&[click(name, at(460.0, 312.0))]);
    let mut script = vec![step()];
    script.extend(again.then(step));
    script.extend((0..3).map(|_| calls(&[("done", json!({"summary": "ok"}))])));
    let (_, _, got) = run_cfg(script, c, &mut d, |e, c| {
        if matches!(e, Event::Hold { .. }) {
            card.store(true, std::sync::atomic::Ordering::SeqCst);
            c.answer_hold(true);
        }
    });
    (d, format!("{got:?}"))
}

const KINDS: [(&str, bool, bool); 5] = [("Archive", false, false), ("Archive", false, true), ("Send", false, false), ("Delete note", false, false), ("Archive", true, false)];

/// The moments a window can come: pictures taken, and the card. All of them
/// with OXIDIVE_PRESS_SWEEP=1 (a minute); else those that once went wrong.
fn moments() -> Vec<Comes> {
    let all = std::env::var("OXIDIVE_PRESS_SWEEP").is_ok_and(|v| v == "1");
    (1..=8).filter(|n| all || matches!(n, 3 | 5)).map(Comes::AtGrab).chain([Comes::AtCard]).collect()
}

#[test]
fn a_window_that_comes_over_the_point_gets_no_press() {
    let (mut wrong, mut cases, mut told) = (vec![], 0, 0);
    for (name, drawn, background) in KINDS {
        for when in moments() {
            for (app, window) in [("Mail", 90), ("Notes", 12)] {
                let (d, got) = press(name, drawn, background, false, Some((when, app, window, "Reply to all")));
                cases += 1;
                told += got.contains("came over that point") as usize;
                if d.landed.iter().any(|l| l == "Reply to all") {
                    wrong.push(format!("{name} drawn {drawn} bg {background} {when:?} {app}"));
                }
            }
        }
    }
    println!("wrong presses {}/{cases}, refused by the window {told}\n{}", wrong.len(), wrong.join("\n"));
    if super::press_bound_on() {
        assert!(wrong.is_empty(), "{wrong:?}");
    }
}

#[test]
fn a_plain_press_and_one_through_a_hint_still_go() {
    let (mut cases, mut lost) = (0, vec![]);
    for (name, drawn, background) in KINDS {
        for comes in std::iter::once(None).chain(moments().into_iter().map(|when| Some((when, "Notes", 12, name)))) {
            if drawn && comes.is_some() {
                continue;
            }
            let (d, got) = press(name, drawn, background, false, comes);
            cases += 1;
            if d.clicks.len() + d.ax_presses.len() != 1 {
                lost.push(format!("{name} drawn {drawn} bg {background} {comes:?}: {} {got}", d.clicks.len()));
            }
        }
    }
    println!("not pressed once {}/{cases}", lost.len());
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}

/// Held back once, the click is made when the window is gone: nothing took
/// the first try for a press.
#[test]
fn a_press_that_was_held_back_is_made_later() {
    for name in ["Archive", "Send", "Delete note", "Save"] {
        let (d, got) = press(name, false, false, true, Some((Comes::AtGrab(3), "Mail", 90, "Reply to all")));
        assert!(got.contains("came over that point") && !got.contains("already pressed"), "{name}: {got}");
        assert_eq!(d.landed, [name], "{got}");
    }
}
