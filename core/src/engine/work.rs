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

/// The numbers in a text: "1,234.50" and "27,40" as they are read.
fn numbers_in(t: &str) -> Vec<f64> {
    t.split(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',')))
        .map(|n| n.trim_matches(['.', ',']))
        .filter(|n| !n.is_empty())
        .filter_map(|n| match n.rsplit_once(',') {
            Some((a, b)) if b.len() != 3 && !b.contains('.') => format!("{}.{b}", a.replace(['.', ','], "")).parse().ok(),
            _ => n.replace(',', "").parse().ok(),
        })
        .collect()
}

/// The numbers a reason names, one named twice ("below 40 (now 40)") once.
fn limits_in(t: &str) -> Vec<f64> {
    let mut v = numbers_in(t);
    v.dedup();
    v
}

/// Whether the limit itself is not enough: "below 40", and not "40 or less".
fn is_strict(why: &str) -> bool {
    const PAST: [&str; 17] = ["below", "under", "above", "over", "exceed", "exceeds", "past", "less", "fewer", "more", "lower", "higher", "dưới", "trên", "vượt", "quá", "hơn"];
    const AT: [&str; 14] = ["or", "least", "most", "reach", "reaches", "reached", "hit", "hits", "equal", "equals", "đạt", "chạm", "hoặc", "không"];
    let low = why.to_lowercase();
    let has = |words: &[&str]| low.split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w));
    !has(&AT) && !low.contains(['=', '≤', '≥']) && (has(&PAST) || low.contains(['<', '>']))
}

/// "27.4" and "above 27.40" name one number.
pub(super) fn same_number(a: &str, b: &str) -> bool {
    matches!((&limits_in(a)[..], &limits_in(b)[..]), ([a], [b]) if a == b)
}

/// A wait for a number ("27.40") that a price or a count only passes: one that
/// stood on one side of it at the planner's look and is on the other side, or
/// at it, now; or one that left it, for "above 12" is not 12. The planner is
/// told, nothing is done about it.
pub(super) fn passed(want: &str, before: &[Element], now: &[Element]) -> Option<(String, String)> {
    let [aim] = limits_in(want)[..] else { return None };
    let beyond = is_strict(want);
    if has_a_time(want) {
        return None;
    }
    let text = |e: &Element| if e.name.trim().is_empty() { e.value.trim().to_string() } else { e.name.trim().to_string() };
    let shown = |e: &&Element| matches!(e.role.as_str(), "AXStaticText" | "AXHeading" | "AXCell") && !text(e).contains(':');
    let same_place = |a: &Element, b: &Element| (a.center().1 - b.center().1).abs() < 4.0 && ((a.x - b.x).abs() < 8.0 || (a.x + a.w - b.x - b.w).abs() < 8.0);
    now.iter().filter(shown).find_map(|n| {
        let is = text(n);
        let new = numbers_in(&is);
        if new.is_empty() {
            return None;
        }
        before.iter().filter(shown).filter(|b| same_place(b, n)).find_map(|b| {
            let was = text(b);
            let old = numbers_in(&was);
            let over = old.len() == new.len() && old.iter().zip(&new).any(|(o, n)| if beyond { o <= &aim && n > &aim || o >= &aim && n < &aim } else { o < &aim && n >= &aim || o > &aim && n <= &aim || o == &aim && n != &aim });
            over.then(|| (was, is.clone()))
        })
    })
}

/// Whether a text has a time of day or a clock in it: "18:30", not "Note: 18".
fn has_a_time(t: &str) -> bool {
    t.as_bytes().windows(3).any(|w| w[1] == b':' && w[0].is_ascii_digit() && w[2].is_ascii_digit())
}

/// What is said of a number that gets past a limit.
const LIMIT_WORDS: [&str; 35] = [
    "below", "under", "above", "over", "reach", "reaches", "reached", "least", "most", "exceed", "exceeds", "drop", "drops", "fall", "falls", "rise", "rises", "hit", "hits", "less", "fewer", "more", "lower", "higher", "past", "climb", "climbs",
    "dưới", "trên", "đạt", "vượt", "giảm", "tăng", "quá", "chạm",
];

/// Whether a wait is for a number to get past a limit: "OAKM below 41.00".
/// Small moves of it are not what it waits for.
pub(super) fn awaits_a_limit(why: &str) -> bool {
    let low = why.to_lowercase();
    !has_a_time(why) && limits_in(why).len() == 1 && (low.contains(['<', '>', '≤', '≥']) || low.split(|c: char| !c.is_alphanumeric()).any(|w| LIMIT_WORDS.contains(&w)))
}

/// The one limit a request waits for: "Once OAKM is trading below 41.00, buy
/// 60 shares". None when it names no limit, or more than one.
pub(super) fn limit_of_request(task: &str, els: &[Element]) -> Option<String> {
    const WHEN: [&str; 9] = ["once", "when", "until", "soon", "whenever", "wait", "khi", "chờ", "đợi"];
    let waits = |c: &str| c.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| WHEN.contains(&w));
    let mut limits = task.split(", ").flat_map(|c| c.split(". ")).flat_map(|c| c.split(['\n', ';'])).flat_map(|c| c.split(": ")).map(str::trim).filter(|c| waits(c) && awaits_a_limit(&without_names(c, els)));
    match (limits.next(), limits.next()) {
        (Some(one), None) => Some(one.to_string()),
        _ => None,
    }
}

/// The reason of a wait without the names on the page that have a number of
/// their own: "Line 3 above 12" speaks of one number, not two.
pub(super) fn without_names(why: &str, els: &[Element]) -> String {
    let mut left = why.to_string();
    let mut names: Vec<&str> = els.iter().map(|e| if e.name.trim().is_empty() { e.value.trim() } else { e.name.trim() }).filter(|t| t.contains(char::is_alphabetic) && t.contains(|c: char| c.is_ascii_digit())).collect();
    names.sort_unstable_by_key(|t| std::cmp::Reverse(t.len()));
    for name in &names {
        while let Some(at) = left.to_ascii_lowercase().find(&name.to_ascii_lowercase()) {
            let end = at + name.len();
            if left[..at].ends_with(char::is_alphanumeric) || left[end..].starts_with(char::is_alphanumeric) {
                break;
            }
            left.replace_range(at..end, " ");
        }
    }
    // The same name in the user's own language: "lò 2" for "Oven 2". Only its
    // number tells, where another one is left to wait for.
    const NO_NAME: [&str; 20] = ["at", "is", "to", "than", "of", "by", "about", "only", "now", "from", "còn", "là", "ở", "tới", "đến", "xuống", "lên", "bằng", "khoảng", "mức"];
    let number = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let own: Vec<String> = names.iter().filter_map(|n| n.rsplit_once(' ')).map(|(_, n)| n.to_string()).filter(|n| n.chars().all(|c| c.is_ascii_digit())).collect();
    let words: Vec<String> = left.split_whitespace().map(String::from).collect();
    let named = |i: usize| {
        let before = words[i - 1].to_lowercase();
        own.contains(&number(&words[i])) && before.chars().all(char::is_alphabetic) && !LIMIT_WORDS.contains(&before.as_str()) && !NO_NAME.contains(&before.as_str())
    };
    let kept: Vec<&str> = words.iter().enumerate().filter(|(i, _)| *i == 0 || !named(*i)).map(|(_, w)| w.as_str()).collect();
    if kept.len() < words.len() && !limits_in(&kept.join(" ")).is_empty() { kept.join(" ") } else { left }
}

/// The numbers a wait speaks of, by the words of its reason: "NORD bid above
/// 27.40" is the one in the row NORD under the heading Bid, or all of that row
/// when no heading is named. None when the page does not say it clearly.
pub(super) fn named_numbers(why: &str, els: &[Element]) -> Option<[f64; 4]> {
    let low = format!(" {} ", why.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let text = |e: &Element| if e.name.trim().is_empty() { e.value.trim().to_lowercase() } else { e.name.trim().to_lowercase() };
    let read = |e: &&Element| matches!(e.role.as_str(), "AXStaticText" | "AXHeading" | "AXCell") && e.w > 0.0 && e.h > 0.0;
    let digits = |t: &str| t.contains(|c: char| c.is_ascii_digit());
    let names = |t: &str| t.chars().count() > 1 && t.contains(char::is_alphabetic) && low.contains(&format!(" {t} "));
    let named: Vec<&Element> = els.iter().filter(read).filter(|e| names(&text(e))).collect();
    let numbers: Vec<&Element> = els.iter().filter(read).filter(|e| digits(&text(e)) && !text(e).contains(':') && !names(&text(e))).collect();
    let in_row = |a: &Element, n: &Element| (a.center().1 - n.center().1).abs() < 8.0 && n.x >= a.x + a.w;
    let under = |h: &Element, n: &Element| n.y >= h.y + h.h && n.x < h.x + h.w + 4.0 && n.x + n.w > h.x - 4.0;
    // The cell where a named row and a named heading meet, the nearest one.
    let cell = named.iter().flat_map(|h| named.iter().map(move |r| (h, r))).filter(|(h, r)| r.y >= h.y + h.h).flat_map(|(h, r)| numbers.iter().filter(move |n| in_row(r, n) && under(h, n)).map(move |n| (n.y - h.y, *n))).min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, n)) = cell {
        return Some([n.x - 12.0, n.y - 4.0, n.w + 24.0, n.h + 8.0]);
    }
    let rows: Vec<&&Element> = named.iter().filter(|r| numbers.iter().any(|n| in_row(r, n))).collect();
    match rows[..] {
        [r] => {
            let right = numbers.iter().filter(|n| in_row(r, n)).map(|n| n.x + n.w).fold(0.0, f64::max);
            Some([r.x, r.y - 4.0, right - r.x + 12.0, r.h + 8.0])
        }
        _ => None,
    }
}

/// What stands in that place, or all of it when nothing does any more.
pub(super) fn within(place: Option<[f64; 4]>, els: &[Element]) -> Vec<Element> {
    let there: Vec<Element> = place.map_or(Vec::new(), |[x, y, w, h]| els.iter().filter(|e| { let c = e.center(); c.0 >= x && c.0 <= x + w && c.1 >= y && c.1 <= y + h }).cloned().collect());
    if there.is_empty() { els.to_vec() } else { there }
}

/// Whether numbers on the page read otherwise than they did.
pub(super) fn ticked(before: &[Element], now: &[Element]) -> bool {
    let read = |els: &[Element]| {
        let mut v: Vec<String> = els.iter().flat_map(|e| [e.name.clone(), e.value.clone()]).filter(|t| t.contains(|c: char| c.is_ascii_digit())).collect();
        v.sort_unstable();
        v
    };
    read(before) != read(now)
}

fn without_digits(t: &str) -> String {
    t.chars().filter(|c| !c.is_ascii_digit()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colon_before_the_words_is_no_time_of_day() {
        for task in ["In the window in front: Once tank 2 is at 180 degrees or more, open the valve.", "Chrome: khi bồn đạt 180 độ thì mở van", "Do this: when it is above 180, open the valve"] {
            let tank = [Element { role: "AXStaticText".into(), name: "tank 2".into(), ..Default::default() }];
            let l = limit_of_request(task, &tank);
            assert!(l.as_deref().is_some_and(|l| limits_in(&without_names(l, &tank)) == [180.0]), "{task}: {l:?}");
        }
        assert!(awaits_a_limit("waiting: above 12"));
        // The page says it in another language than the user.
        let tank = [Element { role: "AXStaticText".into(), name: "Tank 2".into(), ..Default::default() }];
        for (why, n) in [("chờ bồn 2 đạt 180°", 180.0), ("khi nào bồn 2 (Tank 2) đạt 180 độ trở lên", 180.0), ("until it is above 2", 2.0), ("chờ nó xuống dưới 2", 2.0)] {
            assert!(awaits_a_limit(&without_names(why, &tank)) && limits_in(&without_names(why, &tank)) == [n], "{why}: {}", without_names(why, &tank));
        }
        for clock in ["when it reaches 18:30, open the valve", "once it is past 9:05"] {
            assert_eq!(limit_of_request(clock, &[]), None, "{clock}");
        }
    }

    #[test]
    fn the_number_a_wait_names_is_found_by_its_row_and_heading() {
        let t = |t: &str, x: f64, y: f64| Element { role: "AXStaticText".into(), name: t.into(), x, y, w: 44.0, h: 16.0, ..Default::default() };
        let page = [
            t("Symbol", 10.0, 20.0), t("Bid", 100.0, 20.0), t("Ask", 200.0, 20.0),
            t("NORD", 10.0, 50.0), t("27.37", 100.0, 50.0), t("27.41", 200.0, 50.0),
            t("PINE", 10.0, 80.0), t("14.10", 100.0, 80.0), t("14.14", 200.0, 80.0),
            t("NORD", 10.0, 200.0), t("100", 100.0, 200.0),
        ];
        let read = |why: &str| within(named_numbers(why, &page), &page).iter().map(|e| e.name.clone()).collect::<Vec<_>>();
        assert_eq!(read("wait for NORD bid to reach 27.40"), ["27.37"]);
        assert_eq!(read("PINE must trade below 14.00"), ["PINE", "14.10", "14.14"]);
        // Two rows of that name and no heading, or no name at all: every number.
        assert_eq!(read("NORD above 27.40").len(), page.len());
        assert_eq!(read("the price must drop below 14").len(), page.len());
    }

    #[test]
    fn the_limit_of_a_request_is_the_one_it_waits_for() {
        for (task, limit) in [
            ("Once Oak Mills (OAKM) is trading below 41.00, buy 25 shares at 40.50, and confirm.", "Once Oak Mills (OAKM) is trading below 41.00"),
            ("Open the board. When the level of Boiler 2 drops under 5, switch it off.", "When the level of Boiler 2 drops under 5"),
            ("Khi giá NORD vượt 27,40, đổi lệnh thành 30 cổ phiếu.", "Khi giá NORD vượt 27,40"),
        ] {
            assert_eq!(limit_of_request(task, &[Element { role: "AXCell".into(), name: "Boiler 2".into(), ..Default::default() }]).as_deref(), Some(limit));
        }
        // None, one that is no wait, and two of them.
        for task in ["buy 25 shares at 40.50", "Order chairs, not more than 12, for the garden", "When A falls under 5, open it, and when B rises above 9, close it", "When the video is over, press Next"] {
            assert_eq!(limit_of_request(task, &[]), None, "{task}");
        }
    }

    #[test]
    fn a_name_with_a_number_is_not_the_limit() {
        let t = |t: &str, y: f64| Element { role: "AXStaticText".into(), name: t.into(), x: 10.0, y, w: 44.0, h: 16.0, ..Default::default() };
        let page = [t("Line 1", 20.0), t("Line 12", 50.0), t("12", 80.0)];
        for (why, left) in [("Line 12 waiting above 12", "waiting above 12"), ("line 1 under 4", "under 4"), ("Line 125 above 3", "Line 125 above 3"), ("trên Line 1 vượt 12", "trên vượt 12")] {
            assert_eq!(without_names(why, &page).split_whitespace().collect::<Vec<_>>().join(" "), left);
        }
        // "Above 12" is not 12, and "12 or more" is.
        let at = |n: &str| [t(n, 80.0)];
        for (why, from, to, past) in [
            ("above 12", "12", "13", true), ("above 12", "10", "12", false), ("above 12", "10", "13", true), ("above 12", "10", "11", false),
            ("fewer than 40", "41", "40", false), ("fewer than 40", "40", "39", true), ("below 40 (now 40, not yet fewer)", "40", "39", true),
            ("12 or higher", "10", "12", true), ("at least 12", "10", "12", true), ("must reach 12", "10", "12", true), ("12", "10", "12", true), ("không dưới 12", "10", "12", true),
        ] {
            assert_eq!(passed(why, &at(from), &at(to)).is_some(), past, "{why}: {from} to {to}");
        }
        assert!(awaits_a_limit("below 40 (now 40, not yet fewer)") && awaits_a_limit("fewer than 40 places are left"));
    }

    #[test]
    fn a_wait_for_a_limit_is_known_by_its_words() {
        for t in ["OAKM below 41.00", "bid must reach 27.40", "giá xuống dưới 41,00", "price <= 41"] {
            assert!(awaits_a_limit(t), "{t}");
        }
        for t in ["the video plays for 30 s", "let the page load", "below the fold", "order 41 to be ready", "over by 10:30", "between 10 and more than 5"] {
            assert!(!awaits_a_limit(t), "{t}");
        }
    }

    #[test]
    fn a_number_that_passes_the_awaited_one_is_seen() {
        let t = |t: &str, x: f64, y: f64| Element { role: "AXStaticText".into(), name: t.into(), x, y, w: 40.0, h: 16.0, ..Default::default() };
        let (was, up, down) = ([t("26.86", 100.0, 50.0)], [t("27.55", 100.0, 50.0)], [t("26.90", 100.0, 50.0)]);
        assert_eq!(passed("27.4", &was, &up), Some(("26.86".into(), "27.55".into())));
        assert_eq!(passed("27.40", &up, &down), Some(("27.55".into(), "26.90".into())));
        assert!(passed("27.4", &was, &[t("27.40", 100.0, 50.0)]).is_some());
        assert!(passed("27.4", &was, &down).is_none());
        // Another place, a clock, no number or two of them.
        assert!(passed("27.4", &was, &[t("27.55", 100.0, 90.0)]).is_none());
        assert!(passed("0:30", &[t("0:31", 100.0, 50.0)], &[t("0:29", 100.0, 50.0)]).is_none());
        assert!(passed("Filled", &was, &up).is_none() && passed("27 of 40", &was, &up).is_none());
        assert_eq!(numbers_in("1,234.50 | 27,40 | 3."), [1234.5, 27.4, 3.0]);
    }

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
