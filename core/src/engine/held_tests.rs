//! A button held down between two calls, and presses that would land in
//! another app's window.
use super::*;
use crate::desktop::WindowInfo;

fn mouse(action: &str, x: i32, y: i32) -> (&'static str, Value) {
    ("mouse", json!({"action": action, "x": x, "y": y}))
}
fn drag(from: (&str, i32, i32), to: (&str, i32, i32)) -> (&'static str, Value) {
    ("drag", json!({"label": from.0, "x": from.1, "y": from.2, "to_label": to.0, "to_x": to.1, "to_y": to.2}))
}
fn named(name: &str, x: f64, y: f64) -> Element {
    Element { name: name.into(), role: "AXImage".into(), x: x - 20.0, y: y - 20.0, w: 40.0, h: 40.0, ..Default::default() }
}
/// The presses and releases, in order.
fn button(d: &FakeDesktop) -> Vec<String> {
    d.extra.iter().filter(|e| e.starts_with("mouse ")).cloned().collect()
}

/// The front app covers the screen (1000 by 600), another one lies over its
/// lower right part.
fn beside(front: &str, other: &str, layer: i64) -> FakeDesktop {
    let mut d = FakeDesktop::new();
    let w = |owner: &str, front: bool, layer: i64, rect: [f64; 4]| WindowInfo { owner: owner.into(), front, layer, rect };
    d.windows = vec![w(other, false, layer, [500.0, 400.0, 400.0, 180.0]), w(front, true, 0, [0.0, 0.0, 999.0, 599.0])];
    (d.front, d.elements) = (front.into(), vec![]);
    d
}
fn go(d: &mut FakeDesktop, task: &str, steps: Vec<(&'static str, Value)>) -> Vec<Value> {
    let mut script: Vec<Turn> = steps.iter().map(|s| calls(&[s.clone()])).collect();
    script.extend((0..4).map(|_| calls(&[("done", json!({"summary": "ok"}))])));
    let (_, ev, _) = run_cfg(script, TaskConfig { task: task.into(), ..cfg(Mode::Act) }, d, |e, c| if matches!(e, Event::Hold { .. }) { c.answer_hold(true) });
    ev.iter().filter_map(|e| if let Event::Step { entry } = e { Some(entry["result"].clone()) } else { None }).collect()
}

#[test]
fn a_held_button_is_let_go_when_the_task_is_stopped() {
    let mut d = FakeDesktop::new();
    d.elements = vec![];
    let script = vec![calls(&[mouse("down", 300, 300)]), calls(&[("wait", json!({"ms": 3000}))]), calls(&[("done", json!({"summary": "ok"}))])];
    let (r, _, _) = run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Step { entry } if entry["action"] == "mouse") { c.stop() });
    assert_eq!(r.outcome, Outcome::Stopped);
    // Back where it was pressed: nothing is dropped anywhere.
    assert_eq!(button(&d), ["mouse down at 300,180", "mouse up at 300,180"]);
}

#[test]
fn a_held_button_is_let_go_in_place_when_the_user_took_the_pointer() {
    let mut d = FakeDesktop::new();
    d.elements = vec![named("Next", 400.0, 180.0)];
    // The user moves the mouse right after the click.
    d.user_moves_after = Some(1);
    let script = vec![calls(&[mouse("down", 300, 300)]), calls(&[("click", json!({"label": "Next", "x": 400, "y": 300}))]), calls(&[("done", json!({"summary": "ok"}))])];
    run(script, Mode::Act, &mut d, |e, c| if matches!(e, Event::Step { entry } if entry["action"] == "click") { c.stop() } else if matches!(e, Event::Hold { .. }) { c.answer_hold(true) });
    assert_eq!(button(&d), ["mouse down at 300,180", "mouse up at 450,230"]);
}

#[test]
fn done_with_the_button_held_is_sent_back_once_and_the_button_never_stays_down() {
    let mut d = FakeDesktop::new();
    d.elements = vec![];
    let got = format!("{:?}", go(&mut d, "draw a line", vec![mouse("down", 300, 300), ("done", json!({"summary": "ok"})), mouse("up", 600, 300)]));
    assert!(got.contains("still held"), "{got}");
    assert_eq!(button(&d), ["mouse down at 300,180", "mouse up at 600,180"]);

    let mut d = FakeDesktop::new();
    d.elements = vec![];
    go(&mut d, "draw a line", vec![mouse("down", 300, 300)]);
    assert_eq!(button(&d), ["mouse down at 300,180", "mouse up at 300,180"]);
}

#[test]
fn a_question_to_the_user_never_waits_with_the_button_down() {
    let mut d = FakeDesktop::new();
    d.elements = vec![];
    let got = format!("{:?}", go(&mut d, "draw a line", vec![mouse("down", 300, 300), ("ask_user", json!({"question": "Which colour?"})), mouse("up", 600, 300)]));
    assert_eq!(button(&d), ["mouse down at 300,180", "mouse up at 300,180"], "{got}");
    assert!(got.contains("let go"), "the planner is told that its drag was not made: {got}");
}

#[test]
fn a_press_or_a_drag_never_lands_in_another_apps_window() {
    for layer in [0, 3] {
        for steps in [
            vec![mouse("down", 650, 800)],
            vec![drag(("knob", 650, 800), ("there", 200, 800))],
            vec![drag(("knob", 200, 800), ("there", 650, 800))],
            vec![("click", json!({"label": "spot", "x": 650, "y": 800}))],
            vec![("stroke", json!({"from_x": 200, "from_y": 800, "to_x": 650, "to_y": 800}))],
        ] {
            let mut d = beside("Editor", "Chat", layer);
            let got = format!("{:?}", go(&mut d, "move the knob", steps.clone()));
            assert!(got.contains("Chat"), "{layer} {steps:?} {got}");
            assert!(button(&d).is_empty() && d.drags.is_empty() && d.clicks.is_empty() && !format!("{:?}", d.extra).contains("draw"), "{layer} {steps:?} {:?}", d.extra);
        }
    }
}

#[test]
fn a_release_over_another_app_is_refused_and_the_right_place_still_works() {
    let mut d = beside("Editor", "Chat", 0);
    let got = format!("{:?}", go(&mut d, "move the knob", vec![mouse("down", 200, 300), mouse("up", 650, 800), mouse("up", 400, 300)]));
    assert!(got.contains("still held") && got.contains("Chat"), "{got}");
    assert_eq!(button(&d), ["mouse down at 200,180", "mouse up at 400,180"]);
}

#[test]
fn a_name_behind_another_apps_window_is_not_dragged() {
    // The list still has the knob; what lies at its place is the other app's.
    let mut d = beside("Editor", "Chat", 0);
    d.elements = vec![named("Send", 650.0, 480.0), named("Volume knob", 650.0, 480.0)];
    go(&mut d, "turn the volume up", vec![drag(("Volume knob", 650, 800), ("there", 200, 800))]);
    assert!(d.drags.is_empty(), "{:?}", d.drags);
}

#[test]
fn a_file_is_still_dragged_from_finder_into_another_app() {
    let photo = || vec![named("photo.jpg", 200.0, 180.0)];
    let to = |label: &str| drag(("photo.jpg", 200, 300), (label, 650, 800));
    // The app is named in the request, or for the end.
    for (other, task, label) in [("CapCut", "Kéo photo.jpg vào CapCut", "the timeline"), ("Google Chrome", "drag photo.jpg into the upload page in Chrome", "drop area"), ("Slack", "share the photo with the team", "Slack message area")] {
        let mut d = beside("Finder", other, 0);
        d.elements = photo();
        let got = go(&mut d, task, vec![to(label)]);
        assert_eq!(d.drags, [((200, 180), (650, 480))], "{task} {got:?}");
    }
    // The place has a name of its own there.
    let mut d = beside("Finder", "Mail", 0);
    d.elements = photo().into_iter().chain([named("Attachments", 650.0, 480.0)]).collect();
    go(&mut d, "attach the photo", vec![to("Attachments")]);
    assert_eq!(d.drags.len(), 1);
    // Nothing names it: one more call says which app is meant.
    let mut d = beside("Finder", "Mail", 0);
    d.elements = photo();
    let mut again = to("the message");
    again.1["to_app"] = json!("Mail");
    let got = format!("{:?}", go(&mut d, "attach the photo", vec![to("the message"), again]));
    assert!(got.contains("to_app"), "{got}");
    assert_eq!(d.drags, [((200, 180), (650, 480))]);
    // From a Finder window behind the app in front.
    let mut d = beside("Mail", "Finder", 0);
    d.elements = vec![named("photo.jpg", 650.0, 480.0)];
    go(&mut d, "attach the photo", vec![drag(("photo.jpg", 650, 800), ("the message", 200, 300))]);
    assert_eq!(d.drags, [((650, 480), (200, 180))]);
    // Onto the desktop, where no window lies, and the Dock.
    let mut d = beside("Finder", "Dock", 20);
    d.elements = photo();
    go(&mut d, "tidy up", vec![to("the empty desktop")]);
    assert_eq!(d.drags.len(), 1);
}
