//! Somebody is to be asked who has an open request already, sent before and
//! often about something else. Pages refuse a second one, and planners took
//! the old one for the user's: they reported "already requested" and stopped
//! with time left, though the old request could be sent again with a message.
use super::*;

/// What to do then. Told with the refusal, or once at a "done" that gives an
/// older request as the reason for sending nothing.
const HOW: &str = "An older open request is not the one the user asks for, unless it was sent for this very matter. Open that request itself (its row, its menu or its details), see what it is about, and look for a way to send it again (send again, resend, remind, notify again). Also when it is about something else: such a button often opens a place for a message first, so click it, write there what the user wants now, and send that once. If it takes no message, leave it. Do not withdraw or cancel the older request, and do not ask somebody else than the user named. If the user named a duty or a role and you do not know yet who holds it now, look that up first and take the request to that person, not one to a group with a similar name. Only when there is no such way, say plainly that nothing new was sent and why";

/// What to use a wait for: said after "If", with a wait that brought no answer.
pub(super) const AHEAD: &str = "the request says what to do after a no or no answer and you have not looked up what that needs, look it up first, without sending or booking anything. Somebody named by a duty or a role (whoever is on shift now, the manager of a team) is a person: find the name, for that person is to be asked, not a group or a list with a similar name";

/// Whether a text says that somebody has been asked before, or has an open
/// request: a sentence with both an "already" and a word for a request.
pub(super) fn older(text: &str) -> bool {
    const BEFORE: [&str; 15] = ["another", "different", "đang có", "yêu cầu khác", "chờ khác", "vẫn còn", "already", "still open", "existing", "đã có", "có sẵn", "sẵn một", "từ trước", "trước đó", "đã được"];
    const REQUEST: [&str; 16] = ["request", "been asked", "invit", "pending", "is waiting", "as waiting", "notified", "paged", "contacted", "reminder", "yêu cầu", "lời mời", "đang chờ", "được mời", "được nhờ", "được hỏi"];
    crate::again::sentences(&text.replace('’', "'")).iter().any(|s| {
        let s = s.to_lowercase();
        BEFORE.iter().any(|w| s.contains(w)) && REQUEST.iter().any(|w| s.contains(w))
    })
}

/// Whether the user said what to do in case of something: "if they say no".
fn in_case(task: &str) -> bool {
    task.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "if" | "unless" | "otherwise" | "nếu" | "neu"))
}

/// Whether a request names how many there should be in all: "100 shares
/// total", "a total of 40", "tổng cộng 40 cái". Not a sum of money.
fn names_a_total(task: &str) -> bool {
    let low = task.to_lowercase().replace("tổng cộng", "total").replace("cả thảy", "total").replace("in all", "total");
    let words: Vec<&str> = low.split_whitespace().collect();
    let number = |w: &str| w.contains(|c: char| c.is_ascii_digit());
    let count = |w: &&str| w.starts_with(|c: char| c.is_ascii_digit()) && !w.contains(['$', '€', '£', '₫', ':', '%']) && !w.ends_with(['k', 'đ']);
    words.iter().enumerate().any(|(i, w)| {
        matches!(w.trim_matches(|c: char| !c.is_alphanumeric()), "total" | "altogether")
            && words[i + 1..].iter().take(2).chain(words[i.saturating_sub(3)..i].iter().rev()).find(|w| number(w)).is_some_and(|w| count(&w))
    })
}

/// A tab or link that lists what is open.
fn of_open_ones(name: &str) -> bool {
    let low = name.to_lowercase();
    ["orders", "requests", "activity", "pending", "history", "open (", "working", "bookings", "reservations", "basket", "cart", "lịch sử", "đơn đã", "đơn hàng", "yêu cầu đã", "đang chờ", "hoạt động", "giỏ"].iter().any(|w| low.contains(w))
}

/// The name of a control that ends in a count, without it: "Inbox (3)".
fn uncounted(name: &str) -> Option<&str> {
    let (base, n) = name.trim().strip_suffix(')')?.rsplit_once('(')?;
    (!base.trim().is_empty() && !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())).then(|| base.trim())
}

impl Run<'_> {
    /// The button at a place whose count went on since it was read: "Cart (2)"
    /// for "Cart (1)". Not where another has the same name but for the number,
    /// nor where the number is part of what would be sent, bought or deleted.
    pub(super) fn counted_on(&mut self, label: &str, (x, y): (f64, f64)) -> Option<Element> {
        let base = uncounted(label).filter(|b| !may_harm(b) && !may_harm(label))?;
        let alike = |e: &Element| uncounted(&e.name) == Some(base);
        if self.rows.iter().filter(|e| alike(e)).count() > 1 {
            return None;
        }
        let shown = self.d.window_elements();
        let mut now = shown.iter().filter(|e| alike(e));
        let one = now.next().filter(|e| matches!(e.role.as_str(), "AXButton" | "AXLink" | "AXRadioButton" | "AXTab") && crate::target::gap(e, (x, y)) <= 0.0)?;
        now.next().is_none().then(|| one.clone())
    }

    /// What a wait is for: its own reason when that names a limit, else the
    /// limit of the wait before it, else the one of the request.
    pub(super) fn limit_waited_for(&self, why: &str, els: &[Element]) -> String {
        let limit = |w: &str| super::work::awaits_a_limit(&super::work::without_names(w, els));
        if limit(why) || self.limit_met {
            return why.into();
        }
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        [Some(self.limit_why.clone()), super::work::limit_of_request(task, els)].into_iter().flatten().find(|w| limit(w)).unwrap_or_else(|| why.into())
    }

    /// The first long wait of a task with an "if" is put off once: told after
    /// it, planners looked the next step up only when the no had come, and the
    /// time for it was gone.
    pub(super) fn before_waiting(&mut self, limit: Duration, why: &str) -> Option<Next> {
        if limit >= Duration::from_secs(3)
            && let Some(first) = self.total_first("waited")
        {
            return Some(Next::Ok(first));
        }
        if self.put_off || self.game || limit < Duration::from_secs(10) {
            return None;
        }
        let els = self.d.elements();
        let to_a_limit = super::work::awaits_a_limit(&super::work::without_names(&self.limit_waited_for(why, &els), &els));
        if !(in_case(&self.cfg.task) || to_a_limit) {
            return None;
        }
        if self.work_runs(&els).is_some() {
            return None;
        }
        self.put_off = true;
        // A price or a count that must get past a limit gives little time
        // once it has: what follows is made ready before.
        if to_a_limit {
            return Some(Next::Ok(json!({"ok": true, "appeared": false, "waited_seconds": 0, "note": "not waited yet, to use the time: make ready now what the request does once that number comes. Open the form for it and fill in all that the user named, also tabs, lists and boxes, but do not press the button that sends, orders, saves or confirms it. Then call wait again with the same reason. When the number has come, look that it still holds, and press on from there. If the number cannot be seen while that form is open, or there is nothing to fill in, go back and wait again at once"})));
        }
        Some(Next::Ok(json!({"ok": true, "appeared": false, "waited_seconds": 0, "note": format!("not waited yet, to use the time: if {AHEAD}. Then come back here and wait. If there is nothing to look up, wait again at once")})))
    }

    /// "100 in total": what is on its way already counts too, and it stands on
    /// a page of its own. Held back once, unless such a place was opened. Told
    /// in the instructions only, planners bought the whole number on top.
    pub(super) fn total_first(&mut self, what: &str) -> Option<Value> {
        if self.total_told || self.game || !names_a_total(if self.cfg.spoken { &self.heard } else { &self.cfg.task }) {
            return None;
        }
        self.total_told = true;
        if self.pressed_names.iter().any(|n| of_open_ones(n)) {
            return None;
        }
        let note = format!("not {what} yet: the request names how many there should be in total, and you have not looked at what is asked for or ordered already and still on its way. Open the place that lists that now (a tab or link such as Orders, Activity, Pending, History), then come back and take only what is missing, or cancel what is too many. If there is no such place, or you have seen it, do this again at once");
        Some(if what == "waited" { json!({"ok": true, "appeared": false, "waited_seconds": 0, "note": note}) } else { json!({"ok": false, "error": note}) })
    }

    /// Whether the request is to play something.
    pub(super) fn asks_to_play(&self) -> bool {
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        task.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "play" | "game" | "chơi"))
    }

    /// Told once, with the first key of a game that is played by hand: which
    /// games have a tool of their own. In the description of `game_mode` these
    /// words also changed how ordinary forms were filled in.
    pub(super) fn plays_better(&mut self, combo: &str) -> Option<&'static str> {
        let key = combo.trim().to_lowercase();
        if self.game_told || self.game || !self.asks_to_play() || self.choice == crate::game::Choice::Off || !matches!(key.as_str(), "left" | "right" | "up" | "down" | "space" | "a" | "d" | "w" | "s") {
            return None;
        }
        self.game_told = true;
        Some("if this is a launcher turned with keys that shoots coloured balls, pieces that fall into a well, or a worm that never stops, call game_mode with on=true now: it brings a tool that plays that game by itself, far better than single keys. For a game that waits for each move, go on as you are")
    }

    /// `AHEAD`, for a wait long enough that it could have been used for it.
    /// Three times in a task: by then it was heard.
    pub(super) fn look_ahead(&mut self, limit: Duration) -> Option<&'static str> {
        (limit >= Duration::from_secs(10) && self.ahead_told < 3 && !self.asks_to_play()).then(|| {
            self.ahead_told += 1;
            AHEAD
        })
    }

    /// What to add to a refusal that names an older request.
    pub(super) fn refused_for_older(words: &str) -> String {
        if older(words) { format!(". {HOW}") } else { String::new() }
    }

    /// The same button pressed right after such a refusal: the page refuses
    /// again, or it goes to somebody the user never named. Held back once.
    pub(super) fn somebody_else(&mut self, label: &str) -> Option<Value> {
        self.older_button.take_if(|b| b.trim().eq_ignore_ascii_case(label.trim()))?;
        Some(json!({"ok": false, "error": format!("not pressed, so nothing was sent: this button was just refused because of an older request. Pressed again for the same person it is refused again, and for somebody else it asks a person the user did not choose. {HOW}. Press it again only if the user's own words allow this person too, or if the older request is gone.")}))
    }

    /// "Done" with nothing sent, because of an older request: once.
    pub(super) fn asked_before(&mut self, summary: &str, entry: &mut Value) -> Option<Next> {
        if self.taken || self.older_told || !older(summary) {
            return None;
        }
        self.older_told = true;
        self.requirements_checked = true;
        entry["older_request"] = json!(true);
        Some(Next::Failed(json!({"ok": false, "error": format!("not finished yet: your summary gives a request that was there already as the reason, or as the result. {HOW}. If you did send what the user asked for, or that request is for this very matter, call done again at once.")})))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_number_in_all_is_a_total_and_a_sum_of_money_is_none() {
        for t in ["I want 100 shares total from this", "Get Hall B to 40 chairs in total.", "a total of 12 rooms", "I want 40 in total for Hall B", "Đặt tổng cộng 40 ghế"] {
            assert!(super::names_a_total(t), "{t}");
        }
        for t in ["Request 40 more chairs", "keep the total under $50", "tell me the total", "book 2 seats, $90 total", "Mua 3 vé, tổng cộng 90k"] {
            assert!(!super::names_a_total(t), "{t}");
        }
    }
}
