//! The last look before any input leaves Oxidive: who would get it now. The
//! screen the planner saw is up to seconds old, and a dialog that opened since
//! once got a key meant for a page. Every key, click, scroll and Accessibility
//! action asks here right before it is sent.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, anyhow};

use crate::safety;
use crate::target::Element;

/// Who would get an input sent now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Receiver {
    pub app: String,
    pub pid: i32,
    /// The window's number at the window server (0 = none known).
    pub window: u32,
    /// A system dialog on the screen, wherever it is: it may take the keys at
    /// any moment.
    pub dialog: Option<String>,
}

/// The window that has the keyboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub app: String,
    pub pid: i32,
    pub window: u32,
    pub title: String,
}

impl Place {
    /// Still the same one? Within an app a list that opens under a field is a
    /// window of its own at the window server: there the title decides, too.
    pub fn is(&self, r: &Receiver, title: impl FnOnce() -> String) -> bool {
        self.pid == r.pid && (self.window == r.window || r.window == 0 || self.title == title())
    }
}

/// What one press was decided for: the window on top at its point then, and
/// the control found there. It holds for that one step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Aim {
    pub app: String,
    pub pid: i32,
    pub window: u32,
    pub el: Option<Element>,
}

impl Aim {
    /// Still the same window on top? Where it is another one of the same app
    /// (a hint, a list drawn anew), the same control at the same place does.
    pub fn holds(&self, r: &Receiver, now: impl FnOnce() -> Option<Element>) -> bool {
        if self.pid != r.pid {
            return false;
        }
        let near = |a: f64, b: f64| (a - b).abs() <= 2.0;
        let same = |e: &Element, n: &Element| !e.name.is_empty() && e.name == n.name && e.role == n.role && near(e.x, n.x) && near(e.y, n.y) && near(e.w, n.w) && near(e.h, n.h);
        self.window == r.window || self.window == 0 || r.window == 0 || self.el.as_ref().is_some_and(|e| now().is_some_and(|n| same(e, &n)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum To {
    /// Keys, and actions on the app in front.
    Keys,
    /// Whatever is on top at this point.
    Point(f64, f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Refused {
    /// A permission or password dialog.
    Dialog(String),
    /// The game's window is no longer the one in front.
    LeftGame(String),
    /// The field a text was typed into no longer has the focus.
    Field,
    /// Another window came to the front since the keys were planned.
    Elsewhere(String),
    /// Another window lies at the point since the press was decided.
    Covered(String),
    /// An "I'm not a robot" check: the user answers it, always.
    Robot,
    /// Outside the only window this copy may touch.
    Outside(String),
}

#[derive(Clone, Debug, Default)]
pub struct Guard {
    /// The approved way to answer system dialogs is open for this action.
    pub dialogs_ok: bool,
    /// While a local player runs: the window its keys belong to.
    pub game: Option<(i32, u32)>,
    /// While one step types: the window its keys belong to.
    pub keys_for: Option<Place>,
    /// While one step presses: what the press was decided for.
    pub press_for: Option<Aim>,
    /// The user's Stop, read before each piece of a text.
    pub stop: Option<Arc<AtomicBool>>,
    /// How many letters of the step's text have gone out.
    pub sent: usize,
    /// A test copy may act on this process (and window) and nothing else.
    pub only: Option<(i32, Option<u32>)>,
    /// Why the last input was not sent, until the engine reads it.
    pub refused: Option<Refused>,
    broken: Arc<AtomicBool>,
}

impl Guard {
    /// With `OXIDIVE_ONLY=<pid>` or `<pid>:<window number>` for test copies.
    /// It only ever narrows; a value that cannot be read allows nothing.
    pub fn from_env() -> Self {
        Self { only: std::env::var("OXIDIVE_ONLY").ok().map(|v| Self::parse_only(&v)), ..Default::default() }
    }

    fn parse_only(v: &str) -> (i32, Option<u32>) {
        let (p, w) = v.trim().split_once(':').map_or((v.trim(), None), |(p, w)| (p, Some(w)));
        match (p.parse(), w.map(str::parse).transpose()) {
            (Ok(p), Ok(w)) if p > 0 => (p, w),
            _ => (-1, None),
        }
    }

    /// The test limit was crossed: nothing is sent any more, the run ends.
    pub fn broken(&self) -> bool {
        self.broken.load(Ordering::Relaxed)
    }

    fn no(&mut self, r: Refused) -> Result<()> {
        let e = match &r {
            Refused::Dialog(a) => anyhow!("not sent: a macOS dialog ({a}) is on the screen, and only the user answers it"),
            Refused::Robot => anyhow!("not sent: this checks that a person is there, and only the user answers it"),
            Refused::LeftGame(a) => anyhow!("not sent: the game is no longer in front ({a} is)"),
            Refused::Field => anyhow!("not sent: the field lost the focus"),
            Refused::Elsewhere(a) => anyhow!("not sent: {a} came to the front"),
            Refused::Covered(a) => anyhow!("not sent: another window ({a}) is at that point now"),
            Refused::Outside(a) => anyhow!("not sent: this test copy may act only on its test window, and {a} would get it"),
        };
        self.refused = Some(r);
        Err(e)
    }

    pub fn check(&mut self, to: To, r: &Receiver) -> Result<()> {
        if self.broken() {
            return self.no(Refused::Outside(r.app.clone()));
        }
        // The test limit first: no approval widens it.
        if let Some((pid, window)) = self.only {
            let inside = r.pid == pid && window.is_none_or(|w| w == r.window) && r.dialog.is_none() && !safety::system_dialog(&r.app);
            if !inside {
                return self.outside(r.dialog.clone().unwrap_or_else(|| r.app.clone()));
            }
        }
        let dialog = if safety::system_dialog(&r.app) { Some(r.app.clone()) } else { r.dialog.clone().filter(|_| to == To::Keys) };
        if let Some(d) = dialog.filter(|_| !self.dialogs_ok || self.game.is_some()) {
            return self.no(Refused::Dialog(d));
        }
        if to == To::Keys && self.game.is_some_and(|g| g != (r.pid, r.window)) {
            return self.no(Refused::LeftGame(r.app.clone()));
        }
        Ok(())
    }

    /// The text was meant for another field.
    pub fn field(&mut self) -> Result<()> {
        self.no(Refused::Field)
    }

    /// The keys of this step were meant for another window.
    pub fn elsewhere(&mut self, app: String) -> Result<()> {
        self.no(Refused::Elsewhere(app))
    }

    /// The press was decided for another window.
    pub fn covered(&mut self, app: String) -> Result<()> {
        self.no(Refused::Covered(app))
    }

    /// Never sent, whatever the settings say.
    pub fn robot(&mut self) -> Result<()> {
        self.no(Refused::Robot)
    }

    /// What a test copy may use at all: only what goes through `check`, or
    /// touches nothing. The Chrome link, MCP servers, the clipboard and files
    /// reach past its window without any input. The files tool is let through
    /// only in a copy built for one temporary folder (`files::BUILT_FOR`),
    /// which is as narrow a limit of its own.
    pub fn check_tool(&mut self, name: &str) -> Result<()> {
        const WITHIN: [&str; 24] = [
            "click", "drag", "draw", "stroke", "mouse", "hover", "scroll", "key", "hold_key", "type_text", "fill_form", "set_value", "menu", "read_text", "zoom", "wait", "ask_user", "done", "game_mode", "runner", "flyer", "tapper", "platformer", "reflex",
        ];
        let own_folder = name == "files" && crate::files::BUILT_FOR.is_some();
        if self.only.is_some() && !own_folder && !WITHIN.contains(&name) { self.outside(name.to_string()) } else { Ok(()) }
    }

    /// Opening apps and pages, or placing windows: never in a test copy.
    pub fn check_open(&mut self, what: &str) -> Result<()> {
        if self.only.is_some() { self.outside(what.to_string()) } else { Ok(()) }
    }

    fn outside(&mut self, what: String) -> Result<()> {
        self.broken.store(true, Ordering::Relaxed);
        self.no(Refused::Outside(what))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(app: &str, pid: i32, window: u32) -> Receiver {
        Receiver { app: app.into(), pid, window, dialog: None }
    }

    #[test]
    fn a_dialog_gets_nothing_unless_the_approved_way_is_open() {
        let mut g = Guard::default();
        for app in ["UserNotificationCenter", "SecurityAgent", "coreautha", "CoreServicesUIAgent"] {
            assert!(g.check(To::Keys, &at(app, 5, 1)).is_err(), "{app}");
            assert!(g.check(To::Point(1.0, 1.0), &at(app, 5, 1)).is_err(), "{app}");
            assert_eq!(g.refused.take(), Some(Refused::Dialog(app.into())));
        }
        // On the screen but not in front yet: no keys; a click elsewhere is fine.
        let near = Receiver { dialog: Some("SecurityAgent".into()), ..at("Notes", 7, 2) };
        assert!(g.check(To::Keys, &near).is_err());
        assert!(g.check(To::Point(1.0, 1.0), &near).is_ok());
        g.dialogs_ok = true;
        assert!(g.check(To::Point(1.0, 1.0), &at("UserNotificationCenter", 5, 1)).is_ok());
        // Game keys never, whatever is approved.
        g.game = Some((7, 2));
        assert!(g.check(To::Keys, &near).is_err());
    }

    #[test]
    fn game_keys_stay_in_the_window_the_game_was_started_in() {
        let mut g = Guard { game: Some((7, 2)), ..Default::default() };
        assert!(g.check(To::Keys, &at("Chrome", 7, 2)).is_ok());
        assert!(g.check(To::Keys, &at("Chrome", 7, 3)).is_err(), "another window of the same app");
        assert!(g.check(To::Keys, &at("Notes", 8, 2)).is_err());
        assert!(g.check(To::Keys, &at("Chrome", 7, 2)).is_ok(), "no lasting harm");
    }

    #[test]
    fn a_test_copy_ends_at_the_first_step_outside_its_window() {
        for (r, to) in [
            (at("Chrome", 9, 2), To::Keys),
            (at("Chrome", 7, 3), To::Point(1.0, 1.0)),
            (at("UserNotificationCenter", 5, 1), To::Keys),
            (Receiver { dialog: Some("SecurityAgent".into()), ..at("Chrome", 7, 2) }, To::Point(1.0, 1.0)),
        ] {
            let mut g = Guard { only: Some((7, Some(2))), dialogs_ok: true, ..Default::default() };
            assert!(g.check(to, &at("Chrome", 7, 2)).is_ok());
            assert!(g.check(to, &r).is_err(), "{r:?}");
            assert!(g.broken() && g.clone().broken());
            assert!(g.check(to, &at("Chrome", 7, 2)).is_err(), "nothing more after that");
        }
        let mut g = Guard { only: Some((7, None)), ..Default::default() };
        assert!(g.check_open("https://example.com").is_err() && g.broken());
        assert!(Guard::default().check_open("https://example.com").is_ok());
        assert_eq!(Guard::parse_only("12:34"), (12, Some(34)));
        for bad in ["", "x", "12:x", "0", "-4"] {
            assert_eq!(Guard::parse_only(bad), (-1, None), "{bad}");
        }
    }
}
