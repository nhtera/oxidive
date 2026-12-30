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

impl Run<'_> {
    /// The first long wait of a task with an "if" is put off once: told after
    /// it, planners looked the next step up only when the no had come, and the
    /// time for it was gone.
    pub(super) fn before_waiting(&mut self, limit: Duration) -> Option<Next> {
        if self.put_off || self.game || limit < Duration::from_secs(10) || !in_case(&self.cfg.task) {
            return None;
        }
        let els = self.d.elements();
        if self.work_runs(&els).is_some() {
            return None;
        }
        self.put_off = true;
        Some(Next::Ok(json!({"ok": true, "waited_seconds": 0, "note": format!("not waited yet, to use the time: if {AHEAD}. Then come back here and wait. If there is nothing to look up, wait again at once")})))
    }

    /// `AHEAD`, for a wait long enough that it could have been used for it.
    /// Three times in a task: by then it was heard.
    pub(super) fn look_ahead(&mut self, limit: Duration) -> Option<&'static str> {
        (limit >= Duration::from_secs(10) && self.ahead_told < 3).then(|| {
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
