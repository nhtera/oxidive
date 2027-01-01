//! The time and the waits of code that answers to a moving screen. A test may
//! hold the clock: then time goes on only by these waits and by a fixed step
//! for each look, however slow the machine is.
use std::time::{Duration, Instant};

#[cfg(test)]
thread_local!(static HELD: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });

pub fn now() -> Instant {
    #[cfg(test)]
    if let Some(t) = HELD.get() {
        return t;
    }
    Instant::now()
}

pub fn since(t: Instant) -> Duration {
    now().saturating_duration_since(t)
}

pub fn rest(d: Duration) {
    #[cfg(test)]
    if pass(d) {
        return;
    }
    std::thread::sleep(d);
}

/// Holds the clock of this thread for as long as it lives.
#[cfg(test)]
pub struct Hold;

#[cfg(test)]
impl Hold {
    pub fn new() -> Self {
        HELD.set(Some(Instant::now()));
        Self
    }
}

#[cfg(test)]
impl Drop for Hold {
    fn drop(&mut self) {
        HELD.set(None);
    }
}

/// Let time go on, where it is held.
#[cfg(test)]
pub fn pass(d: Duration) -> bool {
    HELD.set(HELD.get().map(|t| t + d));
    HELD.get().is_some()
}
