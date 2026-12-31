//! Which of the local players fits the board on the screen, told by watching
//! it for a moment and with no key pressed. A planner that plays such a game
//! by hand answers seconds too late, and one told of the players in words
//! does not always take them.
use crate::runner::{Host, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Board {
    /// Pieces of four squares fall into a well.
    Falling,
    /// A worm goes from cell to cell.
    Worm,
    /// Balls hang in rows over a launcher.
    Bubbles,
}

/// How long a piece or a worm may take for the few steps that show it.
const WATCH: f64 = 3.0;
/// A picture where nothing moves for so long shows no such game.
const STILL: f64 = 1.3;

pub fn recognise(host: &mut dyn Host, area: Rect, cancel: &dyn Fn() -> bool) -> Option<Board> {
    let start = host.now();
    let mut prev = host.grab(area).ok()?;
    if prev.w < 80 || prev.h < 80 {
        return None;
    }
    let hangs = crate::shooter::hangs(&prev);
    let (mut wells, mut steps, mut last) = (crate::stacker::Falls::default(), crate::steer::Steps::default(), start);
    while !cancel() {
        host.sleep(0.01);
        let f = host.grab(area).ok()?;
        let now = host.now();
        if (f.w, f.h) != (prev.w, prev.h) {
            return None;
        }
        if f.data != prev.data {
            last = now;
            // A worm that goes down looks like a piece for a while, a piece
            // never goes sideways by itself.
            let worm = steps.see(&prev, &f);
            let falls = !steps.sideways && wells.see(&prev, &f);
            if worm {
                return Some(Board::Worm);
            }
            if falls {
                return Some(Board::Falling);
            }
            prev = f;
        }
        // Little else moves over a board of balls: a clock, a glow.
        if now - start > if hangs { 0.6 } else { WATCH } || now - last > STILL {
            return hangs.then_some(Board::Bubbles);
        }
    }
    None
}
