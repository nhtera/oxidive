//! What still runs on the screen while a task is being done: a countdown is
//! known by its number, which stands in one place and falls by one a second,
//! whatever it is called. It is remembered when another page covers it, for a
//! task is easily called done in a place where its countdown does not show.
//! A clock and a video's time rise, and an advert's countdown shares no word
//! with the request: none of these holds a task back.
use std::collections::HashSet;
use std::time::Instant;

use crate::target::Element;

/// Longer than this is not worth waiting for at the end of a task.
const LONGEST: f64 = 600.0;
/// How far from a bare number its words may stand, in points.
const NEAR: f64 = 80.0;

struct Timer {
    /// The text without its digits, and where it stands.
    plain: String,
    at: (f64, f64),
    words: Vec<String>,
    /// Where the present fall was first and last seen.
    first: (Instant, f64),
    seen: (Instant, f64),
}

impl Timer {
    /// A count of things left may go down by one at any time; a clock goes
    /// on at its own pace.
    fn falls(&self) -> bool {
        self.first.1 - self.seen.1 >= 2.0
    }
}

#[derive(Default)]
pub struct Running {
    timers: Vec<Timer>,
}

fn said(e: &Element) -> String {
    format!("{} {}", e.name.trim(), e.value.trim()).trim().to_string()
}

fn plain(t: &str) -> String {
    t.chars().filter(|c| !c.is_ascii_digit() && *c != ':').collect()
}

/// The one number of a text, "1:12" as 72; None for none or several, and for
/// a player's time ("1:23 / 4:56", "-3:12").
fn number(t: &str) -> Option<f64> {
    if t.chars().count() > 120 {
        return None;
    }
    let mut found = None;
    for (i, part) in t.split(|c: char| !(c.is_ascii_digit() || c == ':')).enumerate() {
        let part = part.trim_matches(':');
        if part.is_empty() {
            continue;
        }
        let fields: Vec<f64> = part.split(':').map(|f| f.parse::<f64>().ok()).collect::<Option<_>>()?;
        if found.is_some() || fields.len() > 3 || part.len() > 8 {
            return None;
        }
        let before = t[..t.find(part)?].trim_end();
        if i > 0 && before.ends_with(['-', '−', '–', '/', '.', ',']) {
            return None;
        }
        found = Some(fields.iter().fold(0.0, |all, f| all * 60.0 + f));
    }
    found
}

/// The words of a text that say what it is about.
fn words(t: &str) -> HashSet<String> {
    const COMMON: &str = " the and for with this that these those then once when until before after while each every give from into will would can could should are was were its not but you your all any has have had show shows showing one two new now left ends end ending starts start starting closes seconds second minutes minute hours hour sec secs min mins chrome window windows front page screen app web open opens please make call back \
        trong của khi các những cho với này kia đó được hãy rồi trên dưới trang cửa sổ một hai vào tôi bạn xong nếu thì đang còn sau trước giây phút giờ nút màn hình mở ứng dụng và là có không sẽ lại từ đến tới ngay hết kết thúc bắt đầu ";
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 && !w.chars().all(|c| c.is_ascii_digit()) && !COMMON.contains(&format!(" {w} "))).map(str::to_string).collect()
}

/// Whether the "each" at `i` shares out what is there already, and nothing
/// that is still to come: "so that each shelf has a label", "three boxes
/// each", "save each tab you change".
fn settled(words: &[&str], i: usize) -> bool {
    let at = |n: usize| words.get(n).copied().unwrap_or_default();
    let back = |n: usize| i.checked_sub(n).map_or("", at);
    let yours = |n: usize| at(n) == "you" && matches!(at(n + 1), "change" | "changed" | "edit" | "edited" | "fill" | "filled" | "add" | "added" | "set" | "move" | "moved" | "make" | "made" | "pick" | "picked");
    let number = |w: &str| w.chars().all(|c| c.is_ascii_digit()) && !w.is_empty() || matches!(w, "one" | "two" | "three" | "four" | "five" | "six" | "seven" | "eight" | "nine" | "ten");
    let shared = (number(back(1)) || number(back(2))) && matches!(at(i + 1), "" | "and" | "then" | "to" | "for" | "in" | "on") && back(3) != "at";
    let comes = words[i..].iter().any(|w| matches!(*w, "when" | "whenever" | "as" | "new" | "comes" | "come" | "arrives" | "arrive" | "appears" | "appear"));
    !comes && (back(1) == "that" && back(2) == "so" || yours(i + 2) || yours(i + 3) || shared)
}

/// Whether more may come for a request while a countdown runs: it speaks of
/// each one, of a time that lasts, or of something that might happen. "Set
/// this, then confirm it" is over when it is done, whatever clock the page
/// has. In a language not read here, more may always come.
pub fn more_may_come(request: &str) -> bool {
    const LASTS: &str = " each every all any anyone anything whoever whenever wherever if unless otherwise until till while during keep keeps keeping stay stays leave watch monitor again ongoing rest both either whichever \
        mỗi từng mọi tất cả bất nếu hễ trừ đến tới khi trong lúc suốt giữ canh theo dõi còn lại nào ";
    let low = request.to_lowercase();
    let words: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let known = words.iter().any(|w| matches!(*w, "the" | "and" | "to" | "my" | "with" | "in" | "for" | "rồi" | "và" | "cho" | "của" | "vào" | "đặt" | "mở"));
    let lasts = |(i, w): (usize, &&str)| LASTS.split_whitespace().any(|l| l == *w) && !(*w == "each" && settled(&words, i));
    !known || words.iter().enumerate().any(lasts)
}

impl Running {
    /// At a look or while waiting: `els` is what the screen says at `now`.
    pub fn look(&mut self, now: Instant, els: &[Element]) {
        let numbers: Vec<(&Element, String, f64)> = els.iter().filter(|e| e.w > 0.0 && e.h > 0.0).filter_map(|e| Some((e, said(e), number(&said(e))?))).collect();
        let mut next: Vec<Timer> = Vec::new();
        for (e, text, n) in numbers {
            let (at, p) = (e.center(), plain(&text));
            if next.iter().any(|t| t.plain == p && (t.at.0 - at.0).abs() < 12.0 && (t.at.1 - at.1).abs() < 12.0) {
                continue;
            }
            let was = self.timers.iter().position(|t| t.plain == p && (t.at.0 - at.0).abs() < 40.0 && (t.at.1 - at.1).abs() < 12.0).map(|i| self.timers.swap_remove(i));
            let mut first = (now, n);
            if let Some(t) = &was {
                let secs = |from: Instant| now.saturating_duration_since(from).as_secs_f64();
                if t.seen.1 == n && secs(t.seen.0) < 2.0 {
                    next.extend(was);
                    continue;
                }
                let (fell, took) = (t.first.1 - n, secs(t.first.0));
                if n < t.seen.1 && (fell - took).abs() <= 1.0 + took * 0.1 {
                    first = t.first;
                }
            }
            // A bare number is named by what stands around it.
            let mut said_near = vec![text.clone()];
            if words(&text).is_empty() {
                let gap = |o: &Element| (o.x - (e.x + e.w)).max(e.x - (o.x + o.w)).max(o.y - (e.y + e.h)).max(e.y - (o.y + o.h));
                said_near.extend(els.iter().filter(|o| o.w * o.h < 40_000.0 && gap(o) <= NEAR).map(said).filter(|t| !t.is_empty() && *t != text && t.chars().count() <= 80));
            }
            next.push(Timer { plain: p, at, words: said_near, first, seen: (now, n) });
        }
        // Out of view, a countdown goes on, unless the words that stood
        // around it are still there without it: then it is over.
        let shown: HashSet<String> = els.iter().map(|e| plain(&said(e))).collect();
        next.extend(std::mem::take(&mut self.timers).into_iter().filter(|t| t.falls() && !(t.words.len() > 1 && t.words[1..].iter().all(|w| shown.contains(&plain(w))))));
        next.truncate(200);
        self.timers = next;
    }

    /// The countdown that still runs and shares a word with the request: its
    /// text when last seen, and the seconds it has left.
    pub fn matters(&self, now: Instant, request: &str) -> Option<(String, u64)> {
        self.of(now, request).filter(|(t, _)| t.falls()).map(|(t, left)| (t.words.iter().take(4).cloned().collect::<Vec<_>>().join(" | ").chars().take(160).collect(), left as u64)).min_by_key(|t: &(String, u64)| t.1)
    }

    /// Whether such a number has gone down by one only: another reading a
    /// second later tells a countdown from a count.
    pub fn unsure(&self, now: Instant, request: &str) -> bool {
        self.of(now, request).any(|(t, _)| !t.falls() && t.first.1 > t.seen.1)
    }

    fn of(&self, now: Instant, request: &str) -> impl Iterator<Item = (&Timer, f64)> {
        let asked = words(request);
        self.timers.iter().filter_map(move |t| {
            let left = t.seen.1 - now.saturating_duration_since(t.seen.0).as_secs_f64();
            (left > 3.0 && left <= LONGEST && t.words.iter().any(|w| !words(w).is_disjoint(&asked))).then_some((t, left))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn el(name: &str, x: f64, y: f64) -> Element {
        Element { role: "AXStaticText".into(), name: name.into(), x, y, w: 90.0, h: 20.0, ..Default::default() }
    }

    /// The seconds left after looks at these moments, for a request.
    fn left(looks: &[(u64, Vec<Element>)], at: u64, request: &str) -> Option<u64> {
        let t = Instant::now();
        let mut r = Running::default();
        for (s, els) in looks {
            r.look(t + Duration::from_secs(*s), els);
        }
        r.matters(t + Duration::from_secs(at), request).map(|m| m.1)
    }

    #[test]
    fn a_countdown_is_known_by_how_it_falls_also_on_another_page() {
        let task = "Give each open shop a pass before the van leaves.";
        let page = |t: &str| vec![el("Market", 90.0, 50.0), el(t, 900.0, 50.0)];
        assert_eq!(left(&[(0, page("Van leaves in 1:12")), (4, page("Van leaves in 1:08"))], 5, task), Some(67));
        assert_eq!(left(&[(0, page("Van leaves in 72 s")), (4, page("Van leaves in 68 s")), (9, vec![el("Settings", 90.0, 50.0)])], 20, task), Some(52));
        // Inside a button's name, and as a number of its own.
        let ring = |n: &str| vec![Element { role: "AXButton".into(), name: format!("{n} House alarm Arming"), x: 359.0, y: 206.0, w: 184.0, h: 70.0, ..Default::default() }];
        assert_eq!(left(&[(0, ring("103")), (5, ring("98"))], 6, "The window will block arming."), Some(97));
        let bare = |n: &str| vec![el(n, 300.0, 200.0), el("Van", 400.0, 200.0), el("Bakery", 300.0, 700.0)];
        assert_eq!(left(&[(0, bare("103")), (5, bare("98"))], 6, task), Some(97));
        assert_eq!(left(&[(0, bare("103")), (5, bare("98"))], 6, "Close the bakery."), None);
        // Over, or gone from beside its words.
        assert_eq!(left(&[(0, page("Van leaves in 0:09")), (4, page("Van leaves in 0:05"))], 9, task), None);
        assert_eq!(left(&[(0, bare("103")), (5, bare("98")), (9, vec![el("Van", 400.0, 200.0)])], 10, task), None);
        // Down by one: another reading tells.
        let t = Instant::now();
        let mut r = Running::default();
        r.look(t, &page("Van leaves in 1:12"));
        assert!(!r.unsure(t, task));
        r.look(t + Duration::from_millis(1300), &page("Van leaves in 1:11"));
        assert!(r.unsure(t + Duration::from_millis(1300), task) && r.matters(t + Duration::from_millis(1300), task).is_none());
        r.look(t + Duration::from_millis(2400), &page("Van leaves in 1:10"));
        assert!(r.matters(t + Duration::from_millis(2400), task).is_some());
        // Seen once, or standing still: no countdown.
        assert_eq!(left(&[(0, page("Van leaves in 1:12"))], 1, task), None);
        assert_eq!(left(&[(0, page("Van 72")), (4, page("Van 72"))], 5, task), None);
        assert_eq!(left(&[(0, page("Van 72")), (4, page("Van 12"))], 5, task), None);
    }

    #[test]
    fn clocks_players_and_adverts_are_no_countdown_of_the_request() {
        for (task, a, b) in [
            ("Turn on dark mode in the clock settings", "Clock 08:41:12", "Clock 08:41:16"),
            ("Like the video about bread", "Baking bread 1:23 / 14:56", "Baking bread 1:27 / 14:56"),
            ("Like the video about bread", "Baking bread -13:33", "Baking bread -13:29"),
            ("Save this article to the reading list", "Flash sale! Garden tools, ends in 09:58", "Flash sale! Garden tools, ends in 09:54"),
            ("Trong cửa sổ Chrome, lưu bài này", "Quảng cáo kết thúc trong 25 giây", "Quảng cáo kết thúc trong 21 giây"),
            ("Export the report", "Export 61%", "Export 65%"),
            ("Read the unread messages", "45 unread", "44 unread"),
            ("Read the unread messages", "45 unread", "35 unread"),
            ("Start the exam and answer the first question", "Exam 45:00", "Exam 44:56"),
        ] {
            assert_eq!(left(&[(0, vec![el(a, 90.0, 50.0)]), (4, vec![el(b, 90.0, 50.0)])], 5, task), None, "{b}");
        }
    }
}
