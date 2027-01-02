//! Orders shown by places that light up one after another (`flash.rs`): the
//! recording starts with each press, and the planner gets the whole order.
use super::*;
use crate::flash::{self, Flashes, Lit};

/// The longest an order is waited for, in seconds.
const LONGEST: f64 = 25.0;

/// Offered only where a request speaks of playing or of lights.
pub(super) fn declaration() -> Value {
    json!({"name": "watch_lights", "behavior": "BLOCKING",
        "description": "When things on screen light up, flash or show for a moment one after another and the order matters: your pictures are seconds apart and miss it, the Mac does not. It has recorded since your last press, goes on until the showing has ended, and returns every place that lit up, in order, with x and y for click. Where different pictures, signs or words show one after another in the same place, your next picture is a sheet of all of them, numbered in their order: then press what matches each. Call it right after the press that starts the showing, in the same reply, and also right after the last press of your answer when the next showing starts by itself. Then press the places in one reply, one click for each, the same place again where it lit twice. seconds: how long to wait for a first light (default 6).",
        "parameters": {"type": "OBJECT", "properties": {"seconds": {"type": "INTEGER"}}, "required": []}})
}

/// The recording is off in the app: it wins too few games yet. Its tests keep
/// it on.
const ON: bool = cfg!(test);

impl Run<'_> {
    /// Whether lights are recorded in this task.
    pub(super) fn records_lights(&self) -> bool {
        ON && self.cfg.mode == Mode::Act && self.private().is_none() && flash::asked(if self.cfg.spoken { &self.heard } else { &self.cfg.task })
    }

    /// Whether the request is a game, and nothing else.
    pub(super) fn playing(&self) -> bool {
        self.cfg.mode == Mode::Act && self.private().is_none() && flash::plays(if self.cfg.spoken { &self.heard } else { &self.cfg.task })
    }

    /// Something is about to be pressed at `at` (pixels; negative: a key).
    /// `before` is the screen just before it.
    pub(super) fn lights_from_here(&mut self, before: &vision::Frame, at: (i32, i32)) {
        if self.game || !self.records_lights() {
            self.flashes = None;
            return;
        }
        let p = (at.0 as f64 / self.scale, at.1 as f64 / self.scale);
        // The button that starts it, pressed once more while an order is
        // shown: what has been seen of it stays.
        let places = self.shown_lit.iter().any(|r| p.0 >= r[0] && p.1 >= r[1] && p.0 <= r[0] + r[2] && p.1 <= r[1] + r[3]);
        let anew = at.0 >= 0 && !places && (self.spots.len() == 1 || !self.shown_lit.is_empty()) && self.spots.iter().any(|s| (s.0 - p.0).hypot(s.1 - p.1) < 12.0);
        if anew && self.flashes.as_ref().is_some_and(|f| f.shows()) {
            return;
        }
        if at.0 >= 0 && at.1 >= 0 {
            self.spots.push((at.0 as f64 / self.scale, at.1 as f64 / self.scale));
        }
        if self.flashes.is_none() {
            self.flashes = self.d.eyes(self.cfg.excluded_apps.clone()).map(|e| Flashes::start(e));
        }
        if let Some(f) = &self.flashes {
            f.press(before, self.scale, (at.0 >= 0 && at.1 >= 0).then(|| (at.0 as f64, at.1 as f64)));
        }
    }

    /// For the next look: an order that was shown since the last press, or
    /// that one is being shown.
    pub(super) fn lights_told(&mut self) -> Option<Value> {
        let f = self.flashes.as_ref()?;
        if f.goes_on() {
            return f.any().then(|| json!("places light up one after another right now: if their order matters, call watch_lights, which returns all of it from the first one on"));
        }
        let (many, more) = f.pictures();
        if many > 1 {
            return Some(json!(if more { "different pictures are shown one after another in one place right now: if their order matters, call watch_lights, which gives you all of them from the first one on" } else { "different pictures have shown one after another in one place: call watch_lights now, and it gives you all of them in their order" }));
        }
        let lit = f.take();
        // Far smaller ones than the order shown last are words that flicker:
        // that order still stands.
        let area = |r: &[f64; 4]| r[2] * r[3];
        let least = self.shown_lit.iter().map(area).reduce(f64::min).unwrap_or(0.0);
        if lit.iter().all(|l| area(&l.at) * 4.0 < least) {
            return None;
        }
        (lit.len() > 1).then(|| self.places(&lit))
    }

    pub(super) fn watch_lights(&mut self, a: &Value) -> Result<Next> {
        let first = a["seconds"].as_f64().unwrap_or(6.0).clamp(1.0, 20.0);
        if self.flashes.is_none() {
            let now = self.d.grab()?;
            self.lights_from_here(&now, (-1, -1));
        }
        self.state(State::Thinking, "Watching the lights");
        let t = Instant::now();
        loop {
            let Some(f) = &self.flashes else {
                return Ok(Next::Failed(json!({"ok": false, "error": "this screen can't be watched: look at the pictures instead"})));
            };
            let (any, on, s) = (f.any(), f.goes_on(), t.elapsed().as_secs_f64());
            if self.ctl.stopped() {
                return Ok(Next::End(Outcome::Stopped, "Stopped".into()));
            }
            if self.catches() && f.crowd() {
                let _ = f.take();
                return Ok(Next::Ok(json!({"ok": true, "lit": [], "note": "this is no order that is shown: things come and go by themselves, several at a time. Call catch_things now, without press"})));
            }
            let (many, more) = f.pictures();
            // A message or a button that changed lights up, too: it ends no
            // showing of pictures that still goes on.
            if many > 1 && !more || any && !on && !more && !f.larger() || !any && s > first || s > LONGEST || self.ctl.has_said() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let pictures = self.flashes.as_ref().map(|f| f.take_pictures()).unwrap_or_default();
        let lit = self.flashes.as_ref().map(|f| f.take()).unwrap_or_default();
        // Several places that lit up while something else went on in one.
        let area = |r: &[f64; 4]| r[2] * r[3];
        let most = lit.iter().map(|l| area(&l.at)).fold(0.0, f64::max);
        let like: Vec<&Lit> = lit.iter().filter(|l| area(&l.at) * 3.0 >= most).collect();
        let apart = like.iter().enumerate().filter(|(i, l)| like[..*i].iter().all(|o| (o.at[0] - l.at[0]).hypot(o.at[1] - l.at[1]) > 24.0)).count();
        if pictures.len() > 1 && apart <= pictures.len() {
            let n = pictures.len().min(24);
            let seconds: Vec<f64> = pictures.iter().take(n).map(|p| round1(p.from)).collect();
            self.sheet_next = Some(vision::encode_jpeg(&crate::catcher::strip(pictures.into_iter().take(n).map(|p| p.picture).collect()), None, 1600, 85)?);
            (self.to_repeat, self.order_over) = (n, None);
            self.shown_lit.clear();
            return Ok(Next::Ok(json!({"ok": true, "count": n, "seconds": seconds, "note": "these showed one after another in one place. The next picture is the sheet of them, numbered in their order, not the screen: don't click on it. Press the thing that matches each, in that order, all in one reply, twice where two in a row are alike"})));
        }
        if lit.is_empty() {
            return Ok(Next::Ok(json!({"ok": true, "lit": [], "note": "nothing lit up since the last press: look whether the showing has to be started, or wait for it with this tool again"})));
        }
        Ok(Next::Ok(json!({"ok": true, "count": lit.len(), "lit": self.places(&lit), "note": "in the order in which they lit up. Leave out one that is plainly no part of the order (a message, a score). One without a name is a place in a picture: click its x and y"})))
    }

    /// Whether a place is one of several that lit up in an order just shown:
    /// it is pressed to repeat that order.
    pub(super) fn lit_up(&self, x: f64, y: f64) -> bool {
        let on = |r: &&[f64; 4]| x >= r[0] && y >= r[1] && x <= r[0] + r[2] && y <= r[1] + r[3];
        self.playing() && self.shown_lit.iter().find(on).is_some_and(|r| self.shown_lit.iter().any(|o| (o[0] - r[0]).hypot(o[1] - r[1]) > 24.0))
    }

    /// A press that goes on with an order of which the page has just said that
    /// it was wrong: it would be wrong too, and hide the next showing.
    pub(super) fn order_is_over(&mut self, x: f64, y: f64) -> Option<Value> {
        if !self.lit_up(x, y) {
            return None;
        }
        let said = self.order_over.take()?;
        self.to_repeat = 0;
        Some(json!({"ok": false, "error": format!("not pressed: the page said “{}” to the press before this one, so the rest of that order is wrong too. It may be shown again right now: call watch_lights at once, then press the whole order anew from its first place", safety::short(&said))}))
    }

    /// Each with a place to click, and its name where it has one.
    fn places(&mut self, lit: &[Lit]) -> Value {
        let els = self.d.elements();
        let (pw, ph) = self.points;
        let named = |x: f64, y: f64| {
            let holds = |e: &&Element| !e.name.trim().is_empty() && x >= e.x && y >= e.y && x <= e.x + e.w && y <= e.y + e.h && e.w * e.h < pw * ph / 4.0;
            // The button, not the picture or the word drawn on it.
            let button = |e: &&Element| matches!(e.role.as_str(), "AXButton" | "AXLink" | "AXCheckBox" | "AXRadioButton" | "AXMenuButton");
            let least = |a: &&Element, b: &&Element| (a.w * a.h).total_cmp(&(b.w * b.h));
            els.iter().filter(holds).filter(button).min_by(least).or_else(|| els.iter().filter(holds).min_by(least)).map(|e| safety::short(&e.name).to_string())
        };
        let (lw, lh) = self.look_points();
        self.to_repeat = lit.len();
        self.order_over = None;
        self.shown_lit = lit.iter().map(|l| l.at).collect();
        let mut out = Vec::new();
        for l in lit.iter().take(40) {
            let (x, y) = (l.at[0] + l.at[2] / 2.0, l.at[1] + l.at[3] / 2.0);
            let mut v = json!({"x": (x / lw * 1000.0).round(), "y": (y / lh * 1000.0).round(), "width": (l.at[2] / lw * 1000.0).round(), "height": (l.at[3] / lh * 1000.0).round(), "second": round1(l.from)});
            if let Some(n) = named(x, y) {
                v["name"] = json!(n);
            }
            out.push(v);
        }
        json!(out)
    }
}
