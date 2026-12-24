//! Trial: the steps that did the same request last time (`crate::again`),
//! carried out through the same name matching, checks and safety gate as the
//! planner's own, but with nobody looking. So here a click needs its control
//! by name, and whatever would ask the user is not done at all.
use std::time::{Duration, Instant};

use serde_json::json;

use super::{FnCall, Next, Run};
use crate::again::{Step, note};
use crate::target::match_score;

/// How long a page may take to show the control a step needs.
const APPEAR: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 4000 });

impl Run<'_> {
    /// Whether anything was done, and what the planner is to be told.
    pub(super) fn repeat(&mut self, steps: &[Step]) -> Option<String> {
        self.repeating = true;
        let mut ran = Vec::new();
        let mut stopped = None;
        for s in steps {
            if self.ctl.stopped() {
                break;
            }
            if self.ctl.paused() || self.user_took_over() || self.user_moved_mouse() {
                stopped = Some("the user took the mouse or keyboard".to_string());
                break;
            }
            match self.repeat_one(s) {
                Ok(true) => ran.push(s.told()),
                Ok(false) => {}
                Err(why) => {
                    stopped = Some(why);
                    break;
                }
            }
        }
        self.repeating = false;
        (self.t.actions > 0 || !ran.is_empty()).then(|| note(&ran, stopped.as_deref()))
    }

    /// False: not needed, the switch is that way already.
    fn repeat_one(&mut self, s: &Step) -> Result<bool, String> {
        let front = self.d.front_app().unwrap_or_default();
        if !s.app.is_empty() && !front.eq_ignore_ascii_case(&s.app) {
            self.carry_out("open_app", json!({"name": s.app}))?;
        }
        let label = s.label().to_string();
        if !label.is_empty() {
            let t = Instant::now();
            let found = loop {
                let els = self.d.elements();
                let hit = match &s.switch {
                    Some((role, _)) => els.into_iter().find(|e| e.role == *role && match_score(&label, &e.name) > 0),
                    None => els.into_iter().find(|e| match_score(&label, &e.name) > 0),
                };
                if hit.is_some() || t.elapsed() > APPEAR || self.ctl.stopped() {
                    break hit;
                }
                std::thread::sleep(Duration::from_millis(80));
            };
            if let Some((_, was)) = &s.switch {
                match found {
                    None => return Err(format!("{label} is not there")),
                    Some(_) if was.is_empty() => return Err(format!("how {label} stood last time is not known")),
                    Some(e) if e.value != *was => return Ok(false),
                    Some(_) => {}
                }
            }
        }
        let changed = self.carry_out(&s.name, s.args.clone())?;
        // It did something then and nothing now: what follows was planned on
        // what it did.
        if s.changed >= 1.0 && changed.is_some_and(|c| c < 0.1) {
            return Err(format!("{} changed nothing on the screen", s.told()));
        }
        Ok(true)
    }

    fn carry_out(&mut self, name: &str, args: serde_json::Value) -> Result<Option<f64>, String> {
        self.t.actions += 1;
        match self.execute(&FnCall { id: "again".into(), name: name.into(), args }, 0.0) {
            Ok(Next::Ok(v)) if v["ok"] != false => Ok(v["screen_changed_percent"].as_f64()),
            Ok(Next::Ok(v) | Next::Failed(v)) => Err(crate::notebook::line(v["error"].as_str().unwrap_or("it failed"), 160)),
            Ok(Next::End(_, why) | Next::Done(why)) => Err(crate::notebook::line(&why, 160)),
            Err(e) => Err(crate::notebook::line(&format!("{e:#}"), 160)),
        }
    }
}
