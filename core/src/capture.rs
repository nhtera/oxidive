//! Pictures of the screen, and the end of the process. macOS looks up who
//! asked for a picture a moment after it was asked. When that process is gone
//! by then (the screen watcher took one just as a run ended), macOS puts up
//! its screen recording question again, although the user has long allowed it.
//! So the process ends only when no picture is under way.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long macOS gets to look the process up after the last picture, and the
/// longest the end of the process waits for one that is under way.
const SETTLE: Duration = Duration::from_millis(300);
const LONGEST: Duration = Duration::from_millis(2000);

#[derive(Default)]
pub struct Captures {
    ending: AtomicBool,
    busy: AtomicUsize,
    last: Mutex<Option<Instant>>,
}

struct Busy<'a>(&'a Captures);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if let Ok(mut l) = self.0.last.lock() {
            *l = Some(Instant::now());
        }
        self.0.busy.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Captures {
    pub const fn new() -> Self {
        Self { ending: AtomicBool::new(false), busy: AtomicUsize::new(0), last: Mutex::new(None) }
    }

    /// Take a picture; None when the process is ending.
    pub fn take<T>(&self, f: impl FnOnce() -> T) -> Option<T> {
        // Counted before the flag is read, so the end sees every picture that
        // did not see the end.
        self.busy.fetch_add(1, Ordering::SeqCst);
        if self.ending.load(Ordering::SeqCst) {
            self.busy.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        let _busy = Busy(self);
        Some(f())
    }

    /// No more pictures: returns once the last one is well over.
    pub fn end(&self) {
        self.ending.store(true, Ordering::SeqCst);
        let t = Instant::now();
        while self.busy.load(Ordering::SeqCst) > 0 && t.elapsed() < LONGEST {
            std::thread::sleep(Duration::from_millis(5));
        }
        let last = self.last.lock().ok().and_then(|l| *l);
        if let Some(left) = last.and_then(|l| SETTLE.checked_sub(l.elapsed())) {
            std::thread::sleep(left);
        }
    }
}

static ALL: Captures = Captures::new();

pub fn take<T>(f: impl FnOnce() -> T) -> Option<T> {
    ALL.take(f)
}

pub fn end() {
    ALL.end();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_waits_for_the_picture_under_way_and_allows_no_other() {
        static C: Captures = Captures::new();
        let t = Instant::now();
        let watcher = std::thread::spawn(|| {
            let mut n = 0;
            while C.take(|| std::thread::sleep(Duration::from_millis(120))).is_some() {
                n += 1;
            }
            (n, Instant::now())
        });
        std::thread::sleep(Duration::from_millis(40));
        C.end();
        assert_eq!(C.busy.load(Ordering::SeqCst), 0);
        assert!(t.elapsed() >= Duration::from_millis(120) + SETTLE);
        assert_eq!(watcher.join().unwrap().0, 1);
        // With none taken there is nothing to wait for.
        let (c, t) = (Captures::new(), Instant::now());
        c.end();
        assert!(t.elapsed() < Duration::from_millis(100));
    }
}
