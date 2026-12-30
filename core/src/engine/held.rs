//! The mouse button between two calls, and whose window takes a press.
use super::*;

/// The button Oxidive holds down now: a `mouse` down whose up has not come.
#[derive(Default)]
pub(super) struct Held {
    /// Where it was pressed.
    from: Option<(i32, i32)>,
    /// It was let go before the planner did it, which is not told yet.
    lost: bool,
    /// The planner was told once that it is still down.
    told: bool,
}

impl Run<'_> {
    pub(super) fn holds(&mut self, at: Option<(i32, i32)>) {
        self.held = Held { from: at, ..Default::default() };
    }

    /// Never left down: not when a task ends in any way, nor while the user
    /// is asked something. Back where it was pressed, so nothing is dropped
    /// anywhere; where the pointer is, once the user has moved it.
    pub(super) fn release_held(&mut self) {
        let Some(from) = self.held.from.take() else { return };
        self.held.lost = true;
        // A press by the user, or a click since, has already ended it.
        if self.d.button_down() == Some(false) {
            return;
        }
        let at = if self.user_took_over() { self.d.cursor().unwrap_or(from) } else { from };
        let _ = self.d.mouse_button(at.0, at.1, false);
        self.pointer = self.d.cursor();
    }

    /// An up whose down is already over: the drag was not made.
    pub(super) fn let_go_before(&mut self) -> Option<Next> {
        std::mem::take(&mut self.held.lost)
            .then(|| Next::Failed(json!({"ok": false, "error": "not released: the button was let go where it was pressed while the user was asked, so nothing was dragged. Look again and start over with down"})))
    }

    /// The task is said to be done with the button still down.
    pub(super) fn still_held(&mut self) -> Option<Next> {
        (self.held.from.is_some() && !std::mem::replace(&mut self.held.told, true))
            .then(|| Next::Failed(json!({"ok": false, "error": "not done: the mouse button is still held down. Release it where it belongs (mouse up), look at the result, then call done"})))
    }

    /// Another app whose window would take a press or a release at `at`,
    /// where `words` (the end's label, the request) do not say that app.
    /// `el`: the control found for it by name; one that is really on top
    /// there is what was meant, whichever app it is in.
    pub(super) fn takes_it(&mut self, at: (f64, f64), el: Option<&Element>, words: &[&str]) -> Option<String> {
        if self.cfg.mode != Mode::Act || !point_check_on() || at.1 <= 30.0 {
            return None;
        }
        let top = self.d.top_window_at(at.0, at.1).filter(covers_click)?;
        if words.iter().any(|w| names_app(w, &top.owner)) {
            return None;
        }
        if let Some(e) = el
            && self.d.element_at(at.0, at.1).is_some_and(|h| h.role == e.role && match_score(&e.name, &h.name) > 0)
        {
            return None;
        }
        Some(top.owner)
    }
}

/// In every way a run can end, a panic too.
impl Drop for Run<'_> {
    fn drop(&mut self) {
        self.release_held();
    }
}

/// Whether `words` name the app: "Chrome" is Google Chrome.
fn names_app(words: &str, app: &str) -> bool {
    let low = app.to_lowercase();
    let short = ["google ", "microsoft ", "adobe "].iter().find_map(|m| low.strip_prefix(m)).unwrap_or(&low);
    let split = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let (words, name) = (split(words), split(short));
    !name.is_empty() && words.windows(name.len()).any(|w| w == name)
}
