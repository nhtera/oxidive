//! Texts that came up and went away again between two looks of the planner
//! (a notice, a caption, a line of a chat): a look is a still picture, and
//! the planner may think for seconds between two of them. A thread of its own
//! reads the front window's names a few times a second. No model is asked and
//! nothing is written down: what is gone by the next look is told with it
//! (`between.rs`), the rest the planner sees for itself.
//! OXIDIVE_WATCH=0 turns it off.
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Between two readings; longer when the window takes long to read, so that
/// the watcher is busy at most a quarter of the time.
const EVERY: Duration = Duration::from_millis(250);
/// One text, and what one moment may bring.
const TEXT: usize = 160;
const MOMENT: usize = 400;
/// A clock or a counter shows a new text at every reading: the newest few of
/// those that differ in their digits only are kept.
const COUNTS: usize = 3;
/// No look for this long: the task waits for the user or for a planner that
/// is gone, and the watcher rests until the next look.
const REST: Duration = Duration::from_secs(180);
/// Texts held while the planner is silent for long.
const HELD: usize = 400;

/// A text and whether it was read from the picture: such a reading may differ
/// by a letter from the one before.
pub type Text = (String, bool);

/// Reads the texts in the front window now; None when it must not be read
/// (a password manager) or there is nothing to read.
pub type Reader = Box<dyn FnMut() -> Option<Vec<Text>> + Send>;

/// How long to wait after a reading that took this long.
pub fn pause(took: Duration) -> Duration {
    EVERY.saturating_sub(took).max(took * 3)
}

pub fn on() -> bool {
    std::env::var("OXIDIVE_WATCH").map_or(true, |v| v != "0")
}

/// Whether two readings of a picture are of the same text: the same digits,
/// and at most one letter in ten read differently.
fn same(a: &str, b: &str) -> bool {
    let plain = |t: &str| crate::record::fold(t).chars().filter(|c| c.is_alphanumeric()).collect::<Vec<char>>();
    let digits = |t: &[char]| t.iter().filter(|c| c.is_ascii_digit()).collect::<String>();
    let (a, b) = (plain(a), plain(b));
    if a == b {
        return true;
    }
    let room = a.len().max(b.len()) / 10;
    if a.len().abs_diff(b.len()) > room || digits(&a) != digits(&b) {
        return false;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let cost = (corner + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            corner = std::mem::replace(&mut row[j + 1], cost);
        }
    }
    row[b.len()] <= room
}

/// The texts on the screen at one moment.
#[derive(Default)]
struct Shown {
    exact: HashSet<String>,
    read: Vec<String>,
}

impl Shown {
    fn of(texts: Vec<Text>) -> Self {
        let mut s = Self::default();
        for (t, read) in texts {
            if read {
                s.read.push(t);
            } else {
                s.exact.insert(t);
            }
        }
        s
    }
    fn has(&self, t: &Text) -> bool {
        self.exact.contains(&t.0) || self.read.iter().any(|r| *r == t.0 || (t.1 && same(r, &t.0))) || (t.1 && self.exact.iter().any(|e| same(e, &t.0)))
    }
    fn all(&self) -> impl Iterator<Item = &String> {
        self.exact.iter().chain(&self.read)
    }
}

#[derive(Default)]
struct Seen {
    /// On the screen at the last look, and at the last reading before it.
    known: [Shown; 2],
    /// Came up since, oldest first, when, and whether a look has left it
    /// open already.
    came: Vec<(Instant, Text, bool)>,
    /// On the screen at the last reading.
    here: Shown,
    /// When the planner looked last.
    looked_at: Option<Instant>,
}

impl Seen {
    fn rests(&self, now: Instant) -> bool {
        self.looked_at.is_some_and(|l| now.saturating_duration_since(l) > REST)
    }

    fn read(&mut self, at: Instant, texts: Vec<Text>) {
        for t in &texts {
            if !self.known.iter().any(|k| k.has(t)) && !self.came.iter().any(|(_, c, _)| c.0 == t.0 || (c.1 && t.1 && same(&c.0, &t.0))) {
                self.came.push((at, t.clone(), false));
            }
        }
        let over = self.came.len().saturating_sub(HELD);
        self.came.drain(..over);
        self.here = Shown::of(texts);
    }

    /// The planner looks now and sees `texts`: what it missed, as one line
    /// per moment, oldest first.
    fn looked(&mut self, texts: Vec<Text>) -> Vec<(Instant, String)> {
        self.looked_at = Some(Instant::now());
        let now = Shown::of(texts);
        let mut here = std::mem::take(&mut self.here);
        // Not in the look, but there at the reading a moment before it: gone
        // since, or past the end of the look's own list. The next look tells.
        let (open, mut gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.came).into_iter().partition(|(_, t, before)| !before && here.has(t) && !now.has(t));
        for (_, t, _) in &open {
            here.exact.remove(&t.0);
            here.read.retain(|r| *r != t.0);
        }
        // A text that grew letter by letter is told by its last state.
        let all: Vec<String> = now.all().chain(here.all()).chain(gone.iter().map(|(_, t, _)| &t.0)).cloned().collect();
        gone.retain(|(_, t, _)| !now.has(t) && !here.has(t) && !all.iter().any(|s| s.len() > t.0.len() && s.starts_with(t.0.as_str())));
        let shape = |t: &str| t.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect::<String>().replace("00", "0");
        let mut newer: Vec<String> = Vec::new();
        gone.reverse();
        gone.retain(|(_, t, _)| {
            let s = shape(&t.0);
            newer.push(s.clone());
            !s.contains('0') || newer.iter().filter(|n| **n == s).count() <= COUNTS
        });
        gone.reverse();
        self.known = [now, here];
        self.came = open.into_iter().map(|(at, t, _)| (at, t, true)).collect();
        let mut out: Vec<(Instant, String)> = Vec::new();
        for (at, (t, _), _) in gone {
            match out.last_mut() {
                Some((a, line)) if *a == at => {
                    if line.chars().count() + t.chars().count() + 3 <= MOMENT {
                        line.push_str(" | ");
                        line.push_str(&t);
                    }
                }
                _ => out.push((at, t)),
            }
        }
        out
    }
}

/// Whether Accessibility says so little about the window that its picture
/// must be read as well: a canvas, a game, a remote desktop, a video.
pub fn poor(elements: &[crate::target::Element]) -> bool {
    let mut said: HashSet<&str> = HashSet::new();
    for e in elements {
        if matches!(e.role.as_str(), "AXStaticText" | "AXHeading" | "AXLink" | "AXCell" | "AXRow" | "AXTextArea") && !e.name.trim().is_empty() {
            said.insert(&e.name);
        }
    }
    said.len() < 8
}

/// Names as the watcher compares them: one line each, short, without the
/// single letters and signs that a list is full of.
pub fn texts<'a>(elements: impl IntoIterator<Item = &'a crate::target::Element>, screen: (f64, f64)) -> Vec<Text> {
    let mut out: Vec<Text> = Vec::new();
    for e in elements {
        let (x, y) = e.center();
        let seen = x >= 0.0 && y >= 0.0 && x <= screen.0 && y <= screen.1 && e.w >= 4.0 && e.h >= 4.0;
        if !seen || e.role.starts_with("AXMenu") || crate::safety::is_secure(&e.role) {
            continue;
        }
        let t = crate::notebook::line(&e.name, TEXT);
        if t.chars().any(|c| c.is_ascii_digit()) || t.chars().filter(|c| c.is_alphanumeric()).count() > 1 {
            out.push((t, false));
        }
    }
    out
}

/// The thread that watches; it ends when this is dropped.
pub struct Watcher {
    seen: Arc<Mutex<Seen>>,
    stop: Arc<AtomicBool>,
}

impl Watcher {
    /// `texts`: what the first look sees.
    pub fn start(mut read: Reader, texts: Vec<Text>) -> Self {
        let seen = Arc::new(Mutex::new(Seen { known: [Shown::of(texts), Shown::default()], looked_at: Some(Instant::now()), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, end) = (seen.clone(), stop.clone());
        std::thread::spawn(move || {
            while !end.load(Ordering::SeqCst) {
                let t = Instant::now();
                if s.lock().is_ok_and(|s| s.rests(t)) {
                    std::thread::sleep(EVERY);
                    continue;
                }
                if let Some(texts) = read()
                    && let Ok(mut s) = s.lock()
                {
                    s.read(t, texts);
                }
                std::thread::sleep(pause(t.elapsed()));
            }
        });
        Self { seen, stop }
    }

    pub fn looked(&self, texts: Vec<Text>) -> Vec<(Instant, String)> {
        self.seen.lock().map(|mut s| s.looked(texts)).unwrap_or_default()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(t: &[&str]) -> Vec<Text> {
        t.iter().map(|s| (s.to_string(), false)).collect()
    }

    fn lines(s: &mut Seen, look: &[&str]) -> Vec<String> {
        s.looked(v(look)).into_iter().map(|l| l.1).collect()
    }

    #[test]
    fn only_what_came_and_went_is_told_and_once() {
        let mut s = Seen { known: [Shown::of(v(&["Shop", "Next"])), Shown::default()], ..Default::default() };
        let t = Instant::now();
        s.read(t, v(&["Shop", "Next", "Lan: 2 teas", "Table 4"]));
        s.read(t + EVERY, v(&["Shop", "Order saved"]));
        // "Next" went away, but the planner had seen it; "Order saved" is still there.
        assert_eq!(lines(&mut s, &["Shop", "Order saved"]), ["Lan: 2 teas | Table 4"]);
        assert!(lines(&mut s, &["Shop", "Order saved"]).is_empty());
        // Read last by the watcher and missing from the look's own shorter list.
        s.read(t + EVERY * 2, v(&["Shop", "Order saved", "Row 900"]));
        assert!(lines(&mut s, &["Shop"]).is_empty());
        s.read(t + EVERY * 3, v(&["Shop", "Order saved", "Row 900"]));
        assert!(lines(&mut s, &["Shop"]).is_empty());
        s.read(t + EVERY * 4, v(&["Shop"]));
        assert!(lines(&mut s, &["Shop"]).is_empty());
        // Went away between the last reading and the look.
        s.read(t + EVERY * 5, v(&["Shop", "Minh: 1 milk"]));
        assert!(lines(&mut s, &["Shop"]).is_empty());
        s.read(t + EVERY * 6, v(&["Shop"]));
        assert_eq!(lines(&mut s, &["Shop"]), ["Minh: 1 milk"]);
    }

    #[test]
    fn a_growing_text_is_told_whole_and_a_clock_only_by_its_newest() {
        let mut s = Seen::default();
        let t = Instant::now();
        for (i, l) in ["Meet", "Meet at", "Meet at 5"].iter().enumerate() {
            s.read(t + EVERY * i as u32, v(&[l, &format!("0:{:02}", 40 + i)]));
        }
        for i in 3..9 {
            s.read(t + EVERY * i, v(&[&format!("0:{}", 40 + i)]));
        }
        assert_eq!(lines(&mut s, &["Shop"]), ["Meet at 5", "0:45", "0:46", "0:47"]);
    }

    #[test]
    fn a_letter_read_differently_is_not_a_new_text_but_a_digit_is() {
        let read = |t: &str| vec![(t.to_string(), true)];
        let mut s = Seen { known: [Shown::of(read("Đơn hàng của Lan ở bàn 4")), Shown::default()], ..Default::default() };
        let t = Instant::now();
        s.read(t, read("Don hàng cúa Lan ở bàn 4"));
        s.read(t + EVERY, read("Đơn hàng của Lan ở bàn 5"));
        s.read(t + EVERY * 2, read("Đơn hàng cua Lan ở bàn 5"));
        s.read(t + EVERY * 3, Vec::new());
        assert_eq!(lines(&mut s, &["Shop"]), ["Đơn hàng của Lan ở bàn 5"]);
        assert!(!s.rests(Instant::now()) && s.rests(Instant::now() + REST * 2));
        assert!(!same("Lan", "Lam") && !same("Gate A12", "Gate A13"));
    }

    #[test]
    fn a_thread_reads_until_it_is_dropped() {
        let shown = Arc::new(Mutex::new(v(&["Shop"])));
        let from = shown.clone();
        let w = Watcher::start(Box::new(move || Some(from.lock().unwrap().clone())), v(&["Shop"]));
        std::thread::sleep(Duration::from_millis(100));
        *shown.lock().unwrap() = v(&["Shop", "Code 7731"]);
        std::thread::sleep(Duration::from_millis(600));
        *shown.lock().unwrap() = v(&["Shop"]);
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(w.looked(v(&["Shop"])).into_iter().map(|l| l.1).collect::<Vec<_>>(), ["Code 7731"]);
        drop(w);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(Arc::strong_count(&shown), 1, "the thread ended");
    }
}
