//! The tool for things that show for a moment or move (`catcher.rs`).
use super::*;
use crate::catcher::{self, Player, Sight};
use crate::clock;

/// Seconds the place is looked at before the planner chooses.
const WATCHED: f64 = 3.0;
/// So many wrong presses in one task, and no more are made by this tool.
const ENOUGH: usize = 4;
/// So many presses in a row that the page did not count end a round.
const IDLE_PRESSES: u32 = 4;
/// Nothing wanted came for so long: the round is over.
const QUIET: f64 = 6.0;

/// Offered only where a request speaks of playing or of such things.
pub(super) fn declaration() -> Value {
    json!({"name": "catch_things", "behavior": "BLOCKING",
        "description": "When things show only for a moment or move about, and some of them must be pressed and others not: your pictures are seconds apart, the Mac looks many times a second. First call it without press, in the same reply right after the press that starts the round: it looks on for 3 seconds, and your next picture is a sheet of every kind of thing that came, numbered. Then call it with press, the numbers of the kinds to press (the same thing may be there more than once, such as in two sizes): the Mac presses each as soon as it comes and leaves everything else alone, for seconds (default 20, at most 60) or until it has made `most` presses. Call it again with the same numbers to go on. by says what makes one wanted, and you need to give one number for each such thing only: shape (every circle, whatever its colour), colour (every green one, however it is turned), writing (every 4, whatever its colour); leave it out when all of how they look counts. With shape or colour nothing else on them is looked at, so never use one that those to leave alone share. When a small sign on them decides (a badge, a mark, a flag) and the things themselves come in several colours, give sign, the colour of that sign on the wanted ones as #rrggbb, and never_sign, its colour on those to leave alone, with the numbers of whole things in press, and leave by out. Where the things are words or numbers and what they say decides, don't use numbers of the sheet, and don't look on first: right after the press that starts the round call it with words, every word that may come and is wanted, those not seen yet too, as long a list as it takes, in the page's language; or with numbers, the rule for them: even, odd, prime, multiple of 3, above 50, below 50, 10 to 20. The Mac then reads each as it comes and presses only those.",
        "parameters": {"type": "OBJECT", "properties": {"press": {"type": "ARRAY", "items": {"type": "INTEGER"}}, "seconds": {"type": "INTEGER"}, "most": {"type": "INTEGER"}, "by": {"type": "STRING", "enum": ["shape", "colour", "writing"]}, "sign": {"type": "STRING"}, "never_sign": {"type": "STRING"}, "words": {"type": "ARRAY", "items": {"type": "STRING"}}, "numbers": {"type": "STRING"}}, "required": []}})
}

/// Whether a call did something or has something new to show, though the page
/// looks as it did before.
pub(super) fn went_on(result: &Value) -> bool {
    result["presses"].as_u64() > Some(0) || result["new_numbers"].as_array().is_some_and(|n| !n.is_empty())
}

/// Which numbers are wanted.
#[derive(Debug, PartialEq)]
enum Rule {
    Even,
    Odd,
    Prime,
    Multiple(i64),
    Between(i64, i64),
}

impl Rule {
    fn of(t: &str) -> Option<Self> {
        let low = t.to_lowercase();
        let n: Vec<i64> = low.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
        let has = |w: &str| low.contains(w);
        Some(match n[..] {
            [] if has("even") => Self::Even,
            [] if has("odd") => Self::Odd,
            [] if has("prime") => Self::Prime,
            [n] if n > 0 && (has("multiple") || has("divisible")) => Self::Multiple(n),
            [n] if has("at least") || has(">=") => Self::Between(n, i64::MAX),
            [n] if has("at most") || has("<=") => Self::Between(i64::MIN, n),
            [n] if has("above") || has("more") || has("over") || has("greater") || has(">") => Self::Between(n + 1, i64::MAX),
            [n] if has("below") || has("less") || has("under") || has("<") => Self::Between(i64::MIN, n - 1),
            [a, b] if a <= b && !has("not") && !has("multiple") => Self::Between(a, b),
            _ => return None,
        })
    }

    fn holds(&self, n: i64) -> bool {
        match *self {
            Self::Even => n % 2 == 0,
            Self::Odd => n % 2 != 0,
            Self::Prime => n > 1 && (2..).take_while(|d| d * d <= n).all(|d| n % d != 0),
            Self::Multiple(m) => n % m == 0,
            Self::Between(a, b) => (a..=b).contains(&n),
        }
    }
}

/// What the page did after the presses of one round.
#[derive(Default)]
pub(super) struct Tally {
    placed: Vec<((i32, i32), String)>,
    /// What it says when all is well.
    fine: Vec<String>,
    counted: u32,
    /// Presses in a row after which no count went up.
    idle: u32,
}

/// Whether a count went up that stood at the same place before.
fn rose(old: &[((i32, i32), String)], new: &[((i32, i32), String)]) -> bool {
    let first = |t: &str| (!t.contains(':')).then(|| t.split(|c: char| !c.is_ascii_digit()).find(|n| !n.is_empty()).and_then(|n| n.parse::<i64>().ok())).flatten();
    let rest = |t: &str| t.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
    new.iter().any(|(at, n)| old.iter().any(|(was, o)| {
        (at.0 - was.0).abs() < 12 && (at.1 - was.1).abs() < 3 && rest(o) == rest(n) && matches!((first(o), first(n)), (Some(a), Some(b)) if b > a && b - a <= 20)
    }))
}

/// Whether a text is a message, not a clock, a count or the name on a thing.
fn tells(text: &str) -> bool {
    text.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count() >= if text.chars().any(|c| c.is_ascii_digit()) { 6 } else { 3 } && !crate::again::slipped(text) && crate::again::said_by([text].into_iter()) != Some(crate::again::Said::Went)
}

/// The tool is off in the app: it wins too few games yet. Its tests keep it
/// on.
const ON: bool = cfg!(test);

impl Run<'_> {
    /// Whether the tool is offered in this task.
    pub(super) fn catches(&self) -> bool {
        ON && self.cfg.mode == Mode::Act && self.private().is_none() && catcher::asked(if self.cfg.spoken { &self.heard } else { &self.cfg.task })
    }

    /// The window in front, one pixel to a point, and when it was taken.
    fn seen_in(&mut self, area: (f64, f64, f64, f64)) -> Result<(vision::Frame, Instant)> {
        let t = clock::now();
        let f = self.d.grab_region(area.0, area.1, area.2, area.3)?;
        let took = clock::since(t);
        Ok((catcher::to_points(&f, f.w as f64 / area.2), t + took / 2))
    }

    pub(super) fn catch_things(&mut self, a: &Value) -> Result<Next> {
        let front = self.d.front_app().unwrap_or_default();
        if safety::is_excluded(&front, &self.cfg.excluded_apps) {
            return Ok(Next::Failed(json!({"ok": false, "error": "this app may not be looked at"})));
        }
        let (x, y, w, h) = self.game_window(&front);
        let area = (x.round(), y.round(), w.floor(), h.floor());
        let words: Vec<String> = a["words"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).map(|w| w.trim().to_lowercase()).filter(|w| !w.is_empty()).collect();
        let rule = a["numbers"].as_str().map(str::trim).filter(|r| !r.is_empty());
        if !words.is_empty() || rule.is_some() {
            let rule = match rule.map(|r| Rule::of(r).ok_or(r)).transpose() {
                Ok(r) => r,
                Err(r) => return Ok(Next::Failed(json!({"ok": false, "error": format!("{r:?} is no rule for numbers that is known here: even, odd, prime, multiple of 3, above 50, below 50 or 10 to 20; or give the numbers themselves as words")}))),
            };
            if self.scolds.len() >= ENOUGH || self.uncounted >= 2 || self.astray() {
                return Ok(self.gives_up());
            }
            return self.press_by_name(&words, rule, area, a);
        }
        let want: Vec<usize> = a["press"].as_array().into_iter().flatten().filter_map(|n| n.as_u64()).filter(|n| *n > 0).map(|n| n as usize - 1).collect();
        if want.is_empty() {
            return self.look_on(area);
        }
        let Some(mut sight) = self.sight.take() else {
            return Ok(Next::Failed(json!({"ok": false, "error": "nothing was looked at yet: call it without press first"})));
        };
        if let Some(n) = want.iter().find(|n| **n >= sight.kinds.len()) {
            let error = format!("there is no number {} on the sheet: it has {}", n + 1, sight.kinds.len());
            self.sight = Some(sight);
            return Ok(Next::Failed(json!({"ok": false, "error": error})));
        }
        if self.scolds.len() >= ENOUGH || self.uncounted >= 2 || self.astray() {
            self.sight = Some(sight);
            return Ok(self.gives_up());
        }
        if let Some(c) = ["sign", "never_sign"].iter().filter_map(|k| a[*k].as_str()).find(|c| crate::reflex::parse_color(c).is_none()) {
            let error = format!("{c:?} is no colour that is known here: give it as #rrggbb");
            self.sight = Some(sight);
            return Ok(Next::Failed(json!({"ok": false, "error": error})));
        }
        let r = self.press_as_they_come(&mut sight, want, area, a);
        self.sight = Some(sight);
        r
    }

    fn gives_up(&self) -> Next {
        Next::Failed(json!({"ok": false, "error": format!("not pressed: {} presses were wrong by now and {} more were not counted by the page, so what tells the wanted ones is not clear enough for this tool. Press by hand with click only one you are sure of, or call done and say how it stands and how many were wrong", self.scolds.len(), self.strays)}))
    }

    /// Presses what comes by what it says: known from the newest look, and
    /// once more right before the press.
    fn press_by_name(&mut self, words: &[String], rule: Option<Rule>, area: (f64, f64, f64, f64), a: &Value) -> Result<Next> {
        let secs = a["seconds"].as_f64().unwrap_or(20.0).clamp(1.0, 60.0);
        let most = a["most"].as_u64().filter(|n| *n > 0).unwrap_or(u64::MAX);
        self.state(State::Acting, "Pressing what comes");
        let wanted = |name: &str| {
            let n = name.trim().to_lowercase();
            words.contains(&n) || rule.as_ref().zip(n.parse::<i64>().ok()).is_some_and(|(r, n)| r.holds(n))
        };
        let title = self.d.window_title();
        let mut hands = game::Watch::new(&mut *self.d);
        let (t0, mut presses, mut takes) = (clock::now(), 0u64, 0.06);
        self.game_texts = self.short_texts();
        let placed = self.placed_texts();
        let known = self.tally.take().map(|t| t.fine);
        let mut tally = Tally { fine: known.unwrap_or_else(|| placed.iter().map(|t| t.1.clone()).collect()), placed, ..Tally::default() };
        // What stood there before and never moves is no thing that comes.
        let (mut before, mut pressed): (Vec<(String, f64, f64, f64)>, Vec<(String, f64, f64, f64)>) = (Vec::new(), Vec::new());
        let (mut ended, mut scolded, mut last, mut read, mut said_by) = ("time", None, 0.0, 0usize, Vec::<String>::new());
        while clock::since(t0).as_secs_f64() < secs {
            if self.ctl.stopped() {
                return Ok(Next::End(Outcome::Stopped, "Stopped".into()));
            }
            hands.look(&mut *self.d);
            if hands.state.get() != Hands::Off || self.ctl.has_said() {
                ended = "the user has the screen";
                break;
            }
            if self.d.window_title() != title {
                ended = "the page is another one now";
                break;
            }
            let at = clock::now();
            let t = at.saturating_duration_since(t0).as_secs_f64();
            let mut now = self.named_things(area)?;
            let looked = clock::since(at).as_secs_f64();
            now.retain(|(n, ..)| wanted(n));
            read += now.len();
            if !now.is_empty() {
                last = t;
            }
            let free = |n: &str, x: f64, y: f64| !pressed.iter().any(|(o, a, b, s)| o == n && t - s < 1.5 && (a - x).hypot(b - y) < 120.0);
            let next = now.iter().filter(|(n, x, y)| free(n, *x, *y)).find_map(|(n, x, y)| {
                let was = before.iter().filter(|b| b.0 == *n).min_by(|a, b| (a.1 - x).hypot(a.2 - y).total_cmp(&(b.1 - x).hypot(b.2 - y))).filter(|b| (b.1 - x).hypot(b.2 - y) < 120.0)?;
                let dt = (t - was.3).max(0.02);
                let lead = looked / 2.0 + takes;
                Some((n.clone(), x + (x - was.1) / dt * lead, y + (y - was.2) / dt * lead))
            });
            before = now.iter().map(|(n, x, y)| (n.clone(), *x, *y, t)).collect();
            if let Some((n, x, y)) = next {
                // In the newest frame it has to be that one still.
                let there = self.d.element_at(x, y);
                if let Some(e) = there.as_ref().filter(|e| e.role == "AXLink" || may_harm(&e.name) || crate::pay::costs(&e.name)) {
                    return Ok(Next::Failed(json!({"ok": false, "presses": presses, "error": format!("stopped: “{}” lies there, and this tool does not press such a thing. Use click for it", safety::short(&e.name))})));
                }
                if there.is_some_and(|e| !e.name.trim().is_empty() && e.w * e.h < area.2 * area.3 / 8.0 && e.name.trim().to_lowercase() != n.to_lowercase()) {
                    continue;
                }
                self.go_on()?;
                let c = clock::now();
                self.d.click(x.round() as i32, y.round() as i32)?;
                takes = takes * 0.7 + clock::since(c).as_secs_f64().min(0.5) * 0.3;
                self.own_input_at = Some(Instant::now());
                hands.own_click(&mut *self.d);
                presses += 1;
                pressed.push((n.clone(), x, y, t));
                // What the page does to it is heard before the next one.
                clock::rest(Duration::from_millis(130));
                let idle = tally.idle;
                let mut said = self.hear_press(&mut tally);
                if said.is_none() && tally.idle > idle {
                    // The count may come a little later: not two for one.
                    (tally.idle, self.strays) = (idle, self.strays.saturating_sub(usize::from(self.hits > 0)));
                    clock::rest(Duration::from_millis(200));
                    said = self.hear_press(&mut tally);
                }
                if let Some(said) = said {
                    said_by.push(n);
                    scolded = Some(said);
                    ended = "the page says that a press was wrong";
                    break;
                }
                if self.hits > 0 && (tally.idle >= IDLE_PRESSES || self.astray()) {
                    ended = "the page did not count the last presses";
                    break;
                }
                if presses >= most {
                    ended = "all presses made";
                    break;
                }
            }
            if t - last > if read == 0 { 6.0 } else { QUIET * 2.0 } {
                ended = if read == 0 { "nothing of that kind could be read" } else { "none of them came any more" };
                break;
            }
            clock::rest(Duration::from_millis(30).saturating_sub(clock::since(at)));
        }
        let counted = tally.counted;
        self.tally = Some(tally);
        self.caught += presses as usize;
        if ended == "the page did not count the last presses" {
            self.uncounted += 1;
        }
        let mut r = json!({"ok": true, "presses": presses, "counted": counted, "seconds": round1(clock::since(t0).as_secs_f64()), "ended": ended});
        r["note"] = json!(match (&scolded, read) {
            (Some(said), _) => {
                r["page_says"] = json!(safety::short(said));
                r["wrong_words"] = json!(said_by);
                "the last of these presses was wrong: say so in the summary, also if the game is won in the end. Leave that word out, or mend the rule, and call it again at once if the rest are right"
            }
            (None, 0) => "none of these words or numbers was read on the screen: if things do come there, call it without press, words and numbers, and go by the sheet",
            _ => "read on the new picture what the page counted, and call it again at once with the same words or numbers if more is needed",
        });
        Ok(Next::Ok(r))
    }

    /// Short names in the window and the middle of each: what its controls
    /// say, or what can be read in the picture where it has none.
    fn named_things(&mut self, area: (f64, f64, f64, f64)) -> Result<Vec<(String, f64, f64)>> {
        let (x0, y0, w, h) = area;
        let inside = |x: f64, y: f64| x > x0 && y > y0 && x < x0 + w && y < y0 + h;
        let els = self.d.elements();
        let mut out: Vec<(String, f64, f64)> = els.iter().filter(|e| matches!(e.role.as_str(), "AXButton" | "AXImage" | "AXGroup" | "AXStaticText" | "AXGenericElement" | "unknown") && e.w.min(e.h) >= 12.0 && e.w * e.h < w * h / 12.0).filter_map(|e| {
            let n = if e.name.trim().is_empty() { &e.value } else { &e.name };
            let (x, y) = e.center();
            (!n.trim().is_empty() && n.chars().count() <= 24 && inside(x, y)).then(|| (n.trim().to_string(), x, y))
        }).collect();
        // A page that draws them itself has no controls for them.
        let canvas = els.iter().any(|e| matches!(e.role.as_str(), "AXImage" | "AXCanvas") && e.w * e.h > w * h / 8.0) || out.len() < 3;
        if canvas {
            let f = self.d.grab_region(x0, y0, w, h)?;
            let lines = self.d.picture_lines(&f, [0.0, 0.0, w, h]);
            out.extend(lines.into_iter().map(|(b, t)| (t.trim().to_string(), x0 + b[0] + b[2] / 2.0, y0 + b[1] + b[3] / 2.0)).filter(|l| l.0.chars().count() <= 24));
        }
        Ok(out)
    }

    /// What the page has just done after a press of this tool. A count that
    /// went up at its place: the press was a right one. None that did, and
    /// words that no right press ever brought: it was a wrong one, however
    /// the page puts it.
    fn hear_press(&mut self, tally: &mut Tally) -> Option<String> {
        let now = self.placed_texts();
        let counted = rose(&tally.placed, &now);
        let words: Vec<String> = now.iter().map(|t| t.1.clone()).collect();
        let said = self.hear_scold();
        if counted && said.is_none() {
            (tally.counted, tally.idle) = (tally.counted + 1, 0);
            self.hits += 1;
            tally.fine.extend(words.iter().filter(|w| !tally.fine.contains(w) && !self.scolds.contains(w)).cloned().collect::<Vec<_>>());
        } else if said.is_none() {
            tally.idle += 1;
            self.strays += usize::from(self.hits > 0);
        }
        tally.placed = now;
        if said.is_some() || counted || self.hits == 0 {
            return said;
        }
        let new = words.into_iter().find(|w| !tally.fine.contains(w) && tells(w))?;
        self.scolds.push(new.clone());
        Some(new)
    }

    /// The same for a press by hand on one of such things.
    pub(super) fn hear_hand(&mut self, moving: bool) -> Option<String> {
        if moving || self.tally.is_some() {
            clock::rest(Duration::from_millis(300));
        }
        let Some(mut tally) = self.tally.take() else { return self.hear_scold() };
        let said = self.hear_press(&mut tally);
        self.tally = Some(tally);
        said
    }

    /// Presses by hand go on after the tool has given up, and come to nothing
    /// too: said once.
    pub(super) fn hand_is_lost(&mut self) -> Option<Value> {
        if self.lost_told || self.tally.is_none() || !self.playing() || !self.astray() || self.strays + self.scolds.len() < ENOUGH + 2 {
            return None;
        }
        self.lost_told = true;
        Some(json!({"ok": false, "error": format!("not pressed: {} presses did not count or were wrong by now, the last ones by hand too. More would be wrong as well. Call done and say how it stands, and that so many did not count or were wrong", self.strays + self.scolds.len())}))
    }

    /// Whether too many presses came to nothing for those that counted.
    fn astray(&self) -> bool {
        let none = self.strays + self.scolds.len();
        none >= ENOUGH && none * 3 >= self.hits
    }

    /// The short texts of the window and where they stand.
    fn placed_texts(&mut self) -> Vec<((i32, i32), String)> {
        self.d.window_texts().into_iter().filter(|e| !safety::is_secure(&e.role) && e.role != "AXButton").flat_map(|e| [((e.x as i32, e.y as i32), e.name), ((e.x as i32, e.y as i32), e.value)]).filter(|t| !t.1.trim().is_empty() && t.1.chars().count() <= 120).collect()
    }

    /// What the page has just said of a wrong press, if it has.
    pub(super) fn hear_scold(&mut self) -> Option<String> {
        let now = self.short_texts();
        // The same words again are a new answer only if a count went down.
        let said = now.iter().find(|t| crate::again::scolds(t) && (!self.game_texts.contains(t) || crate::again::went_down(&self.game_texts, &now, t))).cloned();
        self.game_texts = now;
        self.scolds.extend(said.clone());
        said
    }

    /// The short texts of the window, for what a page says to a press.
    fn short_texts(&mut self) -> Vec<String> {
        self.d.window_texts().into_iter().filter(|e| !safety::is_secure(&e.role)).flat_map(|e| [e.name, e.value]).filter(|t| !t.trim().is_empty() && t.chars().count() <= 80).collect()
    }

    fn look_on(&mut self, area: (f64, f64, f64, f64)) -> Result<Next> {
        self.state(State::Thinking, "Watching what comes");
        let (t, mut looks) = (clock::now(), Vec::new());
        while clock::since(t).as_secs_f64() < WATCHED {
            if self.ctl.stopped() {
                return Ok(Next::End(Outcome::Stopped, "Stopped".into()));
            }
            let at = clock::now();
            looks.push(self.seen_in(area)?.0);
            clock::rest(Duration::from_millis(170).saturating_sub(clock::since(at)));
        }
        let Some(sight) = Sight::of(&looks).filter(|s| !s.kinds.is_empty()) else {
            return Ok(Next::Ok(json!({"ok": true, "kinds": [], "note": "nothing came or went in 3 seconds: look at the picture, start the round if it has not started, or press what stands there with click"})));
        };
        let kinds: Vec<Value> = sight.kinds.iter().enumerate().map(|(i, k)| json!({"number": i + 1, "width": k.size.0.round(), "height": k.size.1.round(), "times_seen": k.seen})).collect();
        self.sheet_next = Some(vision::encode_jpeg(&sight.sheet(), None, 1600, 85)?);
        self.sight = Some(sight);
        Ok(Next::Ok(json!({"ok": true, "kinds": kinds, "note": "the next picture is the sheet with these numbers, not the screen: don't click on it. Call catch_things with press = the numbers that the request wants pressed. What comes later and is not on it is shown to you before it is pressed. Things are all drawn at one scale, so a smaller one is smaller on the screen too. An empty place, a text or two things in one are kinds too: leave them out, and one you are not sure of as well, when a wrong press costs something"})))
    }

    fn press_as_they_come(&mut self, sight: &mut Sight, want: Vec<usize>, area: (f64, f64, f64, f64), a: &Value) -> Result<Next> {
        let secs = a["seconds"].as_f64().unwrap_or(20.0).clamp(1.0, 60.0);
        let most = a["most"].as_u64().filter(|n| *n > 0).unwrap_or(u64::MAX);
        self.state(State::Acting, "Pressing what comes");
        let title = self.d.window_title();
        let mut hands = game::Watch::new(&mut *self.d);
        let (t0, mut presses, mut takes) = (clock::now(), 0u64, 0.08);
        let mut player = Player::new(sight, want);
        let by_look = a["by"].is_null() && a["sign"].is_null();
        player = player.by(catcher::By::named(a["by"].as_str().unwrap_or("")));
        if let Some(has) = a["sign"].as_str().and_then(crate::reflex::parse_color) {
            player = player.with_sign(catcher::Sign { has, never: a["never_sign"].as_str().and_then(crate::reflex::parse_color) });
        }
        let (mut ended, mut strange) = ("time", 0);
        // What the page says to a press comes a moment after it.
        const ANSWERS: f64 = 0.35;
        self.game_texts = self.short_texts();
        let placed = self.placed_texts();
        // What an earlier round left standing may be a word against it.
        let known = self.tally.take().map(|t| t.fine);
        let mut tally = Tally { fine: known.unwrap_or_else(|| placed.iter().map(|t| t.1.clone()).collect()), placed, ..Tally::default() };
        let (mut asked_at, mut scolded): (Option<Instant>, Option<String>) = (None, None);
        // The kinds the page called wrong, numbered from 1.
        let mut wrong: Vec<usize> = Vec::new();
        while clock::since(t0).as_secs_f64() < secs {
            if self.ctl.stopped() {
                return Ok(Next::End(Outcome::Stopped, "Stopped".into()));
            }
            hands.look(&mut *self.d);
            if hands.state.get() != Hands::Off || self.ctl.has_said() {
                ended = "the user has the screen";
                break;
            }
            if asked_at.is_some_and(|t| clock::since(t).as_secs_f64() > ANSWERS) {
                asked_at = None;
                let said = self.hear_press(&mut tally);
                if self.hits > 0 && (tally.idle >= IDLE_PRESSES || self.astray()) {
                    ended = "the page did not count the last presses";
                    break;
                }
                if let Some(said) = said {
                    // Only one press was under way: it is known which kind it
                    // was. That one is left alone and the others go on.
                    let kind = player.last_kind.filter(|_| !crate::again::slipped(&said));
                    wrong.extend(kind.map(|k| k + 1));
                    scolded = Some(said);
                    let go_on = kind.is_some_and(|k| player.leave(k)) && by_look && wrong.len() < 3 && self.scolds.len() < ENOUGH;
                    if !go_on {
                        ended = "the page says that a press was wrong";
                        break;
                    }
                }
            }
            let round = clock::now();
            let (f, at) = self.seen_in(area)?;
            let t = at.saturating_duration_since(t0).as_secs_f64();
            strange = if player.elsewhere(&f) { strange + 1 } else { 0 };
            if strange >= 5 {
                ended = "the screen is another one now";
                break;
            }
            // The answer to one press is heard before the next is made.
            let waits = asked_at.is_some();
            if let Some((x, y)) = player.look(&f, t, clock::since(at).as_secs_f64() + takes, !waits) {
                let (x, y) = (x + area.0, y + area.1);
                // Nobody is asked before these presses: none goes to what
                // may cost or lose something, or leaves the page.
                if let Some(e) = self.d.element_at(x, y).filter(|e| e.role == "AXLink" || may_harm(&e.name) || crate::pay::costs(&e.name)) {
                    return Ok(Next::Failed(json!({"ok": false, "presses": presses, "error": format!("stopped: “{}” lies there, and this tool does not press such a thing. Use click for it", safety::short(&e.name))})));
                }
                self.go_on()?;
                let c = clock::now();
                self.d.click(x.round() as i32, y.round() as i32)?;
                takes = takes * 0.7 + clock::since(c).as_secs_f64().min(0.5) * 0.3;
                self.own_input_at = Some(Instant::now());
                hands.own_click(&mut *self.d);
                presses += 1;
                asked_at.get_or_insert_with(clock::now);
                if presses >= most {
                    ended = "all presses made";
                    break;
                }
            }
            if player.asks(t) {
                ended = "something new came";
                break;
            }
            if t - player.last_seen > QUIET {
                ended = "none of them came any more";
                break;
            }
            if self.d.window_title() != title {
                ended = "the page is another one now";
                break;
            }
            clock::rest(Duration::from_millis(40).saturating_sub(clock::since(round)));
        }
        if asked_at.is_some() {
            clock::rest(Duration::from_secs_f64(ANSWERS));
            if let Some(said) = self.hear_press(&mut tally) {
                wrong.extend(player.last_kind.filter(|_| !crate::again::slipped(&said)).map(|k| k + 1));
                scolded = Some(said);
            }
        }
        wrong.dedup();
        let counted = tally.counted;
        self.tally = Some(tally);
        if ended == "the page did not count the last presses" && scolded.is_none() {
            self.caught += presses as usize;
            self.uncounted += 1;
            self.sheet_next = Some(vision::encode_jpeg(&sight.sheet(), None, 1600, 85)?);
            return Ok(Next::Ok(json!({"ok": true, "presses": presses, "counted": counted, "seconds": round1(clock::since(t0).as_secs_f64()), "ended": ended, "note": "no count on the page went up after these last presses: they came too late or went to wrong ones. The next picture is the sheet again. Don't go on with the same numbers unless you are sure of each: find what really tells the wanted ones apart, a shape as well as a colour, and give only those"})));
        }
        self.caught += presses as usize;
        if let Some(said) = scolded {
            self.sheet_next = Some(vision::encode_jpeg(&sight.sheet(), None, 1600, 85)?);
            return Ok(Next::Ok(json!({"ok": true, "presses": presses, "seconds": round1(clock::since(t0).as_secs_f64()), "ended": ended, "page_says": safety::short(&said), "wrong_numbers": wrong, "note": "at least one of these presses was wrong: say so in the summary, also if the game is won in the end. The wrong_numbers are those that the page called wrong: leave them out from now on, and every other number that shares with them the trait that decides. Don't go on with the same numbers and the same by. The next picture is the sheet again, all things at one scale: find which trait really tells the wanted ones from the others, then call catch_things with that"})));
        }
        let new = player.new_kinds;
        if new > 0 {
            self.sheet_next = Some(vision::encode_jpeg(&sight.sheet(), None, 1600, 85)?);
            let numbers: Vec<usize> = (sight.kinds.len() - new + 1..=sight.kinds.len()).collect();
            return Ok(Next::Ok(json!({"ok": true, "presses": presses, "seconds": round1(clock::since(t0).as_secs_f64()), "ended": ended, "new_numbers": numbers, "note": "nothing of the new kind was pressed. The next picture is the sheet again, with it at the end: call catch_things at once with all the numbers to press, the new one too if the request wants it pressed"})));
        }
        Ok(Next::Ok(json!({"ok": true, "presses": presses, "seconds": round1(clock::since(t0).as_secs_f64()), "ended": ended, "note": "a press is not yet a hit: read on the new picture what the page counted, and call it again if more is needed. Say that nothing wrong was pressed only if the page shows it"})))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_wanted_by_a_rule() {
        for (rule, yes, no) in [("even", 12, 13), ("odd numbers", 7, 8), ("prime", 97, 91), ("multiple of 3", 27, 28), ("above 50", 51, 50), ("below 50", 49, 50), ("at least 50", 50, 49), ("10 to 20", 20, 21)] {
            let r = Rule::of(rule).unwrap();
            assert!(r.holds(yes) && !r.holds(no), "{rule}");
        }
        assert!(!Rule::Prime.holds(1) && Rule::of("nice ones").is_none() && Rule::of("not 10 to 20").is_none());
    }

    #[test]
    fn a_count_is_known_by_its_place_and_a_message_by_its_words() {
        let t = |x: i32, s: &str| ((x, 40), s.to_string());
        for (old, new, up) in [(t(9, "3 of 9"), t(9, "4 of 9"), true), (t(9, "9"), t(5, "10"), true), (t(9, "4"), t(9, "3"), false), (t(9, "0:31"), t(9, "0:32"), false), (t(9, "7"), t(90, "8"), false), (t(9, "Lamp 1"), t(9, "Kettle 2"), false)] {
            assert_eq!(rose(&[old.clone()], &[new.clone()]), up, "{old:?} {new:?}");
        }
        for s in ["Crowd rush! The belt is flooded.", "The belt is flooded with others for 6 seconds", "Ôi, khói che hết màn hình"] {
            assert!(tells(s), "{s}");
        }
        for s in ["Lamp", "Gold star", "3 of 9", "That one got away", "0:31 left", "Level 2 of 3, go on"] {
            assert!(!tells(s), "{s}");
        }
    }
}
