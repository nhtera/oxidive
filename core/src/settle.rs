//! Decide when the screen has answered an action and stopped changing.
use std::time::{Duration, Instant};

use anyhow::Result;

use crate::clock;
use crate::desktop::Desktop;
use crate::vision::{self, Diff, Frame};

pub fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

pub struct Settled {
    /// From the action to the first changed frame.
    pub reaction: Option<Duration>,
    /// From the action to the moment we call the screen settled.
    pub total: Duration,
    /// Everything that differs between before and after.
    pub diff: Diff,
    pub after: Frame,
    /// Share of the screen that moved at any moment of the wait, away from
    /// the action point: a parcel that left and one like it that came show
    /// here, though before and after look the same.
    pub moved: f64,
}

/// Around the action point: a pressed button's own feedback.
const PRESSED: i32 = 200;

/// How to decide the screen has answered an action.
#[derive(Clone, Copy, Debug)]
pub struct Policy {
    /// No change for this long means still.
    pub quiet: Duration,
    /// Give up after this long.
    pub timeout: Duration,
    /// With no change at all by this time, stop waiting: the action had no
    /// visible effect.
    pub react: Duration,
    /// Changes wholly within this many pixels of the action point are
    /// feedback (a pressed button, a focus ring), not the answer. 0 = off.
    pub near: i32,
    /// With only feedback seen, keep waiting this long for a real answer.
    pub patience: Duration,
    /// Stop as soon as the screen has answered (plus `quiet` for the frame
    /// to finish drawing), instead of waiting for it to go still.
    pub first_change: bool,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            quiet: Duration::from_millis(120),
            timeout: Duration::from_secs(4),
            react: Duration::from_millis(1500),
            near: 300,
            patience: Duration::from_millis(1500),
            first_change: false,
        }
    }
}

impl Policy {
    /// Game mode: a real-time game never stops moving, so the wait is short
    /// and bounded, and tiles that moved on their own before the action
    /// (see `wait_settled_masked`) do not count.
    pub fn game() -> Self {
        Self {
            quiet: Duration::from_millis(50),
            timeout: Duration::from_millis(600),
            react: Duration::from_millis(250),
            near: 0,
            patience: Duration::from_millis(200),
            first_change: false,
        }
    }
}

/// Changes this small after the answer are noise.
pub const NOISE_TILES: usize = 2;

fn is_near(b: (usize, usize, usize, usize), at: (i32, i32), near: i32) -> bool {
    let (x0, y0, x1, y1) = (b.0 as i32, b.1 as i32, (b.0 + b.2) as i32, (b.1 + b.3) as i32);
    near > 0 && x0 >= at.0 - near && x1 <= at.0 + near && y0 >= at.1 - near && y1 <= at.1 + near
}

/// Wait for the screen to react to an action at pixel `at`, then to stop
/// changing. `cancel` ends the wait early.
pub fn wait_settled(d: &mut dyn Desktop, before: &Frame, t0: Instant, at: (i32, i32), p: Policy, cancel: &dyn Fn() -> bool) -> Result<Settled> {
    wait_settled_masked(d, before, t0, at, p, None, cancel)
}

/// As `wait_settled`, ignoring the tiles flagged in `ignore` (one flag per
/// `vision::TILE` tile): what moves by itself is not an answer.
pub fn wait_settled_masked(d: &mut dyn Desktop, before: &Frame, t0: Instant, at: (i32, i32), p: Policy, ignore: Option<&[bool]>, cancel: &dyn Fn() -> bool) -> Result<Settled> {
    let mut prev = d.grab()?;
    let mut last_but_one: Option<Frame> = None;
    let first = vision::tile_diff_masked(before, &prev, ignore);
    let mut reaction = first.bbox.map(|_| clock::since(t0));
    let mut answered = first.bbox.is_some_and(|b| !is_near(b, at, p.near));
    let mut last_change = clock::now();
    let mut answered_at: Option<Instant> = None;
    let (tx, mut moved) = (before.w.div_ceil(vision::TILE), Vec::new());
    let mut note = |tiles: Vec<bool>| {
        moved.resize(tiles.len(), false);
        moved.iter_mut().zip(tiles).for_each(|(m, t)| *m |= t);
    };
    if first.bbox.is_some() {
        note(vision::changed_tiles_masked(before, &prev, ignore));
    }
    loop {
        let cur = d.grab()?;
        let step = vision::tile_diff_masked(&prev, &cur, ignore);
        // A browser may draw one still page in two shades by turns: a picture
        // just like the last but one is no movement.
        let by_turns = step.bbox.is_some() && last_but_one.as_ref().is_some_and(|p| vision::tile_diff_masked(p, &cur, ignore).bbox.is_none());
        if let Some(b) = step.bbox.filter(|_| !by_turns) {
            note(vision::changed_tiles_masked(&prev, &cur, ignore));
            reaction.get_or_insert_with(|| clock::since(t0));
            answered |= !is_near(b, at, p.near);
            // Once the screen has answered, a change of a tile or two is a
            // blinking caret, a spinner or the clock: it does not keep the
            // screen "moving".
            // Small flicker is noise once the screen has answered, or once
            // patience ran out (a scroll bar fading, a caret, a hover glow
            // near the pointer kept a no-op scroll waiting the full 4 s).
            let noise_ok = answered || clock::since(t0) >= p.patience;
            if !(noise_ok && step.changed_tiles <= NOISE_TILES) {
                last_change = clock::now();
            }
        }
        last_but_one = Some(std::mem::replace(&mut prev, cur));
        let still = clock::since(last_change) >= p.quiet;
        // A playing video or an animation never goes quiet: once the screen
        // has answered and patience is spent, take it as it is.
        if answered && answered_at.is_none() {
            answered_at = Some(clock::now());
        }
        let first = p.first_change && answered_at.is_some_and(|t| clock::since(t) >= p.quiet);
        let settled = first || (still && (answered || (reaction.is_some() && clock::since(t0) >= p.patience))) || (answered && clock::since(t0) >= p.patience);
        let silent = reaction.is_none() && clock::since(t0) >= p.react;
        if settled || silent || clock::since(t0) >= p.timeout || cancel() {
            let diff = vision::tile_diff_masked(before, &prev, ignore);
            let far = |i: usize| {
                let mid = |n: usize| (n * vision::TILE + vision::TILE / 2) as i32;
                (mid(i % tx) - at.0).abs() > PRESSED || (mid(i / tx) - at.1).abs() > PRESSED
            };
            let n = moved.iter().enumerate().filter(|(i, m)| **m && far(*i)).count();
            return Ok(Settled { reaction, total: clock::since(t0), diff, after: prev, moved: n as f64 / moved.len().max(1) as f64 });
        }
        clock::rest(Duration::from_millis(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::FakeDesktop;

    fn wait(d: &mut FakeDesktop) -> Settled {
        let before = d.grab().unwrap();
        d.click(100, 100).unwrap();
        wait_settled(d, &before, Instant::now(), (100, 100), Policy::default(), &|| false).unwrap()
    }

    /// Some pages come out of the browser in two shades by turns while they
    /// stand still: no reason to wait on. A page that goes on changing is.
    #[test]
    fn two_pictures_by_turns_are_a_still_page() {
        let mut d = FakeDesktop::new();
        d.takes_turns = true;
        let s = wait(&mut d);
        assert!(s.total < Duration::from_millis(700), "{:?}", s.total);
        let mut d = FakeDesktop::new();
        d.moves_between_looks = true;
        let s = wait(&mut d);
        assert!(s.total >= Duration::from_millis(1400), "{:?}", s.total);
    }
}
