//! Keys stay in the window they were planned for. A page another program
//! opens, a call that comes in or a reminder can take the front at any
//! moment, also in the middle of a text: it gets nothing of it.
use super::*;

/// What a step just done may still bring to the front by itself.
const COMES: Duration = Duration::from_millis(3000);

fn types(name: &str) -> bool {
    matches!(name, "type_text" | "fill_form" | "key" | "hold_key")
}

impl Run<'_> {
    /// Before a step: its keys belong to the window of the last look.
    pub(super) fn keep_keys(&mut self, name: &str) {
        // Oxidive's own window in front: the app is brought back first.
        let mut place = self.keys_at.clone().filter(|p| types(name) && !p.app.is_empty() && !is_helper(&p.app));
        // An app that was asked for a moment ago may open late: the step
        // after it was planned for that one.
        if self.brings_front && self.own_input_at.is_some_and(|t| t.elapsed() < COMES) {
            place = place.and_then(|_| self.d.place());
        }
        if let Some(g) = self.d.guard() {
            g.keys_for = place;
        }
    }

    /// After a step: a click or a key may have opened another window. Typing
    /// and a click into a field open none.
    pub(super) fn keys_went(&mut self, call: &FnCall) {
        if let Some(g) = self.d.guard() {
            g.keys_for = None;
        }
        let stays = matches!(call.name.as_str(), "type_text" | "fill_form" | "scroll" | "hover" | "wait" | "read_text" | "zoom") || (call.name == "click" && call.args["for_typing"].as_bool() == Some(true));
        self.brings_front = !stays;
        if self.brings_front {
            self.keys_at = self.d.place();
        }
    }

    fn typed_so_far(&self, call: &FnCall, sent: usize, was: &str) -> String {
        let of = call.args["text"].as_str().map_or(0, |t| t.chars().count());
        if of > 0 && sent > 0 { format!("{sent} of {of} letters were typed{was} before it, the rest was not") } else { "nothing of this step was sent to it".to_string() }
    }

    pub(super) fn field_left(&mut self, call: &FnCall, sent: usize) -> Value {
        let whole = self.typed_so_far(call, sent, "");
        json!({"ok": false, "error": format!("stopped: the field lost the focus while the text went in. {whole}. Look, read what the field holds now, click into it at the place where the text ends, and go on from there")})
    }

    pub(super) fn came_between(&mut self, call: &FnCall, sent: usize, who: &str) -> Value {
        let was = self.keys_at.clone().unwrap_or_default();
        let whole = self.typed_so_far(call, sent, &format!(" in {}", was.app));
        json!({"ok": false, "error": format!("stopped: another window ({who}) came to the front by itself. {whole}. Look, bring the window you were in back to the front, read what the field holds now, and go on from there; leave the other window as it is")})
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{nothing, run};
    use crate::live::calls;
    use super::*;
    use crate::fake::FakeDesktop;

    const LETTER: &str = "Dear Lan, thank you for the plants. We will bring the pots on Sunday morning.";

    fn write(set: impl FnOnce(&mut FakeDesktop), steps: &[(&str, Value)]) -> (FakeDesktop, String) {
        let mut d = FakeDesktop::new();
        (d.front, d.window, d.title) = ("Google Chrome".into(), 11, "New message".into());
        set(&mut d);
        let script = vec![calls(steps), calls(&[("done", json!({"summary": "ok"}))])];
        let (_, _, got) = run(script, Mode::Act, &mut d, nothing);
        let got = got.iter().map(|v| v.to_string()).collect::<String>();
        (d, got)
    }

    /// A page another program opened took the rest of a letter.
    #[test]
    fn a_window_that_comes_in_the_middle_of_a_text_gets_none_of_it() {
        for (app, window, title) in [("Notes", 90, "News"), ("Google Chrome", 12, "Reminder")] {
            let (d, got) = write(|d| d.comes_after = Some((2, app.into(), window, title.into())), &[("type_text", json!({"text": LETTER})), ("key", json!({"combo": "return"}))]);
            let typed = d.typed.concat();
            assert!(LETTER.starts_with(&typed) && typed.len() > 10 && typed.len() < 45, "{app}: {typed}");
            assert!(d.keys.is_empty(), "no key after it either: {:?}", d.keys);
            assert!(got.contains("came to the front by itself") && got.contains(&format!("{} of {}", typed.chars().count(), LETTER.chars().count())), "{got}");
        }
    }

    /// The focus went to another field of the same page.
    #[test]
    fn a_text_ends_when_its_field_loses_the_focus() {
        let (d, got) = write(|d| d.leaves_after = Some(2), &[("type_text", json!({"text": LETTER})), ("key", json!({"combo": "return"}))]);
        let typed = d.typed.concat();
        assert!(LETTER.starts_with(&typed) && typed.len() > 10 && typed.len() < 45 && d.keys.is_empty(), "{typed} {:?}", d.keys);
        assert!(got.contains("the field lost the focus") && got.contains(&format!("{} of {}", typed.chars().count(), LETTER.chars().count())), "{got}");
    }

    fn area(d: &mut FakeDesktop) {
        d.focused_role = "AXTextArea".into();
        d.elements.push(crate::target::Element { role: "AXTextArea".into(), name: "Letter".into(), x: 100.0, y: 100.0, w: 600.0, h: 300.0, ..Default::default() });
    }

    /// Told that a text "did not go in", a planner types it a second time.
    #[test]
    fn a_page_that_takes_a_long_text_in_slowly_is_not_told_as_missing() {
        let long = LETTER.repeat(6);
        // The last one takes in no more than its first letters.
        for (slow, missing) in [(Some((0, 20)), false), (None, false), (Some((4, 0)), true)] {
            let (d, got) = write(|d| { area(d); d.slow_field = slow }, &[("type_text", json!({"text": long}))]);
            assert_eq!(d.typed.concat(), long);
            assert_eq!(got.contains("did not go in"), missing, "{slow:?}");
        }
    }

    /// Chrome tells the first 10,000 bytes of a field, whatever it holds.
    #[test]
    fn a_field_that_tells_only_its_beginning_is_not_told_as_missing() {
        let long = "Câu lạc bộ họp sáng chủ nhật 🌿, ai cũng mang một chậu cây nhỏ. ".repeat(140);
        assert!(long.chars().count() < 10_000 && long.len() > 10_500);
        let (d, got) = write(|d| { area(d); d.tells_most = Some(10_000) }, &[("type_text", json!({"text": long}))]);
        assert_eq!(d.typed.concat(), long);
        assert!(!got.contains("did not go in") && !got.contains("the text you typed") && got.contains("only the first part"));
        // One that takes in no more than its first letters is still told.
        let (_, got) = write(|d| { area(d); d.slow_field = Some((400, 0)) }, &[("type_text", json!({"text": long}))]);
        assert!(got.contains("did not go in"));
    }

    #[test]
    fn stop_ends_a_text_in_the_middle() {
        let mut d = FakeDesktop::new();
        (d.front, d.window, d.title) = ("Google Chrome".into(), 11, "New message".into());
        d.stops_after = Some(2);
        let script = vec![calls(&[("type_text", json!({"text": LETTER})), ("key", json!({"combo": "return"}))]), calls(&[("done", json!({"summary": "ok"}))])];
        let (r, _, _) = run(script, Mode::Act, &mut d, nothing);
        let typed = d.typed.concat();
        assert!(r.outcome == Outcome::Stopped && typed.len() > 10 && typed.len() < 45 && d.keys.is_empty(), "{:?} {typed} {:?}", r.outcome, d.keys);
    }

    /// The list that opens under a field is a window of its own, same title.
    #[test]
    fn a_list_under_the_field_does_not_stop_the_text() {
        let (d, got) = write(|d| d.comes_after = Some((2, "Google Chrome".into(), 12, "New message".into())), &[("type_text", json!({"text": LETTER}))]);
        assert_eq!(d.typed.concat(), LETTER, "{got}");
    }

    /// It came after the look, before the first letter.
    #[test]
    fn a_window_that_came_since_the_look_gets_nothing() {
        for step in [("type_text", json!({"text": "Hello Lan"})), ("key", json!({"combo": "return"}))] {
            // Picture 2 is the planner's, 3 is taken by the step itself.
            let (d, got) = write(|d| d.comes_at_grab = Some((3, "Google Chrome".into(), 90, "News".into())), &[step.clone()]);
            assert!(d.typed.is_empty() && d.keys.is_empty(), "{:?} {:?} {:?}", d.typed, d.keys, d.comes_at_grab);
            assert!(got.contains("came to the front by itself"), "{:?} {got}", step.0);
        }
    }
}
