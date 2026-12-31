//! Work that a press started and that takes its time: captions made, a file
//! exported, a page loading. Its result is what was not on the screen before
//! the press; a heading that stood there all along says nothing of it.
use super::*;

/// How long new words must stand still to be the result.
const STILL: Duration = Duration::from_millis(1500);
/// How long a wait lasts at most when nothing says that work runs.
const SILENT: Duration = Duration::from_secs(15);

/// The texts on the screen, as they read.
fn texts(els: &[Element]) -> Vec<String> {
    let mut t: Vec<String> = els.iter().filter(|e| !safety::is_secure(&e.role)).flat_map(|e| [e.name.trim(), e.value.trim()]).filter(|t| !t.is_empty() && t.chars().count() <= 400).map(str::to_string).collect();
    t.sort_unstable();
    t.dedup();
    t
}

/// Words that say that something still runs.
fn runs(t: &str) -> bool {
    if t.chars().count() > 80 {
        return false;
    }
    let t = format!(" {} ", t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    ["loading", "generating", "processing", "exporting", "rendering", "uploading", "downloading", "analyzing", "analysing", "recognizing", "transcribing", "converting", "importing", "please wait", "in progress", "đang tải", "đang tạo", "đang xử lý", "đang xuất", "đang nhận dạng", "đang chuyển", "đang phân tích", "vui lòng chờ", "vui lòng đợi"].iter().any(|w| t.contains(&format!(" {w} ")))
        && ![" loading dock ", " done ", " complete ", " completed ", " finished ", " failed ", " xong ", " settings "].iter().any(|w| t.contains(w))
}

/// "12:04", "00:00:29:18": a clock is no result.
fn clock(t: &str) -> bool {
    t.contains(':') && t.chars().all(|c| c.is_ascii_digit() || matches!(c, ':' | '.' | '/' | ' ' | '-'))
}

/// How long a number stands still that is no clock.
const STAYS: Duration = Duration::from_millis(1600);

/// The numbers on the page when a wait began, and what they turned into.
pub(super) struct Numbers {
    before: Vec<(f64, f64, String)>,
    since: Vec<((String, String), Instant)>,
}

/// How long other words than the awaited ones must stand still to end a wait.
const SETTLED: Duration = Duration::from_millis(if cfg!(test) { 1200 } else { 3000 });
/// How often they end the wait for the same words.
const EARLY: usize = 2;

/// What stood on the screen as a wait began, and what came since.
pub(super) struct Others {
    before: Vec<(f64, f64, String)>,
    since: Vec<(String, Instant)>,
    /// The page's yes or no to the last press, and since when.
    verdict: Option<(String, Instant)>,
}

/// The plain texts with their places: no links, buttons or fields.
fn places(els: &[Element]) -> Vec<(f64, f64, String)> {
    els.iter()
        .filter(|e| matches!(e.role.as_str(), "AXStaticText" | "AXHeading" | "AXCell"))
        .map(|e| (e.x, e.center().1, if e.name.trim().is_empty() { e.value.trim() } else { e.name.trim() }.to_string()))
        .filter(|(_, _, t)| t.chars().any(char::is_alphabetic))
        .collect()
}

fn word_list(t: &str) -> Vec<&str> {
    t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect()
}

/// Whether a line of the screen speaks of what the request is about: it names
/// somebody or something the request names, or shares two longer words.
fn about(line: &str, task: &str, want: &str) -> bool {
    let has: Vec<String> = word_list(line).iter().map(|w| w.to_lowercase()).collect();
    let mut points = 0;
    let mut met: Vec<String> = Vec::new();
    for s in crate::again::sentences(task) {
        for (i, w) in word_list(s).into_iter().enumerate() {
            let low = w.to_lowercase();
            let name = i > 0 && w.chars().count() > 1 && w.chars().next().is_some_and(char::is_uppercase);
            let long = w.chars().count() >= 4 && !["with", "that", "this", "from", "have", "then", "when", "will", "them", "they", "what", "wait", "tell", "nếu", "được", "không"].contains(&low.as_str());
            if (name || long) && has.contains(&low) && !met.contains(&low) {
                points += if name { 2 } else { 1 };
                met.push(low);
            }
        }
    }
    points >= 2 || word_list(want).iter().any(|w| w.chars().count() >= 4 && has.contains(&w.to_lowercase()))
}

impl Run<'_> {
    /// New words that may be the answer a wait is for, though not in the words
    /// it was given: they came since it began, stand still, and nothing says
    /// that work still runs. They stand in a line about the request, or are a
    /// new line of their own (a message, a row, a notice) on a page at rest.
    /// `None`: go on waiting.
    pub(super) fn other_words(&mut self, seen: &mut Option<Others>, want: &str, els: &[Element]) -> Option<Vec<String>> {
        let now = places(els);
        let Some(o) = seen else {
            *seen = Some(Others { before: now, since: Vec::new(), verdict: None });
            return None;
        };
        let times = |own: bool, early: &[(String, bool)]| early.iter().filter(|(w, line)| if own { !line } else { w == want }).count();
        if times(false, &self.early_ends) >= EARLY {
            return None;
        }
        // What it says of the last press counts wherever it stands, also when
        // it came just before the wait: nobody was told of it.
        let says = self.news_of_press();
        o.verdict = says.map(|w| o.verdict.take().filter(|(v, _)| *v == w).unwrap_or((w, Instant::now())));
        if let Some((w, _)) = o.verdict.as_ref().filter(|(_, at)| at.elapsed() >= SETTLED) {
            let w = w.clone();
            self.early_ends.push((want.into(), true));
            return Some(vec![w]);
        }
        let new: Vec<&(f64, f64, String)> = now.iter().filter(|(_, _, t)| !o.before.iter().any(|(_, _, b)| without_digits(b) == without_digits(t))).collect();
        o.since.retain(|(t, _)| new.iter().any(|n| n.2 == *t));
        for n in &new {
            if !o.since.iter().any(|(t, _)| *t == n.2) {
                o.since.push((n.2.clone(), Instant::now()));
            }
        }
        let busy = |t: &str| runs(t) || crate::again::busy(t) || crate::again::waits_for_someone(t);
        if new.is_empty() || now.iter().any(|(_, _, t)| runs(t)) || new.iter().any(|n| busy(&n.2)) {
            return None;
        }
        let settled = |t: &str| o.since.iter().any(|(s, at)| s == t && at.elapsed() >= SETTLED);
        let task = if self.cfg.spoken { &self.heard } else { &self.cfg.task };
        let line = |n: &(f64, f64, String)| now.iter().filter(|m| (m.1 - n.1).abs() <= 9.0).map(|m| m.2.as_str()).collect::<Vec<_>>().join(" ");
        let told = |v: Vec<&&(f64, f64, String)>| v.iter().take(4).map(|n| crate::notebook::line(&n.2, 120)).collect::<Vec<_>>();
        let near: Vec<_> = new.iter().filter(|n| settled(&n.2) && about(&line(n), task, want)).collect();
        if !near.is_empty() {
            let r = told(near);
            self.early_ends.push((want.into(), true));
            return Some(r);
        }
        // Another text at the place of one that went is no new line. Lines
        // that have nothing to do with the request end a wait once in all.
        let gone = |n: &(f64, f64, String)| o.before.iter().any(|b| (b.0 - n.0).abs() < 6.0 && (b.1 - n.1).abs() < 6.0 && !now.iter().any(|m| m.2 == b.2));
        let rows: Vec<_> = new.iter().filter(|n| !gone(n)).collect();
        if rows.is_empty() || times(true, &self.early_ends) >= 1 || !new.iter().all(|n| settled(&n.2)) {
            return None;
        }
        let r = told(rows);
        self.early_ends.push((want.into(), false));
        Some(r)
    }

    /// Remembers what showed as a press was made.
    pub(super) fn note_press(&mut self, call: &FnCall, a: &Value) {
        let presses = match call.name.as_str() {
            "click" => a["for_typing"] != json!(true),
            "menu" => true,
            "key" => ["return", "enter"].iter().any(|k| a["combo"].as_str().unwrap_or("").to_lowercase().contains(k)),
            _ => false,
        };
        if presses && self.cfg.mode == Mode::Act && !self.game {
            self.at_press = Some(texts(&self.cached));
        }
    }

    /// Whether these words showed before the last press.
    pub(super) fn stood_before(&self, want: &str) -> bool {
        self.at_press.as_ref().is_some_and(|b| b.iter().any(|t| match_score(want, t) > 0 || holds(t, want)))
    }

    /// The words of work that began with the last press and still runs.
    pub(super) fn work_runs(&self, els: &[Element]) -> Option<String> {
        let before = self.at_press.as_ref()?;
        texts(els).into_iter().find(|t| runs(t) && !before.iter().any(|b| without_digits(b) == without_digits(t)))
    }

    /// Waits for the result of the last press: words that were not there
    /// before it, that stand still, and with nothing left that says it still
    /// runs. None: stopped.
    pub(super) fn wait_for_result(&mut self, limit: Duration) -> Option<(Vec<String>, f64)> {
        let before = self.at_press.clone().unwrap_or_default();
        let t = Instant::now();
        let mut since: Vec<(String, Instant)> = Vec::new();
        let mut busy_seen = false;
        loop {
            if self.ctl.stopped() {
                return None;
            }
            let els = self.d.elements();
            self.running.look(Instant::now(), &els);
            let busy = self.work_runs(&els).is_some();
            let now: Vec<String> = texts(&els).into_iter().filter(|x| !before.contains(x) && !clock(x) && !runs(x)).collect();
            since.retain(|(x, _)| now.contains(x));
            for x in now {
                if !since.iter().any(|(s, _)| *s == x) {
                    since.push((x, Instant::now()));
                }
            }
            let news: Vec<String> = since.iter().filter(|(_, at)| at.elapsed() >= STILL).map(|(x, _)| crate::notebook::line(x, 120)).take(8).collect();
            busy_seen |= busy;
            // Nothing new and nothing that runs: no use in waiting longer.
            let idle = !busy_seen && since.is_empty() && t.elapsed() >= SILENT;
            let over = t.elapsed() >= limit || idle || self.ctl.has_said();
            if over || !busy && !news.is_empty() {
                self.cached = els;
                return Some((if busy { Vec::new() } else { news }, t.elapsed().as_secs_f64()));
            }
            std::thread::sleep(Duration::from_millis(300).min(limit.saturating_sub(t.elapsed())));
        }
    }

    /// Before an answer is taken: work begun by the last press still runs, or
    /// ran at the last look and has ended since. Said once.
    pub(super) fn not_ended(&mut self, entry: &mut Value) -> Option<String> {
        if self.work_told {
            return None;
        }
        let (then, els) = (self.work_runs(&self.cached), self.d.elements());
        let now = self.work_runs(&els);
        let what = now.clone().or(then)?;
        self.work_told = true;
        entry["work_runs"] = json!(what);
        Some(match now {
            Some(_) => format!("not finished yet: what your last press started still runs (it reads: {what}). Call wait with seconds until it has ended, look at its result, then call done. Until then nothing can be said to be missing or not to exist."),
            None => format!("not finished yet: what your last press started had not ended when you last looked (it read: {what}), and it has now. Look at its result in the new screenshot, then call done."),
        })
    }
}

/// A wait for a number ("101") that was guessed: one on the page changed
/// to another and stays so. A clock or a countdown never stays.
pub(super) fn other_number(seen: &mut Option<Numbers>, want: &str, els: &[Element]) -> Option<(String, String)> {
    if !want.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let now: Vec<_> = els
        .iter()
        .filter(|e| matches!(e.role.as_str(), "AXStaticText" | "AXHeading" | "AXCell"))
        .map(|e| (e.x, e.center().1, if e.name.trim().is_empty() { e.value.trim() } else { e.name.trim() }.to_string()))
        .filter(|(_, _, t)| t.contains(|c: char| c.is_ascii_digit()) && !t.contains(':'))
        .collect();
    let Some(n) = seen else {
        *seen = Some(Numbers { before: now, since: Vec::new() });
        return None;
    };
    let same_place = |a: &(f64, f64, String), b: &(f64, f64, String)| (a.0 - b.0).abs() < 8.0 && (a.1 - b.1).abs() < 4.0;
    let turned: Vec<(String, String)> = now
        .iter()
        .filter_map(|t| n.before.iter().find(|b| same_place(b, t) && b.2 != t.2 && without_digits(&b.2) == without_digits(&t.2)).map(|b| (b.2.clone(), t.2.clone())))
        .collect();
    // A board of prices moves all the time.
    if turned.len() > 3 {
        return None;
    }
    n.since.retain(|(t, _)| turned.contains(t));
    for t in &turned {
        if !n.since.iter().any(|(s, _)| s == t) {
            n.since.push((t.clone(), Instant::now()));
        }
    }
    n.since.iter().find(|(_, at)| at.elapsed() >= STAYS).map(|(t, _)| t.clone())
}

fn without_digits(t: &str) -> String {
    t.chars().filter(|c| !c.is_ascii_digit()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_running_work_are_known_and_others_are_not() {
        for t in ["Generating 10%", "Loading…", "Đang tạo phụ đề", "Please wait"] {
            assert!(runs(t), "{t}");
        }
        for t in ["Captions", "Export complete", "Loading dock", "Processing settings", "Download", "Generate"] {
            assert!(!runs(t), "{t}");
        }
        assert!(clock("00:00:29:18") && !clock("4:3 crop"));
    }
}
