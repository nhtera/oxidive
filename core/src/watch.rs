//! Texts that came up and went away again between two looks of the planner
//! (a notice, a caption, a line of a chat): a look is a still picture, and
//! the planner may think for seconds between two of them. A thread of its own
//! reads the front window's names a few times a second. No model is asked and
//! nothing is written down: what is gone by the next look is told with it
//! (`between.rs`), the rest the planner sees for itself.
//! OXIDIVE_WATCH=1 turns it on.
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
/// Texts held while the planner is silent for long.
const HELD: usize = 400;

/// Reads the texts in the front window now; None when it must not be read
/// (a password manager) or there is nothing to read.
pub type Reader = Box<dyn FnMut() -> Option<Vec<String>> + Send>;

pub fn on() -> bool {
    std::env::var("OXIDIVE_WATCH").is_ok_and(|v| v == "1")
}

#[derive(Default)]
struct Seen {
    /// On the screen at the last look.
    known: HashSet<String>,
    /// Came up since, oldest first, and when.
    came: Vec<(Instant, String)>,
    /// On the screen at the last reading.
    here: HashSet<String>,
}

impl Seen {
    fn read(&mut self, at: Instant, texts: Vec<String>) {
        self.here = texts.iter().cloned().collect();
        for t in texts {
            if !self.known.contains(&t) && !self.came.iter().any(|c| c.1 == t) {
                self.came.push((at, t));
            }
        }
        let over = self.came.len().saturating_sub(HELD);
        self.came.drain(..over);
    }

    /// The planner looks now and sees `texts`: what it missed, as one line
    /// per moment, oldest first.
    fn looked(&mut self, texts: Vec<String>) -> Vec<(Instant, String)> {
        let now: HashSet<String> = texts.into_iter().collect();
        let mut gone: Vec<(Instant, String)> = std::mem::take(&mut self.came);
        // A text that grew letter by letter is told by its last state.
        let shown: Vec<String> = now.iter().chain(&self.here).chain(gone.iter().map(|g| &g.1)).cloned().collect();
        gone.retain(|(_, t)| !now.contains(t) && !self.here.contains(t) && !shown.iter().any(|s| s.len() > t.len() && s.starts_with(t.as_str())));
        let shape = |t: &str| t.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect::<String>().replace("00", "0");
        let mut newer: Vec<String> = Vec::new();
        gone.reverse();
        gone.retain(|(_, t)| {
            let s = shape(t);
            newer.push(s.clone());
            !s.contains('0') || newer.iter().filter(|n| **n == s).count() <= COUNTS
        });
        gone.reverse();
        self.known = now.into_iter().chain(self.here.iter().cloned()).collect();
        let mut out: Vec<(Instant, String)> = Vec::new();
        for (at, t) in gone {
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

/// Names as the watcher compares them: one line each, short, without the
/// single letters and signs that a list is full of.
pub fn texts<'a>(elements: impl IntoIterator<Item = &'a crate::target::Element>, screen: (f64, f64)) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for e in elements {
        let (x, y) = e.center();
        let seen = x >= 0.0 && y >= 0.0 && x <= screen.0 && y <= screen.1 && e.w >= 4.0 && e.h >= 4.0;
        if !seen || e.role.starts_with("AXMenu") || crate::safety::is_secure(&e.role) {
            continue;
        }
        let t = crate::notebook::line(&e.name, TEXT);
        if t.chars().any(|c| c.is_ascii_digit()) || t.chars().filter(|c| c.is_alphanumeric()).count() > 1 {
            out.push(t);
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
    pub fn start(mut read: Reader, texts: Vec<String>) -> Self {
        let seen = Arc::new(Mutex::new(Seen { known: texts.into_iter().collect(), ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (s, end) = (seen.clone(), stop.clone());
        std::thread::spawn(move || {
            while !end.load(Ordering::SeqCst) {
                let t = Instant::now();
                if let Some(texts) = read()
                    && let Ok(mut s) = s.lock()
                {
                    s.read(t, texts);
                }
                std::thread::sleep(EVERY.saturating_sub(t.elapsed()).max(t.elapsed() * 3));
            }
        });
        Self { seen, stop }
    }

    pub fn looked(&self, texts: Vec<String>) -> Vec<(Instant, String)> {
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

    fn v(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    fn lines(s: &mut Seen, look: &[&str]) -> Vec<String> {
        s.looked(v(look)).into_iter().map(|l| l.1).collect()
    }

    #[test]
    fn only_what_came_and_went_is_told_and_once() {
        let mut s = Seen { known: v(&["Shop", "Next"]).into_iter().collect(), ..Default::default() };
        let t = Instant::now();
        s.read(t, v(&["Shop", "Next", "Lan: 2 teas", "Table 4"]));
        s.read(t + EVERY, v(&["Shop", "Order saved"]));
        // "Next" went away, but the planner had seen it; "Order saved" is still there.
        assert_eq!(lines(&mut s, &["Shop", "Order saved"]), ["Lan: 2 teas | Table 4"]);
        assert!(lines(&mut s, &["Shop", "Order saved"]).is_empty());
        // Read last by the watcher and missing from the look's own shorter list.
        s.read(t + EVERY * 2, v(&["Shop", "Order saved", "Row 900"]));
        assert!(lines(&mut s, &["Shop"]).is_empty());
    }

    #[test]
    fn a_growing_text_is_told_whole_and_a_clock_only_by_its_newest() {
        let mut s = Seen::default();
        let t = Instant::now();
        for (i, l) in ["Meet", "Meet at", "Meet at 5"].iter().enumerate() {
            s.read(t + EVERY * i as u32, vec![l.to_string(), format!("0:{:02}", 40 + i)]);
        }
        for i in 3..9 {
            s.read(t + EVERY * i, vec![format!("0:{}", 40 + i)]);
        }
        assert_eq!(lines(&mut s, &["Shop"]), ["Meet at 5", "0:45", "0:46", "0:47"]);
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
